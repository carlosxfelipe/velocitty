mod ai_tab;
mod appearance;
mod system_theme;
mod tabs;
mod widgets;

use gpui::{
    Context, Decorations, Entity, FocusHandle, Focusable, KeyDownEvent, MouseButton, Window,
    WindowButton, div, prelude::*, px, svg,
};

use crate::ai::projects::expand_tilde;
use crate::ai::{AvailableAgents, detect_available_agents};
use crate::app_state::{AppState, notify_all_windows_settings, sp};
use crate::config::home_dir;
use crate::i18n::tr;
use crate::text_input::TextInput;
use crate::window::{
    apply_csd_border_and_radii, client_tiling, render_csd_drag_layer, render_resize_handles,
    render_window_control_buttons, sync_linux_client_corners,
};

use appearance::looks_monospace;
use widgets::input_theme;

pub use system_theme::{SystemAppearanceEvent, appearance_is_dark, observe_system_colors};
#[cfg(target_os = "linux")]
pub use system_theme::{
    current_system_text_scale_factor, initial_text_scale_factor, set_cached_text_scale_factor,
};
pub(crate) use system_theme::{effective_sidebar_bg, ui_theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefsTab {
    Appearance,
    Windows,
    Scrolling,
    Shell,
    Ai,
    Shortcuts,
    About,
}

pub struct PreferencesWindow {
    pub(super) focus_handle: FocusHandle,
    pub(super) active_tab: PrefsTab,
    pub(super) available_fonts: Vec<String>,
    pub(super) font_picker_open: bool,
    pub(super) font_search_input: Entity<TextInput>,
    pub(super) font_search_query: String,
    pub(super) startup_cmd_input: Entity<TextInput>,
    pub(super) workspace_root_input: Entity<TextInput>,
    pub(super) workspace_root_text: String,
    pub(super) workspace_root_error: Option<String>,
    pub(super) available_agents: AvailableAgents,
    pub(super) ai_hook_notice: Option<(bool, String)>,
    pub(super) ai_sessions_expanded: bool,
    pub(super) last_is_dark: Option<bool>,
}

impl PreferencesWindow {
    pub fn new(initial_tab: PrefsTab, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        cx.observe_window_appearance(window, |this, window, cx| {
            let is_dark = cx.global::<AppState>().is_dark_for(window.appearance());
            this.sync_input_colors(is_dark, cx);
            cx.notify();
        })
        .detach();
        cx.observe_button_layout_changed(window, |_, _, cx| cx.notify())
            .detach();

        let startup_command = cx.global::<AppState>().settings.startup_command.clone();

        let mut available_fonts = window.text_system().all_font_names();
        available_fonts.sort_unstable_by(|a, b| {
            let a_mono = looks_monospace(a);
            let b_mono = looks_monospace(b);
            b_mono
                .cmp(&a_mono)
                .then_with(|| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()))
        });
        available_fonts.dedup();

        let is_dark = cx.global::<AppState>().is_dark_for(window.appearance());
        let (text_col, bg_col, border_col, focus_col) = input_theme(is_dark);

        let weak = cx.weak_entity();
        let font_search_input = cx.new(|cx| {
            let mut input = TextInput::new(tr("Search"), cx);
            input.apply_colors(text_col, bg_col, border_col, focus_col);
            input
                .on_change({
                    let weak = weak.clone();
                    move |text, _, cx| {
                        let q = text.to_string();
                        let _ = weak.update(cx, |this, cx| {
                            this.font_search_query = q;
                            cx.notify();
                        });
                    }
                })
                .on_escape({
                    let weak = weak.clone();
                    move |window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.font_picker_open = false;
                            this.focus_handle.focus(window, cx);
                            cx.notify();
                        });
                    }
                })
        });

        let startup_cmd_input = cx.new(|cx| {
            let mut input = TextInput::new("fastfetch; echo;", cx).with_text(startup_command);
            input.apply_colors(text_col, bg_col, border_col, focus_col);
            input.on_change(|text, _, cx| {
                cx.global_mut::<AppState>().settings.startup_command = text.to_string();
                notify_all_windows_settings(cx);
            })
        });

        let workspace_root_input = cx.new(|cx| {
            let mut input = TextInput::new("~/Projects", cx);
            input.apply_colors(text_col, bg_col, border_col, focus_col);
            input
                .on_change({
                    let weak = weak.clone();
                    move |text, _, cx| {
                        let text = text.to_string();
                        let _ = weak.update(cx, |this, cx| {
                            this.workspace_root_text = text;
                            if this.workspace_root_error.is_some() {
                                this.workspace_root_error = None;
                                cx.notify();
                            }
                        });
                    }
                })
                .on_submit({
                    let weak = weak.clone();
                    move |text, _, _, cx| {
                        let text = text.to_string();
                        let weak = weak.clone();
                        cx.defer(move |cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.workspace_root_text = text;
                                this.add_workspace_root(cx);
                            });
                        });
                    }
                })
        });

        let path_env = std::env::var("PATH").ok();
        let available_agents = detect_available_agents(&home_dir(), path_env.as_deref());

        Self {
            focus_handle,
            active_tab: initial_tab,
            available_fonts,
            font_picker_open: false,
            font_search_input,
            font_search_query: String::new(),
            startup_cmd_input,
            workspace_root_input,
            workspace_root_text: String::new(),
            workspace_root_error: None,
            available_agents,
            ai_hook_notice: None,
            ai_sessions_expanded: false,
            last_is_dark: Some(is_dark),
        }
    }

    pub(super) fn rescan_agents(&mut self, cx: &mut Context<Self>) {
        let path_env = std::env::var("PATH").ok();
        self.available_agents = detect_available_agents(&home_dir(), path_env.as_deref());
        cx.notify();
    }

    pub(super) fn add_workspace_root(&mut self, cx: &mut Context<Self>) {
        let raw = self.workspace_root_text.trim().to_string();
        if raw.is_empty() {
            return;
        }
        let expanded = expand_tilde(&raw);
        if !expanded.is_dir() {
            self.workspace_root_error = Some(format!(
                "{}: {}",
                tr("Folder not found"),
                expanded.display()
            ));
            cx.notify();
            return;
        }
        let canonical = std::fs::canonicalize(&expanded).unwrap_or(expanded);
        let path_str = canonical.to_string_lossy().into_owned();
        {
            let roots = &mut cx.global_mut::<AppState>().settings.ai_workspace_roots;
            let already = roots.iter().any(|existing| {
                let ep = expand_tilde(existing);
                std::fs::canonicalize(&ep).unwrap_or(ep) == canonical
            });
            if !already {
                roots.push(path_str);
            }
        }
        self.workspace_root_error = None;
        self.workspace_root_text.clear();
        let input = self.workspace_root_input.clone();
        cx.defer(move |cx| {
            input.update(cx, |input, cx| input.set_text("", cx));
        });
        notify_all_windows_settings(cx);
        cx.notify();
    }

    pub fn set_tab(&mut self, tab: PrefsTab, cx: &mut Context<Self>) {
        if self.active_tab != tab {
            self.active_tab = tab;
            self.font_picker_open = false;
            cx.notify();
        }
    }

    pub fn sync_input_colors(&mut self, is_dark: bool, cx: &mut Context<Self>) {
        if self.last_is_dark == Some(is_dark) {
            return;
        }
        self.last_is_dark = Some(is_dark);
        let (text_col, bg_col, border_col, focus_col) = input_theme(is_dark);
        self.font_search_input.update(cx, |input, cx| {
            input.apply_colors(text_col, bg_col, border_col, focus_col);
            cx.notify();
        });
        self.startup_cmd_input.update(cx, |input, cx| {
            input.apply_colors(text_col, bg_col, border_col, focus_col);
            cx.notify();
        });
        self.workspace_root_input.update(cx, |input, cx| {
            input.apply_colors(text_col, bg_col, border_col, focus_col);
            cx.notify();
        });
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            if self.font_picker_open {
                self.font_picker_open = false;
                cx.notify();
                return;
            }
            window.remove_window();
        }
    }
}

