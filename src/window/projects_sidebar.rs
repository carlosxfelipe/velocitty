use std::collections::HashSet;
use std::path::Path;

use gpui::{Context, CursorStyle, Entity, MouseButton, SharedString, Window, div, prelude::*, svg};

use crate::ai::projects::{DiscoveredProject, discover_projects, filter_projects};
use crate::ai::sessions::{AiSessionRecord, supports_fork};
use crate::app_state::{AppState, open_ai_preferences_window, sp};
use crate::i18n::tr;
use crate::palette::PaletteScheme;
use crate::terminal_view::AiTabLaunch;
use crate::text_input::TextInput;

use super::headerbar::activity_color;
use super::{TermWindow, ViewMode};

pub(super) struct ProjectsSidebarState {
    pub(super) open: bool,
    pub(super) width: f32,
    pub(super) projects: Vec<DiscoveredProject>,
    pub(super) selected_project_id: Option<String>,
    pub(super) collapsed_projects: HashSet<String>,
    pub(super) search_input: Entity<TextInput>,
    pub(super) search_query: String,
    pub(super) scan_generation: u64,
    pub(super) is_scanning: bool,
    pub(super) resize_drag: Option<(f32, f32)>,
}

fn apply_sidebar_input_scheme(input: &mut TextInput, scheme: &PaletteScheme) {
    input.apply_colors(
        scheme.foreground.to_hsla(),
        scheme.background.to_hsla(),
        scheme.foreground.to_rgba(0.18),
        scheme.remote.to_hsla(),
    );
}

impl ProjectsSidebarState {
    pub(super) fn new(scheme: &PaletteScheme, cx: &mut Context<TermWindow>) -> Self {
        let (open, width) = {
            let s = &cx.global::<AppState>().settings;
            (
                s.ai_enabled && s.ai_sidebar_enabled && s.ai_sidebar_open,
                s.ai_sidebar_width.clamp(200.0, 420.0),
            )
        };
        let weak = cx.weak_entity();
        let search_input = cx.new(|cx| {
            let mut input = TextInput::new(tr("Filter projects…"), cx);
            apply_sidebar_input_scheme(&mut input, scheme);
            input
                .on_change({
                    let weak = weak.clone();
                    move |text, _, cx| {
                        let text = text.to_string();
                        let _ = weak.update(cx, |this, cx| {
                            this.projects_sidebar.search_query = text;
                            cx.notify();
                        });
                    }
                })
                .on_escape({
                    let weak = weak.clone();
                    move |window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.focus_active_terminal(window, cx);
                            cx.notify();
                        });
                    }
                })
        });

        Self {
            open,
            width,
            projects: Vec::new(),
            selected_project_id: None,
            collapsed_projects: HashSet::new(),
            search_input,
            search_query: String::new(),
            scan_generation: 0,
            is_scanning: false,
            resize_drag: None,
        }
    }

    pub(super) fn sync_input_colors(&mut self, scheme: &PaletteScheme, cx: &mut gpui::App) {
        self.search_input.update(cx, |input, cx| {
            apply_sidebar_input_scheme(input, scheme);
            cx.notify();
        });
    }
}

