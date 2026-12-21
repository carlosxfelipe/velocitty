use std::path::PathBuf;

use gpui::{Context, Entity, MouseButton, SharedString, Window, div, prelude::*, svg};

use crate::ai::skills::{
    DiscoveredSkill, SkillLaunchSpec, build_skill_launch_spec, default_global_skill_roots,
    discover_skills_for_cwd, filter_skills,
};
use crate::ai::{AgentProfile, AvailableAgents, SkillLaunchMode, detect_available_agents};
use crate::app_state::{AppState, open_ai_preferences_window, sp};
use crate::config::home_dir;
use crate::i18n::tr;
use crate::palette::PaletteScheme;
use crate::terminal_view::AiTabLaunch;
use crate::text_input::TextInput;

use super::{TermWindow, ViewMode};

pub(super) struct SkillLauncherState {
    pub(super) search_input: Entity<TextInput>,
    pub(super) query: String,
    pub(super) selected_index: usize,
    pub(super) agent: AgentProfile,
    pub(super) available_agents: AvailableAgents,
    pub(super) skills: Vec<DiscoveredSkill>,
    pub(super) loading: bool,
    pub(super) scan_generation: u64,
    pub(super) target_cwd: PathBuf,
}

fn apply_launcher_input_scheme(input: &mut TextInput, scheme: &PaletteScheme) {
    input.apply_colors(
        scheme.titlebar_text.to_hsla(),
        scheme.background.to_hsla(),
        scheme.titlebar_text.to_rgba(0.22),
        scheme.remote.to_hsla(),
    );
}

impl TermWindow {
    pub(super) fn sync_skill_launcher_colors(&mut self, cx: &mut Context<Self>) {
        let Some(launcher) = &self.skill_launcher else {
            return;
        };
        let scheme = self.scheme.clone();
        launcher.search_input.update(cx, |input, cx| {
            apply_launcher_input_scheme(input, &scheme);
            cx.notify();
        });
    }

    pub(super) fn open_skill_launcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (ai_enabled, default_agent) = {
            let settings = &cx.global::<AppState>().settings;
            (settings.ai_enabled, settings.ai_default_agent)
        };
        if !ai_enabled {
            open_ai_preferences_window(cx);
            return;
        }
        if self.skill_launcher.is_some() {
            self.skill_launcher = None;
            self.focus_active_terminal(window, cx);
            cx.notify();
            return;
        }

        self.dismiss_main_menu(cx);
        self.customize = None;
        self.view_mode = ViewMode::Terminal;

        let target_cwd = self
            .active_focused_pane(cx)
            .map(|t| t.read(cx).current_directory())
            .unwrap_or_else(home_dir);
        let path_env = std::env::var("PATH").ok();
        let available_agents = detect_available_agents(&home_dir(), path_env.as_deref());