impl Focusable for PreferencesWindow {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PreferencesWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_dark = cx.global::<AppState>().is_dark_for(window.appearance());
        self.sync_input_colors(is_dark, cx);
        let theme = ui_theme(is_dark);
        let is_fullscreen = window.is_fullscreen();
        let sidebar_bg = effective_sidebar_bg(theme.sidebar_bg, is_fullscreen);
        let content_bg = theme.content_bg;
        let fg = theme.fg;
        let muted = theme.muted;
        let border = theme.border;

        let nav_items = [
            (
                PrefsTab::Appearance,
                "icons/prefs-appearance.svg",
                tr("Appearance"),
            ),
            (
                PrefsTab::Windows,
                "icons/prefs-windows.svg",
                tr("Windows and Tabs"),
            ),
            (
                PrefsTab::Scrolling,
                "icons/prefs-scrolling.svg",
                tr("Scrolling"),
            ),
            (PrefsTab::Shell, "icons/prefs-shell.svg", tr("Shell")),
            (PrefsTab::Ai, "icons/prefs-ai.svg", tr("AI & Agents")),
            (
                PrefsTab::Shortcuts,
                "icons/shortcuts.svg",
                tr("Keyboard Shortcuts"),
            ),
            (PrefsTab::About, "icons/prefs-about.svg", tr("About")),
        ];

