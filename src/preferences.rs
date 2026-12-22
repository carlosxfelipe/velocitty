use gpui::{
    Context, Decorations, Entity, FocusHandle, Focusable, Hsla, KeyDownEvent, MouseButton,
    SharedString, Window, WindowAppearance, WindowButton, div, font, prelude::*, px, rems, rgb,
    svg,
};

use crate::ai::hooks::{
    HookInstallStatus, HookTarget, inspect_hook_status, install_hook_target, remove_hook_target,
};
use crate::ai::projects::expand_tilde;
use crate::ai::{AgentProfile, AvailableAgents, SkillLaunchMode, detect_available_agents};
use crate::app_state::{AppState, notify_all_windows_ai_sessions, notify_all_windows_settings, sp};
use crate::config::{
    ColorScheme, CursorBlink, CursorShape, LaunchAction, ScrollbarVisibility, home_dir,
};
use crate::i18n::tr;
use crate::palette::{CustomColor, Palette, PaletteScheme};
use crate::shell::{format_with_tilde, installed_shells};
use crate::text_input::TextInput;
use crate::window::{
    apply_csd_border_and_radii, client_tiling, render_csd_drag_layer, render_resize_handles,
    render_window_control_buttons, sync_linux_client_corners,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefsTab {
    Appearance,
    Windows,
    Scrolling,
    Shell,
    Ai,
    Shortcuts,
}

pub fn appearance_is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

pub struct PreferencesWindow {
    focus_handle: FocusHandle,
    active_tab: PrefsTab,
    available_fonts: Vec<String>,
    font_picker_open: bool,
    font_search_input: Entity<TextInput>,
    font_search_query: String,
    startup_cmd_input: Entity<TextInput>,
    workspace_root_input: Entity<TextInput>,
    workspace_root_text: String,
    workspace_root_error: Option<String>,
    available_agents: AvailableAgents,
    ai_hook_notice: Option<(bool, String)>,
    last_is_dark: Option<bool>,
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
            last_is_dark: Some(is_dark),
        }
    }

    fn rescan_agents(&mut self, cx: &mut Context<Self>) {
        let path_env = std::env::var("PATH").ok();
        self.available_agents = detect_available_agents(&home_dir(), path_env.as_deref());
        cx.notify();
    }

    fn add_workspace_root(&mut self, cx: &mut Context<Self>) {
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

    fn render_appearance(&self, is_dark: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let state = cx.global::<AppState>();
        let settings = state.settings.clone();
        let palettes = state.palettes.clone();
        let theme = ui_theme(is_dark);
        let (card_bg, fg, muted, border, accent, accent_fg) = (
            theme.card_bg,
            theme.fg,
            theme.muted,
            theme.border,
            theme.accent,
            theme.accent_fg,
        );
        let system_dark = is_dark;

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(section_header(tr("Palette"), muted))
            .child(
                div()
                    .p_3()
                    .rounded_lg()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(choice_row(
                        "scheme",
                        tr("Follow System Style"),
                        &[
                            (ColorScheme::System, tr("Follow System")),
                            (ColorScheme::Light, tr("Light Style")),
                            (ColorScheme::Dark, tr("Dark Style")),
                        ],
                        settings.color_scheme,
                        fg,
                        muted,
                        (accent, accent_fg),
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.color_scheme = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child({
                        let mut grid = div().w_full().grid().grid_cols(3).gap_3();
                        for palette in palettes {
                            let selected = palette.id == settings.palette;
                            let scheme = palette.variant(settings.color_scheme, system_dark);
                            grid = grid.child(render_palette_card(
                                &palette, scheme, selected, fg, accent, cx,
                            ));
                        }
                        grid
                    }),
            )
            .child(section_header(tr("Window"), muted))
            .child(
                div()
                    .rounded_lg()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .child(switch_row(
                        "window-blur",
                        tr("Window Blur"),
                        Some(tr(
                            "Apply a translucent blur effect behind the terminal window",
                        )),
                        settings.window_blur,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.window_blur = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .when(settings.window_blur, |d| {
                        d.child(div().h(px(1.0)).bg(border))
                            .child(stepper_row(
                                "window-opacity",
                                tr("Background Opacity"),
                                format!("{:.0}%", (settings.window_opacity * 100.0).round()),
                                fg,
                                muted,
                                cx,
                                |delta, cx| {
                                    adjust_opacity_step(cx, delta, |s| &mut s.window_opacity);
                                },
                            ))
                            .child(div().h(px(1.0)).bg(border))
                            .child(stepper_row(
                                "header-opacity",
                                tr("Header Opacity"),
                                format!("{:.0}%", (settings.header_opacity * 100.0).round()),
                                fg,
                                muted,
                                cx,
                                |delta, cx| {
                                    adjust_opacity_step(cx, delta, |s| &mut s.header_opacity);
                                },
                            ))
                    }),
            )
            .child(section_header(tr("Text"), muted))
            .child(
                div()
                    .rounded_lg()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .child(switch_row(
                        "use-sys-font",
                        tr("Use System _Font"),
                        None,
                        settings.use_system_font,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.use_system_font = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .when(!settings.use_system_font, |d| {
                        let current_font = settings.font_family.clone();
                        let display_font: SharedString = if current_font.trim().is_empty() {
                            crate::config::default_monospace_family().into()
                        } else {
                            current_font.clone().into()
                        };
                        d.child(div().h(px(1.0)).bg(border))
                            .child(
                                div()
                                    .px_4()
                                    .py_2p5()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_4()
                                    .child(div().text_sm().child(tr("Font")))
                                    .child(
                                        div()
                                            .id("font-dropdown-btn")
                                            .w(sp(240.0))
                                            .h(sp(30.0))
                                            .px_2p5()
                                            .rounded_md()
                                            .bg(fg.opacity(0.08))
                                            .hover(|s| s.bg(fg.opacity(0.14)))
                                            .border_1()
                                            .border_color(if self.font_picker_open {
                                                accent
                                            } else {
                                                border
                                            })
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font(font(display_font.clone()))
                                                    .truncate()
                                                    .child(display_font),
                                            )
                                            .child(
                                                svg()
                                                    .path("icons/down.svg")
                                                    .size(sp(12.0))
                                                    .text_color(muted),
                                            )
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.font_picker_open = !this.font_picker_open;
                                                if this.font_picker_open {
                                                    this.font_search_query.clear();
                                                    this.font_search_input
                                                        .update(cx, |inp, cx| inp.set_text("", cx));
                                                    let focus = this
                                                        .font_search_input
                                                        .read(cx)
                                                        .focus_handle
                                                        .clone();
                                                    focus.focus(window, cx);
                                                }
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(div().h(px(1.0)).bg(border))
                            .child(stepper_row(
                                "font-size",
                                "Font Size",
                                format!("{:.0} pt", settings.font_size),
                                fg,
                                muted,
                                cx,
                                |delta, cx| {
                                    let s = &mut cx.global_mut::<AppState>().settings;
                                    s.font_size = (s.font_size + delta as f32).clamp(6.0, 48.0);
                                    notify_all_windows_settings(cx);
                                },
                            ))
                    })
                    .child(div().h(px(1.0)).bg(border))
                    .child(stepper_row(
                        "line-spacing",
                        tr("Line Spacing"),
                        format!("{:.1}", settings.line_spacing),
                        fg,
                        muted,
                        cx,
                        |delta, cx| {
                            let s = &mut cx.global_mut::<AppState>().settings;
                            s.line_spacing =
                                ((s.line_spacing + delta as f32 * 0.1) * 10.0).round() / 10.0;
                            s.clamp();
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(stepper_row(
                        "col-spacing",
                        tr("Column Spacing"),
                        format!("{:.1}", settings.column_spacing),
                        fg,
                        muted,
                        cx,
                        |delta, cx| {
                            let s = &mut cx.global_mut::<AppState>().settings;
                            s.column_spacing =
                                ((s.column_spacing + delta as f32 * 0.1) * 10.0).round() / 10.0;
                            s.clamp();
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(switch_row(
                        "disable-ligatures",
                        tr("Disable Ligatures"),
                        Some(tr(
                            "Turn off programming font ligatures such as -> and != in the terminal",
                        )),
                        settings.disable_ligatures,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.disable_ligatures = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(switch_row(
                        "bold-bright",
                        tr("Bright Colors for Bold"),
                        None,
                        settings.bold_is_bright,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.bold_is_bright = val;
                            notify_all_windows_settings(cx);
                        },
                    )),
            )
    }

    fn render_windows(&self, is_dark: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<AppState>().settings.clone();
        let theme = ui_theme(is_dark);
        let (card_bg, fg, muted, border, accent, accent_fg) = (
            theme.card_bg,
            theme.fg,
            theme.muted,
            theme.border,
            theme.accent,
            theme.accent_fg,
        );

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(section_header(tr("Windows"), muted))
            .child(
                div()
                    .rounded_lg()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .child(stepper_row(
                        "def-cols",
                        tr("Columns"),
                        format!("{}", settings.default_columns),
                        fg,
                        muted,
                        cx,
                        |delta, cx| {
                            let s = &mut cx.global_mut::<AppState>().settings;
                            s.default_columns =
                                (s.default_columns as i32 + delta * 4).clamp(20, 400) as u16;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(stepper_row(
                        "def-rows",
                        tr("Rows"),
                        format!("{}", settings.default_rows),
                        fg,
                        muted,
                        cx,
                        |delta, cx| {
                            let s = &mut cx.global_mut::<AppState>().settings;
                            s.default_rows =
                                (s.default_rows as i32 + delta * 2).clamp(5, 200) as u16;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(choice_row(
                        "launch-action",
                        tr("New Terminal Opens"),
                        &[
                            (LaunchAction::Tab, tr("In a Tab")),
                            (LaunchAction::Window, tr("In a Window")),
                        ],
                        settings.launch_action,
                        fg,
                        muted,
                        (accent, accent_fg),
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.launch_action = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(choice_row(
                        "win-folders",
                        tr("Shorten Paths"),
                        &[
                            (0u8, tr("Don't Shorten")),
                            (1, tr("Last Folder")),
                            (2, tr("Last Two Folders")),
                            (3, tr("Last Three Folders")),
                        ],
                        settings.window_folders,
                        fg,
                        muted,
                        (accent, accent_fg),
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.window_folders = val;
                            notify_all_windows_settings(cx);
                        },
                    )),
            )
            .child(section_header(tr("Tabs"), muted))
            .child(
                div()
                    .rounded_lg()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .child(choice_row(
                        "tab-folders",
                        tr("Shorten Paths"),
                        &[
                            (0u8, tr("Don't Shorten")),
                            (1, tr("Last Folder")),
                            (2, tr("Last Two Folders")),
                            (3, tr("Last Three Folders")),
                        ],
                        settings.tab_folders,
                        fg,
                        muted,
                        (accent, accent_fg),
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.tab_folders = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(switch_row(
                        "highlight-running",
                        tr("Highlight Running Commands"),
                        Some(tr(
                            "Color the tab and the headerbar while a command is running",
                        )),
                        settings.highlight_running,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.highlight_running = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(switch_row(
                        "highlight-sessions",
                        tr("Highlight Remote and Admin Sessions"),
                        Some(tr(
                            "Color the tab and the headerbar for remote and admin sessions",
                        )),
                        settings.highlight_sessions,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.highlight_sessions = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(switch_row(
                        "visual-bell",
                        tr("Visual Bell"),
                        Some(tr("Flash the headerbar when a program rings the bell")),
                        settings.visual_bell,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.visual_bell = val;
                            notify_all_windows_settings(cx);
                        },
                    )),
            )
    }

    fn render_scrolling(&self, is_dark: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<AppState>().settings.clone();
        let theme = ui_theme(is_dark);
        let (card_bg, fg, muted, border, accent, accent_fg) = (
            theme.card_bg,
            theme.fg,
            theme.muted,
            theme.border,
            theme.accent,
            theme.accent_fg,
        );

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(section_header(tr("Scrolling"), muted))
            .child(
                div()
                    .rounded_lg()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .child(choice_row(
                        "scrollbars",
                        tr("Scrollbars"),
                        &[
                            (ScrollbarVisibility::System, tr("Use System Scrollbars")),
                            (ScrollbarVisibility::Always, tr("Always Visible")),
                            (ScrollbarVisibility::Never, tr("Hidden")),
                        ],
                        settings.scrollbars,
                        fg,
                        muted,
                        (accent, accent_fg),
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.scrollbars = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(switch_row(
                        "copy-on-select",
                        tr("Copy text to the clipboard when selected"),
                        None,
                        settings.copy_on_select,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.copy_on_select = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(switch_row(
                        "allow-program-copy",
                        tr("Let programs copy text to the clipboard"),
                        None,
                        settings.allow_program_copy,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.allow_program_copy = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(switch_row(
                        "scroll-keystroke",
                        tr("Scroll to the bottom when you press a key"),
                        None,
                        settings.scroll_on_keystroke,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.scroll_on_keystroke = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(switch_row(
                        "scroll-output",
                        tr("Scroll to the bottom when new output is printed"),
                        None,
                        settings.scroll_on_output,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.scroll_on_output = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(switch_row(
                        "limit-scrollback",
                        tr("Limit the number of printed lines"),
                        None,
                        settings.limit_scrollback,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.limit_scrollback = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .when(settings.limit_scrollback, |d| {
                        d.child(div().h(px(1.0)).bg(border)).child(stepper_row(
                            "scrollback-lines",
                            tr("Lines"),
                            format!("{}", settings.scrollback_lines),
                            fg,
                            muted,
                            cx,
                            |delta, cx| {
                                let s = &mut cx.global_mut::<AppState>().settings;
                                s.scrollback_lines = (s.scrollback_lines as i64
                                    + delta as i64 * 1000)
                                    .clamp(0, 1_000_000)
                                    as usize;
                                notify_all_windows_settings(cx);
                            },
                        ))
                    }),
            )
    }

    fn render_shell(&self, is_dark: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<AppState>().settings.clone();
        let theme = ui_theme(is_dark);
        let (card_bg, fg, muted, border, accent, accent_fg) = (
            theme.card_bg,
            theme.fg,
            theme.muted,
            theme.border,
            theme.accent,
            theme.accent_fg,
        );

        let mut shells = vec![(String::new(), tr("System Default").to_string())];
        shells.extend(installed_shells());
        if !settings.shell.is_empty() && !shells.iter().any(|(p, _)| p == &settings.shell) {
            shells.push((settings.shell.clone(), settings.shell.clone()));
        }

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(section_header(tr("Shell"), muted))
            .child(
                div()
                    .rounded_lg()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px_4()
                            .py_2p5()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_4()
                            .child(div().text_sm().child(tr("Shell")))
                            .child(div().flex().flex_wrap().gap_1p5().children(
                                shells.into_iter().enumerate().map(|(idx, (path, label))| {
                                    let active = settings.shell == path;
                                    div()
                                        .id(("shell-opt", idx))
                                        .px_2p5()
                                        .py_1()
                                        .rounded_md()
                                        .cursor_pointer()
                                        .text_xs()
                                        .bg(if active { accent } else { fg.opacity(0.08) })
                                        .when(!active, |d| d.hover(|s| s.bg(fg.opacity(0.16))))
                                        .when(active, |d| d.hover(|s| s.bg(accent.opacity(0.88))))
                                        .text_color(if active { accent_fg } else { fg })
                                        .child(label)
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            cx.global_mut::<AppState>().settings.shell =
                                                path.clone();
                                            notify_all_windows_settings(cx);
                                        }))
                                }),
                            )),
                    )
                    .child(div().h(px(1.0)).bg(border))
                    .child(
                        div()
                            .px_4()
                            .py_2p5()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_4()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_sm().child(tr("Startup Command")))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(tr("Command to run at start")),
                                    ),
                            )
                            .child(div().w(sp(240.0)).child(self.startup_cmd_input.clone())),
                    ),
            )
            .child(section_header(tr("Prompt"), muted))
            .child(
                div()
                    .rounded_lg()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .child(choice_row(
                        "cursor-shape",
                        tr("Cursor Shape"),
                        &[
                            (CursorShape::Block, tr("Block")),
                            (CursorShape::IBeam, tr("I-Beam")),
                            (CursorShape::Underline, tr("Underline")),
                        ],
                        settings.cursor_shape,
                        fg,
                        muted,
                        (accent, accent_fg),
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.cursor_shape = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(choice_row(
                        "cursor-blink",
                        tr("Cursor Blinking"),
                        &[
                            (CursorBlink::System, tr("Follow System")),
                            (CursorBlink::On, tr("Enabled")),
                            (CursorBlink::Off, tr("Disabled")),
                        ],
                        settings.cursor_blink,
                        fg,
                        muted,
                        (accent, accent_fg),
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.cursor_blink = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(choice_row(
                        "prompt-folders",
                        tr("Shorten Paths"),
                        &[
                            (0u8, tr("Don't Shorten")),
                            (1, tr("Last Folder")),
                            (2, tr("Last Two Folders")),
                            (3, tr("Last Three Folders")),
                        ],
                        settings.prompt_folders,
                        fg,
                        muted,
                        (accent, accent_fg),
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.prompt_folders = val;
                            notify_all_windows_settings(cx);
                        },
                    )),
            )
    }

    fn render_ai(&self, is_dark: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<AppState>().settings.clone();
        let theme = ui_theme(is_dark);
        let (card_bg, fg, muted, border, accent, accent_fg) = (
            theme.card_bg,
            theme.fg,
            theme.muted,
            theme.border,
            theme.accent,
            theme.accent_fg,
        );
        let ok_col: Hsla = rgb(0x2ec27e).into();
        let warn_col: Hsla = rgb(0xe5a50a).into();
        let err_col: Hsla = rgb(0xe01b24).into();

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(section_header(tr("General"), muted))
            .child(
                div()
                    .rounded_lg()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .child(switch_row(
                        "ai-enabled",
                        tr("Enable AI Integration"),
                        Some(tr("Expose tab hook environment and agent status features")),
                        settings.ai_enabled,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.ai_enabled = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .when(settings.ai_enabled, |d| {
                        d.child(div().h(px(1.0)).bg(border)).child(
                            div()
                                .px_4()
                                .py_2p5()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_4()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(div().text_sm().child(tr("Default Agent")))
                                        .child(div().text_xs().text_color(muted).child(tr(
                                            "CLI agent used when launching AI actions",
                                        ))),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .children(AgentProfile::ALL.into_iter().enumerate().map(
                                            |(idx, agent)| {
                                                let active = settings.ai_default_agent == agent;
                                                let installed =
                                                    self.available_agents.is_available(agent);
                                                div()
                                                    .id(("ai-agent-opt", idx as u64))
                                                    .px_2p5()
                                                    .py_1()
                                                    .rounded_md()
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .bg(if active {
                                                        accent
                                                    } else {
                                                        fg.opacity(0.08)
                                                    })
                                                    .when(!active, |b| {
                                                        b.hover(|s| s.bg(fg.opacity(0.16)))
                                                    })
                                                    .when(active, |b| {
                                                        b.hover(|s| s.bg(accent.opacity(0.88)))
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .when(installed, |b| {
                                                        b.child(
                                                            div()
                                                                .w(sp(6.0))
                                                                .h(sp(6.0))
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
                                                            .text_color(if active {
                                                                accent_fg
                                                            } else if installed {
                                                                fg
                                                            } else {
                                                                muted
                                                            })
                                                            .child(agent.display_name()),
                                                    )
                                                    .on_click(cx.listener(move |_, _, _, cx| {
                                                        cx.global_mut::<AppState>()
                                                            .settings
                                                            .ai_default_agent = agent;
                                                        notify_all_windows_settings(cx);
                                                    }))
                                            },
                                        ))
                                        .child(
                                            div()
                                                .id("ai-rescan-agents")
                                                .w(sp(26.0))
                                                .h(sp(26.0))
                                                .rounded_md()
                                                .cursor_pointer()
                                                .bg(fg.opacity(0.08))
                                                .hover(|s| s.bg(fg.opacity(0.16)))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    svg()
                                                        .path("icons/refresh.svg")
                                                        .size(sp(13.0))
                                                        .text_color(fg),
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.rescan_agents(cx);
                                                })),
                                        ),
                                ),
                        )
                    }),
            )
            .when(settings.ai_enabled, |d| {
                d.child(section_header(tr("Activity & Titles"), muted))
                    .child(
                        div()
                            .rounded_lg()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .flex_col()
                            .child(switch_row(
                                "ai-show-activity",
                                tr("Show Agent Activity"),
                                Some(tr("Display working, waiting, and done indicators on tabs")),
                                settings.ai_show_activity,
                                fg,
                                muted,
                                accent,
                                cx,
                                |val, cx| {
                                    cx.global_mut::<AppState>().settings.ai_show_activity = val;
                                    notify_all_windows_settings(cx);
                                },
                            ))
                            .child(div().h(px(1.0)).bg(border))
                            .child(switch_row(
                                "ai-adopt-titles",
                                tr("Adopt Agent Tab Titles"),
                                Some(tr("Use concise task titles reported by running agents")),
                                settings.ai_adopt_agent_titles,
                                fg,
                                muted,
                                accent,
                                cx,
                                |val, cx| {
                                    cx.global_mut::<AppState>()
                                        .settings
                                        .ai_adopt_agent_titles = val;
                                    notify_all_windows_settings(cx);
                                },
                            )),
                    )
                    .child(section_header(tr("Sessions"), muted))
                    .child({
                        let saved_count = cx.global::<AppState>().ai_sessions.sessions.len();
                        div()
                            .rounded_lg()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .flex_col()
                            .child(switch_row(
                                "ai-save-sessions",
                                tr("Save AI Session History"),
                                Some(tr(
                                    "Remember agent sessions to resume or fork later in Overview",
                                )),
                                settings.ai_save_sessions,
                                fg,
                                muted,
                                accent,
                                cx,
                                |val, cx| {
                                    cx.global_mut::<AppState>().settings.ai_save_sessions = val;
                                    notify_all_windows_settings(cx);
                                },
                            ))
                            .when(saved_count > 0, |card| {
                                card.child(div().h(px(1.0)).bg(border)).child(
                                    div()
                                        .px_4()
                                        .py_2p5()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_4()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .text_color(fg)
                                                        .child(tr("Saved Sessions")),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(muted)
                                                        .child(format!("{saved_count}")),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("ai-clear-sessions")
                                                .px_2p5()
                                                .py_1()
                                                .rounded_md()
                                                .cursor_pointer()
                                                .bg(fg.opacity(0.08))
                                                .hover(|s| s.bg(fg.opacity(0.16)))
                                                .text_xs()
                                                .text_color(fg)
                                                .child(tr("Clear"))
                                                .on_click(cx.listener(|_, _, _, cx| {
                                                    cx.global_mut::<AppState>()
                                                        .ai_sessions
                                                        .clear_all();
                                                    notify_all_windows_ai_sessions(cx);
                                                })),
                                        ),
                                )
                            })
                    })
                    .child(section_header(tr("Skills"), muted))
                    .child(
                        div()
                            .rounded_lg()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .flex_col()
                            .child(choice_row(
                                "ai-skill-mode",
                                tr("Skill Launch Mode"),
                                &[
                                    (SkillLaunchMode::Draft, tr("Stage Draft")),
                                    (SkillLaunchMode::Immediate, tr("Run Immediately")),
                                ],
                                settings.ai_skill_launch_mode,
                                fg,
                                muted,
                                (accent, accent_fg),
                                cx,
                                |val, cx| {
                                    cx.global_mut::<AppState>().settings.ai_skill_launch_mode = val;
                                    notify_all_windows_settings(cx);
                                },
                            )),
                    )
                    .child(section_header(tr("Projects Sidebar"), muted))
                    .child(
                        div()
                            .rounded_lg()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .flex_col()
                            .child(switch_row(
                                "ai-sidebar-enabled",
                                tr("Enable Projects Sidebar"),
                                Some(tr(
                                    "Show a collapsible sidebar grouping tabs and AI sessions by project",
                                )),
                                settings.ai_sidebar_enabled,
                                fg,
                                muted,
                                accent,
                                cx,
                                |val, cx| {
                                    let state = &mut cx.global_mut::<AppState>().settings;
                                    state.ai_sidebar_enabled = val;
                                    if val {
                                        state.ai_sidebar_open = true;
                                    }
                                    notify_all_windows_settings(cx);
                                },
                            ))
                            .when(settings.ai_sidebar_enabled, |card| {
                                let roots = settings.ai_workspace_roots.clone();
                                card.child(div().h(px(1.0)).bg(border))
                                    .child(switch_row(
                                        "ai-sidebar-open",
                                        tr("Open Sidebar on Startup"),
                                        None,
                                        settings.ai_sidebar_open,
                                        fg,
                                        muted,
                                        accent,
                                        cx,
                                        |val, cx| {
                                            cx.global_mut::<AppState>().settings.ai_sidebar_open =
                                                val;
                                            notify_all_windows_settings(cx);
                                        },
                                    ))
                                    .child(div().h(px(1.0)).bg(border))
                                    .child(switch_row(
                                        "ai-only-context-folders",
                                        tr("Only Show AI Context Folders"),
                                        Some(tr(
                                            "Filter folders to *-Hub or directories with AGENTS.md / CLAUDE.md",
                                        )),
                                        settings.ai_only_context_folders,
                                        fg,
                                        muted,
                                        accent,
                                        cx,
                                        |val, cx| {
                                            cx.global_mut::<AppState>()
                                                .settings
                                                .ai_only_context_folders = val;
                                            notify_all_windows_settings(cx);
                                        },
                                    ))
                                    .child(div().h(px(1.0)).bg(border))
                                    .child(
                                        div()
                                            .px_4()
                                            .py_3()
                                            .flex()
                                            .flex_col()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .text_color(fg)
                                                            .child(tr("Workspace Folders")),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(muted)
                                                            .child(tr(
                                                                "Parent directories scanned for projects",
                                                            )),
                                                    ),
                                            )
                                            .when(!roots.is_empty(), |list| {
                                                list.child(
                                                    div().flex().flex_col().gap_1().children(
                                                        roots.into_iter().enumerate().map(
                                                            |(idx, root)| {
                                                                let display = format_with_tilde(
                                                                    std::path::Path::new(&root),
                                                                );
                                                                div()
                                                                    .id(("ws-root", idx as u64))
                                                                    .px_2p5()
                                                                    .py_1()
                                                                    .rounded_md()
                                                                    .bg(fg.opacity(0.06))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_between()
                                                                    .gap_2()
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .text_xs()
                                                                            .text_color(fg)
                                                                            .truncate()
                                                                            .child(display),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .id((
                                                                                "ws-root-del",
                                                                                idx as u64,
                                                                            ))
                                                                            .w(sp(20.0))
                                                                            .h(sp(20.0))
                                                                            .rounded_md()
                                                                            .cursor_pointer()
                                                                            .hover(|s| {
                                                                                s.bg(fg.opacity(0.14))
                                                                            })
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_center()
                                                                            .child(
                                                                                svg()
                                                                                    .path(
                                                                                        "icons/close.svg",
                                                                                    )
                                                                                    .size(sp(10.0))
                                                                                    .text_color(muted),
                                                                            )
                                                                            .on_click(cx.listener(
                                                                                move |_, _, _, cx| {
                                                                                    let roots = &mut cx
                                                                                        .global_mut::<AppState>()
                                                                                        .settings
                                                                                        .ai_workspace_roots;
                                                                                    if idx < roots.len() {
                                                                                        roots.remove(idx);
                                                                                        notify_all_windows_settings(cx);
                                                                                    }
                                                                                },
                                                                            )),
                                                                    )
                                                            },
                                                        ),
                                                    ),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .child(self.workspace_root_input.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("ws-root-add")
                                                            .px_3()
                                                            .py_1()
                                                            .rounded_md()
                                                            .cursor_pointer()
                                                            .bg(accent)
                                                            .hover(|s| s.bg(accent.opacity(0.88)))
                                                            .text_xs()
                                                            .font_weight(gpui::FontWeight::MEDIUM)
                                                            .text_color(accent_fg)
                                                            .child(tr("Add"))
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.add_workspace_root(cx);
                                                                },
                                                            )),
                                                    ),
                                            )
                                            .when_some(
                                                self.workspace_root_error.as_ref(),
                                                |col, err| {
                                                    col.child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(err_col)
                                                            .child(err.clone()),
                                                    )
                                                },
                                            ),
                                    )
                            }),
                    )
                    .child(section_header(tr("Agent Hooks"), muted))
                    .child(
                        div()
                            .rounded_lg()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .flex_col()
                            .children(HookTarget::ALL.into_iter().enumerate().map(|(idx, target)| {
                                let status = inspect_hook_status(target);
                                let (status_label, status_bg, status_fg) = match status {
                                    HookInstallStatus::Installed => {
                                        (tr("Installed"), ok_col.opacity(0.18), ok_col)
                                    }
                                    HookInstallStatus::NeedsUpdate => {
                                        (tr("Update Available"), warn_col.opacity(0.20), warn_col)
                                    }
                                    HookInstallStatus::NotInstalled => {
                                        (tr("Not Installed"), fg.opacity(0.08), muted)
                                    }
                                    HookInstallStatus::InvalidConfig => {
                                        (tr("Invalid Config"), err_col.opacity(0.18), err_col)
                                    }
                                };
                                let show_install = status != HookInstallStatus::Installed;
                                let install_label = if matches!(
                                    status,
                                    HookInstallStatus::NeedsUpdate
                                        | HookInstallStatus::InvalidConfig
                                ) {
                                    tr("Update")
                                } else {
                                    tr("Install")
                                };
                                let show_remove = status != HookInstallStatus::NotInstalled;

                                div()
                                    .flex()
                                    .flex_col()
                                    .when(idx > 0, |row| row.child(div().h(px(1.0)).bg(border)))
                                    .child(
                                        div()
                                            .px_4()
                                            .py_2p5()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_4()
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .text_color(fg)
                                                            .child(target.display_name()),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(muted)
                                                            .child(target.config_display_path()),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .px_2()
                                                            .py_0p5()
                                                            .rounded_full()
                                                            .bg(status_bg)
                                                            .text_xs()
                                                            .font_weight(
                                                                gpui::FontWeight::MEDIUM,
                                                            )
                                                            .text_color(status_fg)
                                                            .child(status_label),
                                                    )
                                                    .when(show_install, |btns| {
                                                        btns.child(
                                                            div()
                                                                .id(("hook-install", idx as u64))
                                                                .px_2p5()
                                                                .py_1()
                                                                .rounded_md()
                                                                .cursor_pointer()
                                                                .bg(accent)
                                                                .hover(|s| {
                                                                    s.bg(accent.opacity(0.88))
                                                                })
                                                                .text_xs()
                                                                .font_weight(
                                                                    gpui::FontWeight::MEDIUM,
                                                                )
                                                                .text_color(accent_fg)
                                                                .child(install_label)
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        match install_hook_target(
                                                                            target,
                                                                        ) {
                                                                            Ok(()) => {
                                                                                this.ai_hook_notice =
                                                                                    None;
                                                                            }
                                                                            Err(err) => {
                                                                                this.ai_hook_notice =
                                                                                    Some((
                                                                                        true,
                                                                                        err.to_string(),
                                                                                    ));
                                                                            }
                                                                        }
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                        )
                                                    })
                                                    .when(show_remove, |btns| {
                                                        btns.child(
                                                            div()
                                                                .id(("hook-remove", idx as u64))
                                                                .px_2p5()
                                                                .py_1()
                                                                .rounded_md()
                                                                .cursor_pointer()
                                                                .bg(fg.opacity(0.08))
                                                                .hover(|s| s.bg(fg.opacity(0.16)))
                                                                .text_xs()
                                                                .text_color(fg)
                                                                .child(tr("Remove"))
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        match remove_hook_target(
                                                                            target,
                                                                        ) {
                                                                            Ok(()) => {
                                                                                this.ai_hook_notice =
                                                                                    None;
                                                                            }
                                                                            Err(err) => {
                                                                                this.ai_hook_notice =
                                                                                    Some((
                                                                                        true,
                                                                                        err.to_string(),
                                                                                    ));
                                                                            }
                                                                        }
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                        )
                                                    }),
                                            ),
                                    )
                            })),
                    )
                    .when_some(self.ai_hook_notice.as_ref(), |d, (is_err, msg)| {
                        let col = if *is_err { err_col } else { ok_col };
                        d.child(
                            div()
                                .px_3()
                                .py_2()
                                .rounded_md()
                                .bg(col.opacity(0.14))
                                .border_1()
                                .border_color(col.opacity(0.35))
                                .text_xs()
                                .text_color(fg)
                                .child(msg.clone()),
                        )
                    })
            })
    }

    fn render_shortcuts(&self, is_dark: bool) -> impl IntoElement {
        let theme = ui_theme(is_dark);
        let (card_bg, fg, muted, border) = (theme.card_bg, theme.fg, theme.muted, theme.border);
        let kbd_bg = fg.opacity(0.10);

        let is_mac = cfg!(target_os = "macos");
        let sections: &[(&str, &[(&str, &str)])] = &[
            (
                tr("General"),
                &[
                    (tr("New Tab"), if is_mac { "⌘T" } else { "Ctrl+Shift+T" }),
                    (tr("New Window"), if is_mac { "⌘N" } else { "Ctrl+Shift+N" }),
                    (tr("Close Tab"), if is_mac { "⌘W" } else { "Ctrl+Shift+W" }),
                    (tr("Customize Tab"), "F2"),
                    (tr("View Custom Tabs"), "F3"),
                    (tr("View All Tabs"), "F4"),
                    (
                        tr("Projects Sidebar"),
                        if is_mac { "⌘B" } else { "Ctrl+Shift+B" },
                    ),
                    (
                        tr("Search Projects"),
                        if is_mac {
                            "⌘K / F5"
                        } else {
                            "Ctrl+Shift+K / F5"
                        },
                    ),
                    (
                        tr("Skill Launcher"),
                        if is_mac {
                            "⌘⇧S / F6"
                        } else {
                            "Ctrl+Shift+S / F6"
                        },
                    ),
                    (tr("Main Menu"), "F10"),
                    (tr("Full Screen"), if is_mac { "⌃⌘F / F11" } else { "F11" }),
                    (tr("Preferences"), if is_mac { "⌘," } else { "Ctrl+," }),
                    (
                        tr("Keyboard Shortcuts"),
                        if is_mac {
                            "⌘/ / ⌘⇧?"
                        } else {
                            "Ctrl+Shift+?"
                        },
                    ),
                    (tr("Quit"), if is_mac { "⌘Q" } else { "Ctrl+Shift+Q" }),
                ],
            ),
            (
                tr("Terminal"),
                &[
                    (tr("Copy"), if is_mac { "⌘C" } else { "Ctrl+Shift+C" }),
                    (tr("Paste"), if is_mac { "⌘V" } else { "Ctrl+Shift+V" }),
                    (tr("Select All"), if is_mac { "⌘A" } else { "Ctrl+Shift+A" }),
                    (tr("Find"), if is_mac { "⌘F" } else { "Ctrl+Shift+F" }),
                    (
                        tr("Zoom In"),
                        if is_mac {
                            "⌘+ / ⌘="
                        } else {
                            "Ctrl++ / Ctrl+="
                        },
                    ),
                    (tr("Zoom Out"), if is_mac { "⌘-" } else { "Ctrl+-" }),
                    (tr("Reset Zoom"), if is_mac { "⌘0" } else { "Ctrl+0" }),
                ],
            ),
            (
                tr("Split Panes"),
                &[
                    (
                        tr("Split Vertically"),
                        if is_mac { "⌘D" } else { "Ctrl+Shift+D" },
                    ),
                    (
                        tr("Split Horizontally"),
                        if is_mac { "⌘⇧D" } else { "Ctrl+Shift+E" },
                    ),
                    (
                        tr("Close Active Pane / Tab"),
                        if is_mac { "⌘W" } else { "Ctrl+Shift+W" },
                    ),
                    (
                        tr("Focus Pane Up"),
                        if is_mac { "⌘⌥↑" } else { "Ctrl+Alt+↑" },
                    ),
                    (
                        tr("Focus Pane Down"),
                        if is_mac { "⌘⌥↓" } else { "Ctrl+Alt+↓" },
                    ),
                    (
                        tr("Focus Pane Left"),
                        if is_mac { "⌘⌥←" } else { "Ctrl+Alt+←" },
                    ),
                    (
                        tr("Focus Pane Right"),
                        if is_mac { "⌘⌥→" } else { "Ctrl+Alt+→" },
                    ),
                    (tr("Next Pane"), if is_mac { "⌘]" } else { "Ctrl+Alt+]" }),
                    (
                        tr("Previous Pane"),
                        if is_mac { "⌘[" } else { "Ctrl+Alt+[" },
                    ),
                ],
            ),
            (
                tr("Tabs"),
                &[
                    (
                        tr("Previous Tab"),
                        if is_mac {
                            "Ctrl+Shift+Tab / ⌘⇧[ / Ctrl+PageUp"
                        } else {
                            "Ctrl+Shift+Tab / Ctrl+PageUp"
                        },
                    ),
                    (
                        tr("Next Tab"),
                        if is_mac {
                            "Ctrl+Tab / ⌘⇧] / Ctrl+PageDown"
                        } else {
                            "Ctrl+Tab / Ctrl+PageDown"
                        },
                    ),
                    (tr("Last Active Tab"), "Ctrl+End"),
                    (tr("Move Tab Left"), "Ctrl+Shift+PageUp"),
                    (tr("Move Tab Right"), "Ctrl+Shift+PageDown"),
                    (
                        tr("Switch to Tab 1"),
                        if is_mac { "⌘1 / ⌥1" } else { "Alt+1" },
                    ),
                    (
                        tr("Switch to Tab 2"),
                        if is_mac { "⌘2 / ⌥2" } else { "Alt+2" },
                    ),
                    (
                        tr("Switch to Tab 3"),
                        if is_mac { "⌘3 / ⌥3" } else { "Alt+3" },
                    ),
                    (
                        tr("Switch to Tab 4"),
                        if is_mac { "⌘4 / ⌥4" } else { "Alt+4" },
                    ),
                    (
                        tr("Switch to Tab 5"),
                        if is_mac { "⌘5 / ⌥5" } else { "Alt+5" },
                    ),
                    (
                        tr("Switch to Tab 6"),
                        if is_mac { "⌘6 / ⌥6" } else { "Alt+6" },
                    ),
                    (
                        tr("Switch to Tab 7"),
                        if is_mac { "⌘7 / ⌥7" } else { "Alt+7" },
                    ),
                    (
                        tr("Switch to Tab 8"),
                        if is_mac { "⌘8 / ⌥8" } else { "Alt+8" },
                    ),
                    (
                        tr("Switch to Tab 9"),
                        if is_mac { "⌘9 / ⌥9" } else { "Alt+9" },
                    ),
                    (tr("Switch to Tab 10"), if is_mac { "⌥0" } else { "Alt+0" }),
                    (
                        tr("Detach Tab to Window"),
                        if is_mac { "⌘⌥N" } else { "Ctrl+Alt+N" },
                    ),
                    (
                        tr("Reattach Tab to Main Window"),
                        if is_mac { "⌘⌥R" } else { "Ctrl+Alt+R" },
                    ),
                ],
            ),
        ];

        div()
            .flex()
            .flex_col()
            .gap_5()
            .children(sections.iter().flat_map(|(section_title, items)| {
                [
                    section_header(section_title, muted).into_any_element(),
                    div()
                        .rounded_lg()
                        .bg(card_bg)
                        .border_1()
                        .border_color(border)
                        .flex()
                        .flex_col()
                        .children(items.iter().enumerate().map(|(idx, (label, accel))| {
                            div()
                                .flex()
                                .flex_col()
                                .when(idx > 0, |d| d.child(div().h(px(1.0)).bg(border)))
                                .child(
                                    div()
                                        .px_4()
                                        .py_2p5()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_4()
                                        .child(div().text_sm().text_color(fg).child(*label))
                                        .child(
                                            div()
                                                .px_2()
                                                .py_0p5()
                                                .rounded_sm()
                                                .bg(kbd_bg)
                                                .text_xs()
                                                .text_color(muted)
                                                .child(*accel),
                                        ),
                                )
                        }))
                        .into_any_element(),
                ]
            }))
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
        let sidebar_bg = theme.sidebar_bg;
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
        ];

        let title = match self.active_tab {
            PrefsTab::Appearance => tr("Appearance"),
            PrefsTab::Windows => tr("Windows and Tabs"),
            PrefsTab::Scrolling => tr("Scrolling"),
            PrefsTab::Shell => tr("Shell"),
            PrefsTab::Ai => tr("AI & Agents"),
            PrefsTab::Shortcuts => tr("Keyboard Shortcuts"),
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
        let is_fullscreen = window.is_fullscreen();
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
                            .overflow_y_scroll()
                            .p_5()
                            .child(match self.active_tab {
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
                            }),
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

impl PreferencesWindow {
    fn render_font_picker(&self, is_dark: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = ui_theme(is_dark);
        let (card_bg, fg, muted, border, accent) = (
            theme.card_bg,
            theme.fg,
            theme.muted,
            theme.border,
            theme.accent,
        );
        let current = cx.global::<AppState>().settings.font_family.clone();
        let query = self.font_search_query.trim().to_ascii_lowercase();
        let filtered: Vec<&String> = self
            .available_fonts
            .iter()
            .filter(|name| query.is_empty() || name.to_ascii_lowercase().contains(&query))
            .take(150)
            .collect();

        div()
            .id("font-picker-popover")
            .absolute()
            .right(sp(24.0))
            .bottom(sp(56.0))
            .w(sp(300.0))
            .h(sp(320.0))
            .p_2p5()
            .rounded_xl()
            .bg(card_bg)
            .border_1()
            .border_color(border)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap_2()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.font_search_input.clone())
            .child(
                div()
                    .id("font-picker-list")
                    .flex_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .children(filtered.into_iter().enumerate().map(|(idx, family)| {
                        let selected = *family == current;
                        let family_owned = family.clone();
                        let label: SharedString = family.clone().into();
                        let is_mono = looks_monospace(family);
                        div()
                            .id(("font-opt", idx))
                            .px_2p5()
                            .py_1p5()
                            .rounded_md()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .bg(if selected {
                                accent.opacity(0.22)
                            } else {
                                gpui::transparent_black()
                            })
                            .hover(|s| s.bg(fg.opacity(0.08)))
                            .child(
                                div()
                                    .text_sm()
                                    .font(font(label.clone()))
                                    .text_color(fg)
                                    .truncate()
                                    .child(label),
                            )
                            .when(is_mono, |d| {
                                d.child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(fg.opacity(0.08))
                                        .text_xs()
                                        .text_color(muted)
                                        .child("mono"),
                                )
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.global_mut::<AppState>().settings.font_family =
                                    family_owned.clone();
                                this.font_picker_open = false;
                                this.focus_handle.focus(window, cx);
                                notify_all_windows_settings(cx);
                                cx.notify();
                            }))
                    })),
            )
    }
}

fn looks_monospace(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    const HINTS: &[&str] = &[
        "mono",
        "code",
        "console",
        "courier",
        "menlo",
        "monaco",
        "hack",
        "iosevka",
        "fira",
        "jetbrains",
        "meslo",
        "consolas",
        "cascadia",
        "inconsolata",
        "fantasque",
        "andale",
        "terminus",
        "fixed",
        "victor",
        "geist",
        "berkeley",
        "ibm plex",
        "recursive",
    ];
    HINTS.iter().any(|h| lower.contains(h))
}

pub(crate) struct UiTheme {
    pub sidebar_bg: Hsla,
    pub content_bg: gpui::Rgba,
    pub card_bg: gpui::Rgba,
    pub input_bg: Hsla,
    pub fg: Hsla,
    pub muted: Hsla,
    pub border: Hsla,
    pub accent: Hsla,
    pub accent_fg: Hsla,
}

#[cfg(target_os = "macos")]
fn rgb_u32(c: (u8, u8, u8)) -> u32 {
    (u32::from(c.0) << 16) | (u32::from(c.1) << 8) | u32::from(c.2)
}

#[cfg(target_os = "macos")]
fn perceived_luma(c: (u8, u8, u8)) -> f32 {
    (0.299 * f32::from(c.0) + 0.587 * f32::from(c.1) + 0.114 * f32::from(c.2)) / 255.0
}

#[cfg(target_os = "macos")]
fn macos_accent_rgb(is_dark: bool) -> Option<(u8, u8, u8)> {
    use std::cell::Cell;
    use std::rc::Rc;

    use block2::RcBlock;
    use objc2_app_kit::{
        NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSColor, NSColorSpace,
    };

    let name = unsafe {
        if is_dark {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        }
    };
    let result = Rc::new(Cell::new(None));
    let read_color = {
        let result = result.clone();
        move || {
            let accent = NSColor::controlAccentColor();
            let srgb = NSColorSpace::sRGBColorSpace();
            if let Some(rgb_color) = accent.colorUsingColorSpace(&srgb) {
                let r = (rgb_color.redComponent().clamp(0.0, 1.0) * 255.0).round() as u8;
                let g = (rgb_color.greenComponent().clamp(0.0, 1.0) * 255.0).round() as u8;
                let b = (rgb_color.blueComponent().clamp(0.0, 1.0) * 255.0).round() as u8;
                result.set(Some((r, g, b)));
            }
        }
    };

    if let Some(appearance) = NSAppearance::appearanceNamed(name) {
        let block = RcBlock::new(move || {
            read_color();
        });
        appearance.performAsCurrentDrawingAppearance(&block);
    } else {
        read_color();
    }

    result.get()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum SystemAppearanceEvent {
    AccentColorChanged,
    TextScaleChanged,
}

#[cfg(target_os = "linux")]
static INITIAL_TEXT_SCALE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();

#[cfg(target_os = "linux")]
static TEXT_SCALE_CACHE: parking_lot::RwLock<Option<f32>> = parking_lot::RwLock::new(None);

#[cfg(target_os = "linux")]
pub fn parse_text_scale_factor(raw: &str) -> Option<f32> {
    let val: f64 = raw.trim().parse().ok()?;
    if !val.is_finite() || val <= 0.0 {
        return None;
    }
    Some((val as f32).clamp(0.5, 3.0))
}

#[cfg(target_os = "linux")]
fn query_system_text_scale_factor() -> Option<f32> {
    let out = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "text-scaling-factor"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    parse_text_scale_factor(&raw)
}

#[cfg(target_os = "linux")]
pub fn initial_text_scale_factor() -> f32 {
    *INITIAL_TEXT_SCALE.get_or_init(|| query_system_text_scale_factor().unwrap_or(1.0))
}

#[cfg(target_os = "linux")]
pub fn current_system_text_scale_factor() -> f32 {
    if let Some(cached) = *TEXT_SCALE_CACHE.read() {
        return cached;
    }
    let scale = initial_text_scale_factor();
    *TEXT_SCALE_CACHE.write() = Some(scale);
    scale
}

#[cfg(target_os = "linux")]
pub fn set_cached_text_scale_factor(scale: f32) {
    if scale.is_finite() && scale > 0.0 {
        *TEXT_SCALE_CACHE.write() = Some(scale.clamp(0.5, 3.0));
    }
}

#[cfg(target_os = "macos")]
pub fn observe_system_colors(tx: async_channel::Sender<SystemAppearanceEvent>) {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_app_kit::NSSystemColorsDidChangeNotification;
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};

    let center = NSNotificationCenter::defaultCenter();
    let main_queue = NSOperationQueue::mainQueue();
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        let _ = tx.try_send(SystemAppearanceEvent::AccentColorChanged);
    });
    let name = unsafe { NSSystemColorsDidChangeNotification };
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            Some(&main_queue),
            &block,
        )
    };
    std::mem::forget(observer);
}

#[cfg(target_os = "linux")]
pub fn observe_system_colors(tx: async_channel::Sender<SystemAppearanceEvent>) {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    // Capture the baseline Xft.dpi / text-scaling-factor before any live changes happen.
    let _ = initial_text_scale_factor();

    std::thread::spawn(move || {
        let Ok(mut child) = Command::new("gsettings")
            .args(["monitor", "org.gnome.desktop.interface"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            return;
        };
        let Some(stdout) = child.stdout.take() else {
            return;
        };
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            let Ok(line) = line else {
                break;
            };
            if let Some(rest) = line.trim().strip_prefix("text-scaling-factor:")
                && let Some(scale) = parse_text_scale_factor(rest)
            {
                set_cached_text_scale_factor(scale);
                if tx
                    .try_send(SystemAppearanceEvent::TextScaleChanged)
                    .is_err()
                {
                    break;
                }
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    });
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn observe_system_colors(_tx: async_channel::Sender<SystemAppearanceEvent>) {}

pub(crate) fn ui_theme(is_dark: bool) -> UiTheme {
    #[cfg(target_os = "macos")]
    {
        let fg: Hsla = if is_dark {
            rgb(0xf5f5f7).into()
        } else {
            rgb(0x1d1d1f).into()
        };
        let fallback = if is_dark {
            (0x0a, 0x84, 0xff)
        } else {
            (0x00, 0x7a, 0xff)
        };
        let accent_tuple = macos_accent_rgb(is_dark).unwrap_or(fallback);
        let accent: Hsla = rgb(rgb_u32(accent_tuple)).into();
        let accent_fg: Hsla = if perceived_luma(accent_tuple) > 0.68 {
            rgb(0x1e1e22).into()
        } else {
            gpui::white()
        };
        let (sidebar_bg, content_bg, card_bg, input_bg) = if is_dark {
            (
                Hsla::from(rgb(0x262626)).opacity(0.68),
                rgb(0x1e1e1e),
                rgb(0x2c2c2e),
                rgb(0x1c1c1e).into(),
            )
        } else {
            (
                Hsla::from(rgb(0xececef)).opacity(0.68),
                rgb(0xf5f5f7),
                rgb(0xffffff),
                rgb(0xefeff1).into(),
            )
        };
        return UiTheme {
            sidebar_bg,
            content_bg,
            card_bg,
            input_bg,
            fg,
            muted: fg.opacity(0.58),
            border: fg.opacity(if is_dark { 0.09 } else { 0.08 }),
            accent,
            accent_fg,
        };
    }

    #[cfg(not(target_os = "macos"))]
    {
        let fg: Hsla = if is_dark {
            rgb(0xf3f3f5).into()
        } else {
            rgb(0x2e2e32).into()
        };
        let (sidebar_bg, content_bg, card_bg, input_bg) = if is_dark {
            (
                rgb(0x28282c).into(),
                rgb(0x1e1e22),
                rgb(0x2c2c32),
                rgb(0x1e1e22).into(),
            )
        } else {
            (
                rgb(0xf2f2f4).into(),
                rgb(0xfafafb),
                rgb(0xffffff),
                rgb(0xf2f2f4).into(),
            )
        };
        UiTheme {
            sidebar_bg,
            content_bg,
            card_bg,
            input_bg,
            fg,
            muted: fg.opacity(0.6),
            border: fg.opacity(0.11),
            accent: rgb(0x3584e4).into(),
            accent_fg: gpui::white(),
        }
    }
}

fn input_theme(is_dark: bool) -> (Hsla, Hsla, Hsla, Hsla) {
    let t = ui_theme(is_dark);
    (t.fg, t.input_bg, t.fg.opacity(0.16), t.accent)
}

fn section_header(title: &'static str, color: Hsla) -> impl IntoElement {
    div()
        .text_xs()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(color)
        .child(title)
}

fn switch_row(
    id: &'static str,
    title: &'static str,
    subtitle: Option<&'static str>,
    value: bool,
    fg: Hsla,
    muted: Hsla,
    accent: Hsla,
    cx: &mut Context<PreferencesWindow>,
    on_toggle: impl Fn(bool, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .px_4()
        .py_2p5()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .child(div().text_sm().text_color(fg).child(title))
                .when_some(subtitle, |d, sub| {
                    d.child(div().text_xs().text_color(muted).child(sub))
                }),
        )
        .child(
            div()
                .id(id)
                .w(sp(40.0))
                .h(sp(22.0))
                .p(sp(2.0))
                .rounded_full()
                .cursor_pointer()
                .bg(if value { accent } else { fg.opacity(0.20) })
                .when(!value, |d| d.hover(|s| s.bg(fg.opacity(0.28))))
                .when(value, |d| d.hover(|s| s.bg(accent.opacity(0.88))))
                .flex()
                .items_center()
                .when(value, |d| d.justify_end())
                .child(
                    div()
                        .w(sp(18.0))
                        .h(sp(18.0))
                        .rounded_full()
                        .bg(gpui::white()),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    on_toggle(!value, cx);
                })),
        )
}

fn adjust_opacity_step(
    cx: &mut gpui::App,
    delta: i32,
    field: impl FnOnce(&mut crate::config::Settings) -> &mut f32,
) {
    let s = &mut cx.global_mut::<AppState>().settings;
    let val = field(s);
    *val = ((*val + delta as f32 * 0.05) * 20.0).round() / 20.0;
    s.clamp();
    notify_all_windows_settings(cx);
}

fn stepper_row(
    id: &'static str,
    title: &'static str,
    display: String,
    fg: Hsla,
    muted: Hsla,
    cx: &mut Context<PreferencesWindow>,
    on_step: impl Fn(i32, &mut gpui::App) + Clone + 'static,
) -> impl IntoElement {
    let on_minus = on_step.clone();
    let on_plus = on_step;
    div()
        .px_4()
        .py_2p5()
        .flex()
        .items_center()
        .justify_between()
        .child(div().text_sm().text_color(fg).child(title))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .id((id, 0u64))
                        .w(sp(24.0))
                        .h(sp(24.0))
                        .rounded_md()
                        .bg(fg.opacity(0.08))
                        .hover(|s| s.bg(fg.opacity(0.16)))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .child("−")
                        .on_click(cx.listener(move |_, _, _, cx| on_minus(-1, cx))),
                )
                .child(
                    div()
                        .min_w(sp(64.0))
                        .text_center()
                        .text_xs()
                        .text_color(muted)
                        .child(display),
                )
                .child(
                    div()
                        .id((id, 1u64))
                        .w(sp(24.0))
                        .h(sp(24.0))
                        .rounded_md()
                        .bg(fg.opacity(0.08))
                        .hover(|s| s.bg(fg.opacity(0.16)))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .child("+")
                        .on_click(cx.listener(move |_, _, _, cx| on_plus(1, cx))),
                ),
        )
}

fn choice_row<T: Copy + PartialEq + 'static>(
    id: &'static str,
    title: &'static str,
    choices: &[(T, &'static str)],
    current: T,
    fg: Hsla,
    _muted: Hsla,
    (accent, accent_fg): (Hsla, Hsla),
    cx: &mut Context<PreferencesWindow>,
    on_pick: impl Fn(T, &mut gpui::App) + Clone + 'static,
) -> impl IntoElement {
    div()
        .px_4()
        .py_2p5()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(div().text_sm().text_color(fg).child(title))
        .child(
            div()
                .flex()
                .gap_1p5()
                .children(choices.iter().enumerate().map(|(idx, (val, label))| {
                    let active = *val == current;
                    let val = *val;
                    let cb = on_pick.clone();
                    div()
                        .id((id, idx as u64))
                        .px_2p5()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_xs()
                        .bg(if active { accent } else { fg.opacity(0.08) })
                        .when(!active, |d| d.hover(|s| s.bg(fg.opacity(0.16))))
                        .when(active, |d| d.hover(|s| s.bg(accent.opacity(0.88))))
                        .text_color(if active { accent_fg } else { fg })
                        .child(*label)
                        .on_click(cx.listener(move |_, _, _, cx| cb(val, cx)))
                })),
        )
}

fn render_palette_card(
    palette: &Palette,
    scheme: &PaletteScheme,
    selected: bool,
    fg: Hsla,
    accent: Hsla,
    cx: &mut Context<PreferencesWindow>,
) -> impl IntoElement {
    let id_str = palette.id.clone();
    let display_name: SharedString = palette.display_name.clone().into();
    let bg = scheme.background.to_hsla();
    let text_fg = scheme.foreground.to_hsla();
    let remote = scheme.remote.to_hsla();
    let admin = scheme.admin.to_hsla();
    let c11 = scheme.ansi[10].to_hsla();
    let c13 = scheme.ansi[12].to_hsla();
    let c10 = scheme.ansi[9].to_hsla();
    let c12 = scheme.ansi[11].to_hsla();
    let c15 = scheme.ansi[14].to_hsla();
    let mono = font(crate::config::default_monospace_family());

    div()
        .id(SharedString::from(format!("pal-{}", palette.id)))
        .p_1p5()
        .rounded_lg()
        .cursor_pointer()
        .border_2()
        .border_color(if selected { accent } else { fg.opacity(0.10) })
        .when(!selected, |d| {
            d.hover(|s| s.border_color(accent.opacity(0.6)))
        })
        .flex()
        .flex_col()
        .gap_1p5()
        .on_click(cx.listener(move |_, _, _, cx| {
            cx.global_mut::<AppState>().settings.palette = id_str.clone();
            notify_all_windows_settings(cx);
        }))
        .child(
            div()
                .w_full()
                .h(sp(112.0))
                .p_2()
                .rounded_md()
                .bg(bg)
                .flex()
                .flex_col()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .items_center()
                        .gap_1()
                        .child(div().w(sp(9.0)).h(sp(5.0)).bg(remote))
                        .child(div().w(sp(9.0)).h(sp(5.0)).mr_1().bg(admin))
                        .children(CustomColor::ALL.iter().map(|c| {
                            let (col, _) = scheme.custom_color(*c);
                            div().w(sp(9.0)).h(sp(5.0)).bg(col.to_hsla())
                        })),
                )
                .child(
                    div()
                        .font(mono)
                        .text_size(rems(10.0 / 16.0))
                        .line_height(rems(13.0 / 16.0))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .child(div().text_color(c11).child("user@host"))
                                .child(div().text_color(text_fg).child(":"))
                                .child(div().text_color(c13).child("~"))
                                .child(div().text_color(text_fg).child("$ ls")),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_1()
                                .child(div().text_color(c13).child("Docs"))
                                .child(div().text_color(c11).child("run.sh"))
                                .child(div().text_color(text_fg).child("notes.txt")),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_1p5()
                                .child(div().text_color(c10).child("err"))
                                .child(div().text_color(c12).child("warn"))
                                .child(div().text_color(c15).child("info")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().flex().gap_1().children(
                            (0..8).map(|i| {
                                div().w(sp(12.0)).h(sp(12.0)).bg(scheme.ansi[i].to_hsla())
                            }),
                        ))
                        .child(div().flex().gap_1().children(
                            (8..16).map(|i| {
                                div().w(sp(12.0)).h(sp(12.0)).bg(scheme.ansi[i].to_hsla())
                            }),
                        )),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_center()
                .text_color(fg)
                .child(display_name),
        )
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::parse_text_scale_factor;

    #[test]
    fn text_scale_factor_parsing_validates_and_clamps() {
        assert_eq!(parse_text_scale_factor("1.0\n"), Some(1.0));
        assert_eq!(parse_text_scale_factor(" 1.25 "), Some(1.25));
        assert_eq!(parse_text_scale_factor("0.1"), Some(0.5));
        assert_eq!(parse_text_scale_factor("8.0"), Some(3.0));
        assert_eq!(parse_text_scale_factor("0.0"), None);
        assert_eq!(parse_text_scale_factor("-1.5"), None);
        assert_eq!(parse_text_scale_factor("NaN"), None);
        assert_eq!(parse_text_scale_factor("abc"), None);
    }
}