        let weak = cx.weak_entity();
        let scheme = &self.scheme;
        let search_input = cx.new(|cx| {
            let mut input = TextInput::new(tr("Filter skills…"), cx);
            apply_launcher_input_scheme(&mut input, scheme);
            input
                .on_change({
                    let weak = weak.clone();
                    move |text, _, cx| {
                        let text = text.to_string();
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(launcher) = &mut this.skill_launcher {
                                launcher.query = text;
                                launcher.selected_index = 0;
                            }
                            cx.notify();
                        });
                    }
                })
                .on_submit({
                    let weak = weak.clone();
                    move |text, shift, window, cx| {
                        let text = text.to_string();
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(launcher) = &mut this.skill_launcher {
                                launcher.query = text;
                            }
                            this.launch_selected_skill(shift, window, cx);
                        });
                    }
                })
                .on_escape({
                    let weak = weak.clone();
                    move |window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.skill_launcher = None;
                            this.focus_active_terminal(window, cx);
                            cx.notify();
                        });
                    }
                })
        });

        let focus = search_input.read(cx).focus_handle.clone();
        let next_gen = self
            .skill_launcher
            .as_ref()
            .map_or(1, |l| l.scan_generation.wrapping_add(1));

        self.skill_launcher = Some(SkillLauncherState {
            search_input,
            query: String::new(),
            selected_index: 0,
            agent: default_agent,
            available_agents,
            skills: Vec::new(),
            loading: true,
            scan_generation: next_gen,
            target_cwd: target_cwd.clone(),
        });

        focus.focus(window, cx);
        cx.notify();

        let global_roots = default_global_skill_roots(&home_dir());
        cx.spawn(async move |weak, cx| {
            let skills = cx
                .background_executor()
                .spawn(async move { discover_skills_for_cwd(Some(&target_cwd), &global_roots) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(launcher) = &mut this.skill_launcher
                    && launcher.scan_generation == next_gen
                {
                    launcher.skills = skills;
                    launcher.loading = false;
                    launcher.selected_index = 0;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn filtered_launcher_skills(&self) -> Vec<DiscoveredSkill> {
        let Some(launcher) = &self.skill_launcher else {
            return Vec::new();
        };
        filter_skills(&launcher.skills, &launcher.query)
            .into_iter()
            .take(60)
            .cloned()
            .collect()
    }

    pub(super) fn handle_skill_launcher_key(
        &mut self,
        key: &str,
        shift: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.skill_launcher.is_none() {
            return false;
        }
        match key {
            "escape" => {
                self.skill_launcher = None;
                self.focus_active_terminal(window, cx);
                cx.notify();
                true
            }
            "tab" => {
                if let Some(launcher) = &mut self.skill_launcher {
                    launcher.agent = launcher.agent.next();
                    cx.notify();
                }
                true
            }
            "down" => {
                let total = self.filtered_launcher_skills().len();
                if total > 0
                    && let Some(launcher) = &mut self.skill_launcher
                {
                    launcher.selected_index = (launcher.selected_index + 1) % total;
                    cx.notify();
                }
                true
            }
            "up" => {
                let total = self.filtered_launcher_skills().len();
                if total > 0
                    && let Some(launcher) = &mut self.skill_launcher
                {
                    launcher.selected_index = if launcher.selected_index == 0 {
                        total - 1
                    } else {
                        launcher.selected_index - 1
                    };
                    cx.notify();
                }
                true
            }
            "enter" => {
                self.launch_selected_skill(shift, window, cx);
                true
            }
            _ => false,
        }
    }

    fn effective_launch_mode(&self, invert: bool, cx: &gpui::App) -> SkillLaunchMode {
        let default_mode = cx.global::<AppState>().settings.ai_skill_launch_mode;
        if !invert {
            return default_mode;
        }
        match default_mode {
            SkillLaunchMode::Draft => SkillLaunchMode::Immediate,
            SkillLaunchMode::Immediate => SkillLaunchMode::Draft,
        }
    }

    fn launch_selected_skill(
        &mut self,
        invert_mode: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let filtered = self.filtered_launcher_skills();
        let idx = self.skill_launcher.as_ref().map_or(0, |l| l.selected_index);
        let Some(skill) = filtered.get(idx).cloned() else {
            return;
        };
        let mode = self.effective_launch_mode(invert_mode, cx);
        self.launch_skill(&skill, mode, window, cx);
    }

    fn launch_skill(
        &mut self,
        skill: &DiscoveredSkill,
        mode: SkillLaunchMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(launcher) = self.skill_launcher.take() else {
            return;
        };
        let agent = launcher.agent;
        let target_cwd = launcher.target_cwd;
        let spec: SkillLaunchSpec = build_skill_launch_spec(&target_cwd, skill, agent, mode);

        let launch = AiTabLaunch {
            agent,
            command: spec.command,
            draft: spec.draft,
            title: Some(spec.title),
            session_record_id: None,
            agent_session_id: None,
            custom_title: None,
            custom_color: None,
            pinned: false,
            subtopic: None,
        };

        if let Some(tab) = self.active_focused_pane(cx).cloned()
            && tab.read(cx).can_reuse_for_ai_launch(&spec.cwd)
        {
            tab.update(cx, |t, cx| t.inject_ai_launch(launch, cx));
            self.focus_active_terminal(window, cx);
            self.update_window_title(window, cx);
            cx.notify();
            return;
        }

        let cwd_str = spec.cwd.to_string_lossy().into_owned();
        self.spawn_tab_internal(None, Some(&cwd_str), None, Some(launch), true, window, cx);
    }

    pub(super) fn render_skill_launcher(
        &self,
        launcher: &SkillLauncherState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let bg = self.scheme.titlebar.to_hsla();
        let card_bg = self.scheme.background.to_hsla();
        let fg = self.scheme.titlebar_text.to_hsla();
        let muted = fg.opacity(0.58);
        let border = self.scheme.titlebar_text.to_rgba(0.16);
        let accent = self.scheme.remote.to_hsla();
        let accent_fg = self.scheme.remote_text.to_hsla();
        let ok_col = gpui::rgb(0x2ec27e).into();

        let default_mode = cx.global::<AppState>().settings.ai_skill_launch_mode;
        let alt_mode = match default_mode {
            SkillLaunchMode::Draft => SkillLaunchMode::Immediate,
            SkillLaunchMode::Immediate => SkillLaunchMode::Draft,
        };
        let alt_btn_label = match alt_mode {
            SkillLaunchMode::Draft => tr("Stage"),
            SkillLaunchMode::Immediate => tr("Run"),
        };
        let can_run = launcher.agent.accepts_initial_prompt();
        let hint_line = match default_mode {
            _ if !can_run => tr("Enter: stage draft · Tab: switch agent · Esc: close"),
            SkillLaunchMode::Draft => tr(
                "Enter: stage draft · Shift+Enter: run immediately · Tab: switch agent · Esc: close",
            ),
            SkillLaunchMode::Immediate => tr(
                "Enter: run immediately · Shift+Enter: stage draft · Tab: switch agent · Esc: close",
            ),
        };

        let filtered = self.filtered_launcher_skills();

        div()
            .id("skill-launcher-backdrop")
            .absolute()
            .inset_0()
            .bg(gpui::black().opacity(0.45))
            .flex()
            .items_start()
            .justify_center()
            .pt(sp(68.0))
            .px_4()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.skill_launcher = None;
                    this.focus_active_terminal(window, cx);
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("skill-launcher-modal")
                    .w(sp(560.0))
                    .max_w_full()
                    .rounded_xl()
                    .bg(bg)
                    .border_1()
                    .border_color(border)
                    .shadow_lg()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        svg()
                                            .path("icons/prefs-ai.svg")
                                            .size(sp(16.0))
                                            .text_color(accent),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(fg)
                                            .child(tr("Skill Launcher")),
                                    ),
                            )
                            .child(
                                div().flex().items_center().gap_1().children(
                                    AgentProfile::ALL.into_iter().enumerate().map(
                                        |(idx, agent)| {
                                            let active = launcher.agent == agent;
                                            let installed =
                                                launcher.available_agents.is_available(agent);
                                            div()
                                                .id(("launcher-agent", idx as u64))
                                                .px_2()
                                                .py_0p5()
                                                .rounded_md()
                                                .cursor_pointer()
                                                .bg(if active { accent } else { fg.opacity(0.08) })
                                                .when(!active, |d| {
                                                    d.hover(|s| s.bg(fg.opacity(0.16)))
                                                })
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .when(installed, |d| {
                                                    d.child(
                                                        div()
                                                            .w(sp(5.0))
                                                            .h(sp(5.0))
                                                            .rounded_full()
                                                            .bg(if active {
                                                                accent_fg
                                                            } else {
                                                                ok_col
                                                            }),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(if active {
                                                            gpui::FontWeight::SEMIBOLD
                                                        } else {
                                                            gpui::FontWeight::NORMAL
                                                        })
                                                        .text_color(if active {
                                                            accent_fg
                                                        } else if installed {
                                                            fg
                                                        } else {
                                                            muted
                                                        })
                                                        .child(agent.display_name()),
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Some(l) = &mut this.skill_launcher {
                                                        l.agent = agent;
                                                        cx.notify();
                                                    }
                                                }))
                                        },
                                    ),
                                ),
                            ),
                    )
                    .child(launcher.search_input.clone())
                    .child(div().text_size(sp(11.0)).text_color(muted).child(hint_line))
                    .child(
                        div()
                            .id("launcher-skills-list")
                            .max_h(sp(320.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .when(launcher.loading, |d| {
                                d.child(
                                    div()
                                        .py_6()
                                        .text_center()
                                        .text_xs()
                                        .text_color(muted)
                                        .child(tr("Scanning skills…")),
                                )
                            })
                            .when(!launcher.loading && filtered.is_empty(), |d| {
                                d.child(
                                    div()
                                        .py_6()
                                        .text_center()
                                        .text_xs()
                                        .text_color(muted)
                                        .child(tr("No matching skills found")),
                                )
                            })
                            .when(!launcher.loading, |d| {
                                d.children(filtered.into_iter().enumerate().map(|(idx, skill)| {
                                    let selected = idx == launcher.selected_index;
                                    let s_primary = skill.clone();
                                    let s_alt = skill.clone();
                                    div()
                                        .id(SharedString::from(format!("launcher-skill-{idx}")))
                                        .px_3()
                                        .py_2()
                                        .rounded_lg()
                                        .cursor_pointer()
                                        .bg(if selected {
                                            accent.opacity(0.22)
                                        } else {
                                            card_bg.opacity(0.55)
                                        })
                                        .border_1()
                                        .border_color(if selected {
                                            accent.opacity(0.50)
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .hover(|s| s.bg(fg.opacity(0.10)))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.launch_skill(&s_primary, default_mode, window, cx);
                                        }))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap_0p5()
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_1p5()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_weight(
                                                                    gpui::FontWeight::SEMIBOLD,
                                                                )
                                                                .text_color(fg)
                                                                .truncate()
                                                                .child(skill.name.clone()),
                                                        )
                                                        .child(
                                                            div()
                                                                .px_1p5()
                                                                .py_0p5()
                                                                .rounded_sm()
                                                                .bg(fg.opacity(0.08))
                                                                .text_size(sp(10.0))
                                                                .text_color(muted)
                                                                .child(tr(skill.scope.label_key())),
                                                        ),
                                                )
                                                .when(!skill.description.is_empty(), |d| {
                                                    d.child(
                                                        div()
                                                            .text_size(sp(11.0))
                                                            .text_color(muted)
                                                            .truncate()
                                                            .child(skill.description.clone()),
                                                    )
                                                }),
                                        )
                                        .when(can_run, |d| {
                                            d.child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "launcher-skill-alt-{idx}"
                                                    )))
                                                    .px_2()
                                                    .py_1()
                                                    .rounded_md()
                                                    .cursor_pointer()
                                                    .bg(fg.opacity(0.08))
                                                    .hover(|s| s.bg(accent.opacity(0.32)))
                                                    .text_xs()
                                                    .text_color(fg)
                                                    .child(alt_btn_label)
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            cx.stop_propagation();
                                                            this.launch_skill(
                                                                &s_alt, alt_mode, window, cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                        })
                                }))
                            }),
                    ),
            )
            .into_any_element()
    }
}