        let title = match self.active_tab {
            PrefsTab::Appearance => tr("Appearance"),
            PrefsTab::Windows => tr("Windows and Tabs"),
            PrefsTab::Scrolling => tr("Scrolling"),
            PrefsTab::Shell => tr("Shell"),
            PrefsTab::Ai => tr("AI & Agents"),
            PrefsTab::Shortcuts => tr("Keyboard Shortcuts"),
            PrefsTab::About => tr("About"),
        };

        let active_bg = if is_dark {
            gpui::white().opacity(0.12)
        } else {
            gpui::black().opacity(0.095)
        };
        let hover_bg = if is_dark {
            gpui::white().opacity(0.07)
        } else {
            gpui::black().opacity(0.055)
        };
        let is_client_decorated = matches!(window.window_decorations(), Decorations::Client { .. });
        let client_tiling = client_tiling(window);
        sync_linux_client_corners(window, client_tiling);

        let button_layout = if is_client_decorated && !is_fullscreen {
            cx.button_layout()
        } else {
            None
        };
        let make_win_buttons = |buttons: &[Option<WindowButton>]| {
            render_window_control_buttons(buttons, fg, window, |window, _| {
                window.remove_window();
            })
        };
        let left_win_buttons = button_layout
            .as_ref()
            .map(|l| make_win_buttons(&l.left))
            .unwrap_or_default();
        let right_win_buttons = button_layout
            .as_ref()
            .map(|l| make_win_buttons(&l.right))
            .unwrap_or_default();
        let (tl_r, tr_r, bl_r, br_r) = match client_tiling {
            Some(tiling) => {
                let r = px(12.0);
                (
                    if !tiling.top && !tiling.left {
                        r
                    } else {
                        px(0.0)
                    },
                    if !tiling.top && !tiling.right {
                        r
                    } else {
                        px(0.0)
                    },
                    if !tiling.bottom && !tiling.left {
                        r
                    } else {
                        px(0.0)
                    },
                    if !tiling.bottom && !tiling.right {
                        r
                    } else {
                        px(0.0)
                    },
                )
            }
            None => (px(0.0), px(0.0), px(0.0), px(0.0)),
        };