impl TermWindow {
    pub(super) fn start_projects_scan(&mut self, cx: &mut Context<Self>) {
        let (enabled, roots, only_ai) = {
            let s = &cx.global::<AppState>().settings;
            (
                s.ai_enabled && s.ai_sidebar_enabled,
                s.ai_workspace_roots.clone(),
                s.ai_only_context_folders,
            )
        };
        if !enabled {
            self.projects_sidebar.projects.clear();
            self.projects_sidebar.is_scanning = false;
            return;
        }
        self.projects_sidebar.scan_generation =
            self.projects_sidebar.scan_generation.wrapping_add(1);
        let gen_id = self.projects_sidebar.scan_generation;
        self.projects_sidebar.is_scanning = true;
        cx.notify();

        cx.spawn(async move |weak, cx| {
            let projects = cx
                .background_executor()
                .spawn(async move { discover_projects(&roots, only_ai) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.projects_sidebar.scan_generation != gen_id {
                    return;
                }
                this.projects_sidebar.is_scanning = false;
                this.projects_sidebar.projects = projects;
                if let Some(id) = &this.projects_sidebar.selected_project_id
                    && !this.projects_sidebar.projects.iter().any(|p| &p.id == id)
                {
                    this.projects_sidebar.selected_project_id = None;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn toggle_projects_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (ai_enabled, sidebar_enabled) = {
            let s = &cx.global::<AppState>().settings;
            (s.ai_enabled, s.ai_sidebar_enabled)
        };
        if !ai_enabled {
            open_ai_preferences_window(cx);
            return;
        }
        if !sidebar_enabled {
            {
                let s = &mut cx.global_mut::<AppState>().settings;
                s.ai_sidebar_enabled = true;
                s.ai_sidebar_open = true;
            }
            self.projects_sidebar.open = true;
            crate::app_state::notify_all_windows_settings(cx);
            self.start_projects_scan(cx);
            self.focus_active_terminal(window, cx);
            cx.notify();
            return;
        }
        self.projects_sidebar.open = !self.projects_sidebar.open;
        {
            let state = cx.global_mut::<AppState>();
            state.settings.ai_sidebar_open = self.projects_sidebar.open;
            state.settings.save();
        }
        if self.projects_sidebar.open && self.projects_sidebar.projects.is_empty() {
            self.start_projects_scan(cx);
        }
        self.focus_active_terminal(window, cx);
        cx.notify();
    }

    fn open_project_tab(
        &mut self,
        project_path: &Path,
        project_name: &str,
        launch_default_agent: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cwd = project_path.to_string_lossy().into_owned();
        self.view_mode = ViewMode::Terminal;
        if launch_default_agent {
            let agent = cx.global::<AppState>().settings.ai_default_agent;
            let launch = AiTabLaunch {
                agent,
                command: agent.command_name().to_string(),
                draft: None,
                title: Some(project_name.to_string()),
                session_record_id: None,
                agent_session_id: None,
                custom_title: None,
                custom_color: None,
                pinned: false,
            };
            self.spawn_tab_internal(None, Some(&cwd), None, Some(launch), true, window, cx);
        } else {
            self.spawn_tab_internal(None, Some(&cwd), None, None, true, window, cx);
        }
    }

    fn select_or_open_project(
        &mut self,
        project: &DiscoveredProject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.projects_sidebar.selected_project_id = Some(project.id.clone());
        self.projects_sidebar.collapsed_projects.remove(&project.id);
        self.view_mode = ViewMode::Terminal;

        if let Some(idx) = self
            .tabs
            .iter()
            .position(|t| t.read(cx).current_directory().starts_with(&project.path))
        {
            self.select_tab(idx, window, cx);
            return;
        }

        let has_dormant = cx
            .global::<AppState>()
            .ai_sessions
            .sessions
            .iter()
            .any(|s| Path::new(&s.cwd).starts_with(&project.path));
        if !has_dormant {
            self.open_project_tab(&project.path, &project.name, false, window, cx);
        } else {
            self.focus_active_terminal(window, cx);
            cx.notify();
        }
    }

    pub(super) fn render_projects_sidebar(
        &self,
        window_width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let max_w = (window_width - 280.0).max(200.0).min(420.0);
        let sidebar_w = self.projects_sidebar.width.clamp(200.0, max_w);

        let bg = self.scheme.overview_bg.to_hsla();
        let card_bg = self.scheme.background.to_hsla();
        let fg = self.scheme.foreground.to_hsla();
        let muted = fg.opacity(0.58);
        let border = fg.opacity(0.11);
        let accent = self.scheme.remote.to_hsla();

        let filtered_projects = filter_projects(
            &self.projects_sidebar.projects,
            &self.projects_sidebar.search_query,
        );
        let q_lower = self
            .projects_sidebar
            .search_query
            .trim()
            .to_ascii_lowercase();
        let total_tabs = self.tabs.len();
        let active_tab_id = self.current_tab().map(|t| t.read(cx).id);
        let selected_id = self.projects_sidebar.selected_project_id.as_deref();

        let ai_save_sessions = {
            let s = &cx.global::<AppState>().settings;
            s.ai_enabled && s.ai_save_sessions
        };
        let live_ws_ids: HashSet<String> = self
            .tabs
            .iter()
            .filter_map(|t| t.read(cx).ai_session_record_id.clone())
            .collect();
        let dormant_sessions: Vec<AiSessionRecord> = if ai_save_sessions {
            cx.global::<AppState>()
                .ai_sessions
                .sessions
                .iter()
                .filter(|r| !live_ws_ids.contains(&r.id))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };

        struct LiveTabInfo {
            idx: usize,
            id: u64,
            title: String,
            cwd: std::path::PathBuf,
            dot_col: Option<gpui::Hsla>,
        }
        let live_tabs: Vec<LiveTabInfo> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(idx, entity)| {
                let t = entity.read(cx);
                let panes = self.all_panes_for_tab(entity, cx);
                let attention = panes.iter().any(|p| p.read(cx).needs_attention);
                let dot_col =
                    activity_color(&self.scheme, self.tab_aggregated_activity(entity, cx))
                        .or_else(|| attention.then_some(accent));
                LiveTabInfo {
                    idx,
                    id: t.id,
                    title: t.title.clone(),
                    cwd: t.current_directory(),
                    dot_col,
                }
            })
            .collect();

        // Map each live tab to its most specific matching project path
        let tab_owner: Vec<Option<String>> = live_tabs
            .iter()
            .map(|tab| {
                self.projects_sidebar
                    .projects
                    .iter()
                    .filter(|p| tab.cwd.starts_with(&p.path))
                    .max_by_key(|p| p.path.as_os_str().len())
                    .map(|p| p.id.clone())
            })
            .collect();

        let other_tabs: Vec<&LiveTabInfo> = live_tabs
            .iter()
            .enumerate()
            .filter_map(|(i, tab)| {
                let unmatched = tab_owner[i].is_none();
                let matches_q =
                    q_lower.is_empty() || tab.title.to_ascii_lowercase().contains(&q_lower);
                (unmatched && matches_q).then_some(tab)
            })
            .collect();

        div()
            .id("projects-sidebar-wrap")
            .w(sp(sidebar_w))
            .flex_shrink_0()
            .h_full()
            .bg(bg)
            .border_r_1()
            .border_color(border)
            .relative()
            .flex()
            .flex_col()
            .child(
                div()
                    .p_2p5()
                    .border_b_1()
                    .border_color(border)
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.projects_sidebar.search_input.clone()),
                    )
                    .child(
                        div()
                            .id("sidebar-refresh-btn")
                            .w(sp(26.0))
                            .h(sp(26.0))
                            .rounded_md()
                            .cursor_pointer()
                            .bg(fg.opacity(0.06))
                            .hover(|s| s.bg(fg.opacity(0.14)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(svg().path("icons/refresh.svg").size(sp(13.0)).text_color(
                                if self.projects_sidebar.is_scanning {
                                    accent
                                } else {
                                    fg
                                },
                            ))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.start_projects_scan(cx);
                            })),
                    )
                    .child(
                        div()
                            .id("sidebar-skills-btn")
                            .w(sp(26.0))
                            .h(sp(26.0))
                            .rounded_md()
                            .cursor_pointer()
                            .bg(fg.opacity(0.06))
                            .hover(|s| s.bg(fg.opacity(0.14)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                svg()
                                    .path("icons/prefs-ai.svg")
                                    .size(sp(13.0))
                                    .text_color(accent),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_skill_launcher(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .id("sidebar-prefs-btn")
                            .w(sp(26.0))
                            .h(sp(26.0))
                            .rounded_md()
                            .cursor_pointer()
                            .bg(fg.opacity(0.06))
                            .hover(|s| s.bg(fg.opacity(0.14)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                svg()
                                    .path("icons/settings.svg")
                                    .size(sp(13.0))
                                    .text_color(muted),
                            )
                            .on_click(cx.listener(|_, _, _, cx| {
                                open_ai_preferences_window(cx);
                            })),
                    ),
            )
            .child(
                div()
                    .id("projects-sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .id("sidebar-all-tabs")
                            .px_2p5()
                            .py_1p5()
                            .rounded_md()
                            .cursor_pointer()
                            .bg(if selected_id.is_none() {
                                accent.opacity(0.18)
                            } else {
                                gpui::transparent_black()
                            })
                            .hover(|s| s.bg(fg.opacity(0.08)))
                            .flex()
                            .items_center()
                            .justify_between()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.projects_sidebar.selected_project_id = None;
                                this.focus_active_terminal(window, cx);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(fg)
                                    .child(tr("All Tabs")),
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(fg.opacity(0.10))
                                    .text_size(sp(10.0))
                                    .text_color(muted)
                                    .child(format!("{total_tabs}")),
                            ),
                    )
                    .when(filtered_projects.is_empty(), |d| {
                        d.child(
                            div()
                                .px_2p5()
                                .py_4()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(muted)
                                        .text_center()
                                        .child(tr("No projects found")),
                                )
                                .child(
                                    div()
                                        .id("sidebar-configure-roots")
                                        .px_2p5()
                                        .py_1()
                                        .rounded_md()
                                        .cursor_pointer()
                                        .bg(fg.opacity(0.08))
                                        .hover(|s| s.bg(fg.opacity(0.16)))
                                        .text_size(sp(11.0))
                                        .text_color(fg)
                                        .text_center()
                                        .child(tr("Configure Workspace Folders in Preferences"))
                                        .on_click(cx.listener(|_, _, _, cx| {
                                            open_ai_preferences_window(cx);
                                        })),
                                ),
                        )
                    })
                    .children(
                        filtered_projects
                            .into_iter()
                            .enumerate()
                            .map(|(p_idx, project)| {
                                let proj = project.clone();
                                let proj_shell = project.clone();
                                let proj_agent = project.clone();
                                let proj_toggle = project.id.clone();
                                let is_selected = selected_id == Some(project.id.as_str());
                                let swatch = self.scheme.custom_color(project.color).0.to_hsla();

                                let proj_tabs: Vec<&LiveTabInfo> = live_tabs
                                    .iter()
                                    .enumerate()
                                    .filter_map(|(i, t)| {
                                        (tab_owner[i].as_deref() == Some(project.id.as_str()))
                                            .then_some(t)
                                    })
                                    .collect();
                                let proj_dormant: Vec<&AiSessionRecord> = dormant_sessions
                                    .iter()
                                    .filter(|s| Path::new(&s.cwd).starts_with(&project.path))
                                    .take(4)
                                    .collect();

                                let has_children =
                                    !proj_tabs.is_empty() || !proj_dormant.is_empty();
                                let is_expanded = has_children
                                    && !self
                                        .projects_sidebar
                                        .collapsed_projects
                                        .contains(&project.id);

                                div()
                                    .id(SharedString::from(format!("proj-card-{p_idx}")))
                                    .rounded_md()
                                    .bg(if is_selected {
                                        card_bg.opacity(0.75)
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("proj-row-{p_idx}")))
                                            .px_2()
                                            .py_1p5()
                                            .rounded_md()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(fg.opacity(0.08)))
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.select_or_open_project(&proj, window, cx);
                                            }))
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "proj-tog-{p_idx}"
                                                    )))
                                                    .w(sp(14.0))
                                                    .h(sp(14.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .when(has_children, |c| {
                                                        c.child(
                                                            svg()
                                                                .path(if is_expanded {
                                                                    "icons/down.svg"
                                                                } else {
                                                                    "icons/chevron-right.svg"
                                                                })
                                                                .size(sp(10.0))
                                                                .text_color(muted),
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                cx.stop_propagation();
                                                                if !this
                                                                    .projects_sidebar
                                                                    .collapsed_projects
                                                                    .remove(&proj_toggle)
                                                                {
                                                                    this.projects_sidebar
                                                                        .collapsed_projects
                                                                        .insert(
                                                                            proj_toggle.clone(),
                                                                        );
                                                                }
                                                                cx.notify();
                                                            },
                                                        ))
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .w(sp(3.0))
                                                    .h(sp(14.0))
                                                    .rounded_full()
                                                    .flex_shrink_0()
                                                    .bg(swatch),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_col()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_weight(if is_selected {
                                                                gpui::FontWeight::SEMIBOLD
                                                            } else {
                                                                gpui::FontWeight::MEDIUM
                                                            })
                                                            .text_color(fg)
                                                            .truncate()
                                                            .child(project.name.clone()),
                                                    )
                                                    .when_some(
                                                        project.git_branch.as_ref(),
                                                        |col, br| {
                                                            col.child(
                                                                div()
                                                                    .text_size(sp(10.0))
                                                                    .text_color(muted)
                                                                    .truncate()
                                                                    .child(br.clone()),
                                                            )
                                                        },
                                                    ),
                                            )
                                            .when(!proj_tabs.is_empty(), |r| {
                                                r.child(
                                                    div()
                                                        .px_1p5()
                                                        .py_0p5()
                                                        .rounded_full()
                                                        .bg(fg.opacity(0.08))
                                                        .text_size(sp(10.0))
                                                        .text_color(muted)
                                                        .child(format!("{}", proj_tabs.len())),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "proj-new-{p_idx}"
                                                    )))
                                                    .w(sp(20.0))
                                                    .h(sp(20.0))
                                                    .rounded_sm()
                                                    .cursor_pointer()
                                                    .hover(|s| s.bg(fg.opacity(0.14)))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(
                                                        svg()
                                                            .path("icons/tab-new.svg")
                                                            .size(sp(11.0))
                                                            .text_color(muted),
                                                    )
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            cx.stop_propagation();
                                                            this.open_project_tab(
                                                                &proj_shell.path,
                                                                &proj_shell.name,
                                                                false,
                                                                window,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "proj-ai-{p_idx}"
                                                    )))
                                                    .w(sp(20.0))
                                                    .h(sp(20.0))
                                                    .rounded_sm()
                                                    .cursor_pointer()
                                                    .hover(|s| s.bg(accent.opacity(0.22)))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(
                                                        svg()
                                                            .path("icons/prefs-ai.svg")
                                                            .size(sp(11.0))
                                                            .text_color(accent),
                                                    )
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            cx.stop_propagation();
                                                            this.open_project_tab(
                                                                &proj_agent.path,
                                                                &proj_agent.name,
                                                                true,
                                                                window,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            ),
                                    )
                                    .when(is_expanded, |card| {
                                        card.child(
                                            div()
                                                .ml_4()
                                                .pl_2()
                                                .pb_1()
                                                .border_l_1()
                                                .border_color(border)
                                                .flex()
                                                .flex_col()
                                                .gap_0p5()
                                                .children(proj_tabs.into_iter().map(|t| {
                                                    let tab_idx = t.idx;
                                                    let is_active = active_tab_id == Some(t.id);
                                                    div()
                                                        .id(("sidebar-tab", t.id))
                                                        .px_2()
                                                        .py_1()
                                                        .rounded_sm()
                                                        .cursor_pointer()
                                                        .bg(if is_active {
                                                            accent.opacity(0.18)
                                                        } else {
                                                            gpui::transparent_black()
                                                        })
                                                        .hover(|s| s.bg(fg.opacity(0.08)))
                                                        .flex()
                                                        .items_center()
                                                        .gap_1p5()
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                this.view_mode = ViewMode::Terminal;
                                                                this.select_tab(
                                                                    tab_idx, window, cx,
                                                                );
                                                            },
                                                        ))
                                                        .when_some(t.dot_col, |row, col| {
                                                            row.child(
                                                                div()
                                                                    .w(sp(6.0))
                                                                    .h(sp(6.0))
                                                                    .rounded_full()
                                                                    .flex_shrink_0()
                                                                    .bg(col),
                                                            )
                                                        })
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .text_size(sp(11.0))
                                                                .font_weight(if is_active {
                                                                    gpui::FontWeight::SEMIBOLD
                                                                } else {
                                                                    gpui::FontWeight::NORMAL
                                                                })
                                                                .text_color(if is_active {
                                                                    fg
                                                                } else {
                                                                    muted
                                                                })
                                                                .truncate()
                                                                .child(t.title.clone()),
                                                        )
                                                }))
                                                .children(
                                                    proj_dormant.into_iter().enumerate().map(
                                                        |(s_idx, rec)| {
                                                            let sid_resume = rec.id.clone();
                                                            let sid_fork = rec.id.clone();
                                                            let can_fork =
                                                                supports_fork(rec.agent_profile);
                                                            div()
                                                    .id(SharedString::from(format!(
                                                        "sidebar-dormant-{p_idx}-{s_idx}"
                                                    )))
                                                    .px_2()
                                                    .py_1()
                                                    .rounded_sm()
                                                    .cursor_pointer()
                                                    .hover(|s| s.bg(fg.opacity(0.08)))
                                                    .flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.resume_ai_session(
                                                                sid_resume.clone(),
                                                                false,
                                                                window,
                                                                cx,
                                                            );
                                                        },
                                                    ))
                                                    .child(
                                                        svg()
                                                            .path("icons/play.svg")
                                                            .size(sp(9.0))
                                                            .flex_shrink_0()
                                                            .text_color(muted),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .text_size(sp(11.0))
                                                            .text_color(muted)
                                                            .truncate()
                                                            .child(rec.display_title().to_string()),
                                                    )
                                                    .when(can_fork, |row| {
                                                        row.child(
                                                            div()
                                                                .id(SharedString::from(format!(
                                                                    "sidebar-fork-{p_idx}-{s_idx}"
                                                                )))
                                                                .w(sp(18.0))
                                                                .h(sp(18.0))
                                                                .rounded_sm()
                                                                .hover(|s| s.bg(fg.opacity(0.14)))
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .child(
                                                                    svg()
                                                                        .path("icons/fork.svg")
                                                                        .size(sp(10.0))
                                                                        .text_color(muted),
                                                                )
                                                                .on_click(cx.listener(
                                                                    move |this, _, window, cx| {
                                                                        cx.stop_propagation();
                                                                        this.resume_ai_session(
                                                                            sid_fork.clone(),
                                                                            true,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    },
                                                                )),
                                                        )
                                                    })
                                                        },
                                                    ),
                                                ),
                                        )
                                    })
                            }),
                    )
                    .when(!other_tabs.is_empty(), |d| {
                        d.child(
                            div()
                                .pt_2()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .px_2()
                                        .text_size(sp(10.5))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(muted)
                                        .child(tr("Other Tabs")),
                                )
                                .children(other_tabs.into_iter().map(|t| {
                                    let tab_idx = t.idx;
                                    let is_active = active_tab_id == Some(t.id);
                                    div()
                                        .id(("sidebar-other-tab", t.id))
                                        .px_2p5()
                                        .py_1()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .bg(if is_active {
                                            accent.opacity(0.18)
                                        } else {
                                            gpui::transparent_black()
                                        })
                                        .hover(|s| s.bg(fg.opacity(0.08)))
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.view_mode = ViewMode::Terminal;
                                            this.select_tab(tab_idx, window, cx);
                                        }))
                                        .when_some(t.dot_col, |row, col| {
                                            row.child(
                                                div()
                                                    .w(sp(6.0))
                                                    .h(sp(6.0))
                                                    .rounded_full()
                                                    .flex_shrink_0()
                                                    .bg(col),
                                            )
                                        })
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(sp(11.0))
                                                .text_color(if is_active { fg } else { muted })
                                                .truncate()
                                                .child(t.title.clone()),
                                        )
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .id("projects-sidebar-resize")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(gpui::px(-2.0))
                    .w(gpui::px(5.0))
                    .cursor(CursorStyle::ResizeLeftRight)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.projects_sidebar.resize_drag =
                                Some((f32::from(event.position.x), this.projects_sidebar.width));
                        }),
                    ),
            )
    }
}