        div()
            .id("preferences-window")
            .size_full()
            .relative()
            .overflow_hidden()
            .when_some(client_tiling, |d, tiling| {
                apply_csd_border_and_radii(d, tiling, border)
            })
            .flex()
            .text_color(fg)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.font_picker_open {
                        this.font_picker_open = false;
                        cx.notify();
                    }
                }),
            )
            .child(
                div()
                    .w(sp(216.0))
                    .flex_shrink_0()
                    .h_full()
                    .bg(sidebar_bg)
                    .rounded_tl(tl_r)
                    .rounded_bl(bl_r)
                    .border_r_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .when(cfg!(target_os = "macos"), |d| {
                        d.child(div().h(px(44.0)).w_full())
                    })
                    .when(!cfg!(target_os = "macos"), |d| {
                        let has_left_btns = !left_win_buttons.is_empty();
                        d.child(
                            div()
                                .h(if has_left_btns { sp(44.0) } else { sp(12.0) })
                                .relative()
                                .px_3()
                                .flex()
                                .items_center()
                                .when(is_client_decorated, |d| {
                                    d.child(render_csd_drag_layer("prefs-sidebar-drag-bg"))
                                })
                                .when(has_left_btns, |d| {
                                    d.child(
                                        div()
                                            .relative()
                                            .flex()
                                            .items_center()
                                            .gap_0p5()
                                            .children(left_win_buttons),
                                    )
                                }),
                        )
                    })
                    .child(
                        div()
                            .mt_1()
                            .mb_1()
                            .px_4()
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(muted)
                            .child(tr("Preferences")),
                    )
                    .child(
                        div()
                            .id("prefs-sidebar-scroll")
                            .flex_1()
                            .overflow_y_scroll()
                            .pb_3()
                            .flex()
                            .flex_col()
                            .gap(sp(2.0))
                            .children(nav_items.into_iter().map(|(tab, icon, label)| {
                                let active = self.active_tab == tab;
                                let icon_color = if active { fg } else { fg.opacity(0.82) };
                                div()
                                    .id(("prefs-nav", tab as usize))
                                    .mx_2()
                                    .px_2p5()
                                    .py(sp(6.0))
                                    .rounded_md()
                                    .border_1()
                                    .border_color(gpui::transparent_black())
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .gap_2p5()
                                    .bg(if active {
                                        active_bg
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .hover(move |s| s.bg(if active { active_bg } else { hover_bg }))
                                    .child(
                                        svg()
                                            .path(icon)
                                            .size(sp(15.0))
                                            .flex_shrink_0()
                                            .text_color(icon_color),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(if active {
                                                gpui::FontWeight::SEMIBOLD
                                            } else {
                                                gpui::FontWeight::NORMAL
                                            })
                                            .text_color(if active { fg } else { fg.opacity(0.88) })
                                            .truncate()
                                            .child(label),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.active_tab = tab;
                                        cx.notify();
                                    }))
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .bg(content_bg)
                    .rounded_tr(tr_r)
                    .rounded_br(br_r)
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(if cfg!(target_os = "macos") {
                                px(46.0).into()
                            } else {
                                gpui::Length::from(sp(46.0))
                            })
                            .relative()
                            .pl_6()
                            .pr_3()
                            .flex()
                            .items_center()
                            .justify_between()
                            .border_b_1()
                            .border_color(border)
                            .when(is_client_decorated, |d| {
                                d.child(render_csd_drag_layer("prefs-content-drag-bg"))
                            })
                            .child(
                                div()
                                    .relative()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_base()
                                    .child(title),
                            )
                            .when(!right_win_buttons.is_empty(), |d| {
                                d.child(
                                    div()
                                        .relative()
                                        .flex()
                                        .items_center()
                                        .gap_0p5()
                                        .children(right_win_buttons),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id("prefs-content-scroll")
                            .flex_1()
                            .min_w_0()
                            .overflow_y_scroll()
                            .p_5()
                            .child(div().w_full().min_w_0().child(match self.active_tab {
                                PrefsTab::Appearance => {
                                    self.render_appearance(is_dark, cx).into_any_element()
                                }
                                PrefsTab::Windows => {
                                    self.render_windows(is_dark, cx).into_any_element()
                                }
                                PrefsTab::Scrolling => {
                                    self.render_scrolling(is_dark, cx).into_any_element()
                                }
                                PrefsTab::Shell => {
                                    self.render_shell(is_dark, cx).into_any_element()
                                }
                                PrefsTab::Ai => self.render_ai(is_dark, cx).into_any_element(),
                                PrefsTab::Shortcuts => {
                                    self.render_shortcuts(is_dark).into_any_element()
                                }
                                PrefsTab::About => self.render_about(is_dark).into_any_element(),
                            })),
                    ),
            )
            .when(self.font_picker_open, |d| {
                d.child(self.render_font_picker(is_dark, cx))
            })
            .when_some(client_tiling, |d, tiling| {
                d.children(render_resize_handles(tiling))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::AgentProfile;
    use crate::ai::sessions::AiSessionRecord;
    use crate::app_state::{
        open_about_window, open_ai_preferences_window, toggle_pin_ai_session_global,
    };

    #[gpui::test]
    async fn open_about_opens_preferences_on_about_tab(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut state = AppState::new();
            state.settings.ai_workspace_roots.clear();
            cx.set_global(state);
            crate::fonts::setup(cx);
            open_about_window(cx);
        });
        cx.run_until_parked();

        let active_tab = cx.update(|cx| {
            let prefs = cx
                .global::<AppState>()
                .preferences_window
                .expect("preferences window should open");
            prefs.read(cx).unwrap().active_tab
        });
        assert_eq!(active_tab, PrefsTab::About);
    }

    #[gpui::test]
    async fn ai_tab_renders_and_manages_individual_saved_sessions(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut state = AppState::new();
            state.settings.ai_enabled = true;
            state.settings.ai_save_sessions = true;
            state.settings.ai_workspace_roots.clear();
            state.ai_sessions.upsert(AiSessionRecord {
                id: "s1".to_string(),
                cwd: "/tmp/proj-a".to_string(),
                title: "claude".to_string(),
                custom_title: Some("Auth refactor".to_string()),
                color: Some("blue".to_string()),
                pinned: false,
                subtopic: Some("Auth".to_string()),
                agent_profile: AgentProfile::Claude,
                agent_session_id: Some("uuid-1".to_string()),
                created_at_ms: 1_000,
                last_active_at_ms: 2_000,
            });
            state.ai_sessions.upsert(AiSessionRecord {
                id: "s2".to_string(),
                cwd: "/tmp/proj-b".to_string(),
                title: "Fix sidebar".to_string(),
                custom_title: None,
                color: None,
                pinned: false,
                subtopic: None,
                agent_profile: AgentProfile::Agy,
                agent_session_id: None,
                created_at_ms: 1_500,
                last_active_at_ms: 3_000,
            });
            cx.set_global(state);
            crate::fonts::setup(cx);
            open_ai_preferences_window(cx);
        });
        cx.run_until_parked();

        cx.update(|cx| {
            let prefs = cx
                .global::<AppState>()
                .preferences_window
                .expect("preferences window should open");
            assert_eq!(prefs.read(cx).unwrap().active_tab, PrefsTab::Ai);
            assert!(!prefs.read(cx).unwrap().ai_sessions_expanded);
            let _ = prefs.update(cx, |win, _, cx| {
                win.ai_sessions_expanded = true;
                cx.notify();
            });
        });
        cx.run_until_parked();

        cx.update(|cx| {
            toggle_pin_ai_session_global("s1", cx);
            assert!(
                cx.global::<AppState>()
                    .ai_sessions
                    .get("s1")
                    .unwrap()
                    .pinned
            );

            assert_eq!(cx.global_mut::<AppState>().ai_sessions.clear_unpinned(), 1);
            assert_eq!(cx.global::<AppState>().ai_sessions.sessions.len(), 1);
            assert!(cx.global::<AppState>().ai_sessions.get("s1").is_some());
            assert!(cx.global::<AppState>().ai_sessions.get("s2").is_none());

            assert!(cx.global_mut::<AppState>().ai_sessions.remove("s1"));
            assert!(cx.global::<AppState>().ai_sessions.sessions.is_empty());
        });
        cx.run_until_parked();
    }
}
