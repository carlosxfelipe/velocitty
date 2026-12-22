use gpui::{Context, FontWeight, div, img, prelude::*, px, svg};

use crate::app_state::{AppState, notify_all_windows_settings, sp};
use crate::config::{CursorBlink, CursorShape, LaunchAction, ScrollbarVisibility};
use crate::i18n::tr;
use crate::shell::installed_shells;

use super::PreferencesWindow;
use super::system_theme::ui_theme;
use super::widgets::{choice_row, section_header, stepper_row, switch_row};

impl PreferencesWindow {
    pub(super) fn render_windows(&self, is_dark: bool, cx: &mut Context<Self>) -> impl IntoElement {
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

    pub(super) fn render_scrolling(
        &self,
        is_dark: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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

    pub(super) fn render_shell(&self, is_dark: bool, cx: &mut Context<Self>) -> impl IntoElement {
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
                                    .flex_1()
                                    .min_w_0()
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
                            .child(
                                div()
                                    .w(sp(240.0))
                                    .flex_shrink_0()
                                    .child(self.startup_cmd_input.clone()),
                            ),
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

    pub(super) fn render_shortcuts(&self, is_dark: bool) -> impl IntoElement {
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
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_sm()
                                                .text_color(fg)
                                                .child(*label),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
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

    pub(super) fn render_about(&self, is_dark: bool) -> impl IntoElement {
        let theme = ui_theme(is_dark);
        let (card_bg, fg, muted, border, accent) = (
            theme.card_bg,
            theme.fg,
            theme.muted,
            theme.border,
            theme.accent,
        );
        let hover_bg = fg.opacity(0.055);

        let tech_row =
            |id: &'static str, title: &'static str, desc: &'static str, url: &'static str| {
                div()
                    .id(id)
                    .w_full()
                    .px_4()
                    .py_3()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(move |_, _, _| {
                        let _ = open::that_detached(url);
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(fg)
                                    .child(title),
                            )
                            .child(div().text_xs().text_color(muted).child(desc))
                            .child(div().text_xs().text_color(accent).child(url)),
                    )
                    .child(
                        svg()
                            .path("icons/open-link.svg")
                            .size(sp(15.0))
                            .flex_shrink_0()
                            .text_color(muted),
                    )
                    .into_any_element()
            };

        let repo_pill = |id: &'static str, label: &'static str, url: &'static str| {
            div()
                .id(id)
                .px_3()
                .py_1()
                .rounded_md()
                .bg(fg.opacity(0.08))
                .hover(|s| s.bg(fg.opacity(0.14)))
                .cursor_pointer()
                .text_xs()
                .text_color(accent)
                .flex()
                .items_center()
                .gap_1p5()
                .child(label)
                .child(
                    svg()
                        .path("icons/open-link.svg")
                        .size(sp(12.0))
                        .text_color(accent),
                )
                .on_click(move |_, _, _| {
                    let _ = open::that_detached(url);
                })
        };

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
                    .p_6()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2p5()
                    .child(img("icons/velocitty.svg").size(sp(64.0)))
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(fg)
                            .child("Velocitty"),
                    )
                    .child(
                        div()
                            .px_2p5()
                            .py_0p5()
                            .rounded_full()
                            .bg(accent.opacity(0.18))
                            .text_xs()
                            .text_color(accent)
                            .child(format!("v{} · Rust + GPUI", env!("CARGO_PKG_VERSION"))),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .text_center()
                            .child("Rust fork of Linux Mint's Velocitty (xapp-project/velocitty).\nFast, intuitive, and built to organize your tabs."),
                    )
                    .child(
                        div()
                            .mt_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_wrap()
                            .gap_2()
                            .child(repo_pill(
                                "prefs-about-repo",
                                "github.com/carlosxfelipe/velocitty",
                                "https://github.com/carlosxfelipe/velocitty",
                            ))
                            .child(repo_pill(
                                "prefs-about-upstream",
                                "github.com/xapp-project/velocitty",
                                "https://github.com/xapp-project/velocitty",
                            )),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child("License: GPL-3.0-or-later"),
                    ),
            )
            .child(section_header(tr("Technologies"), muted))
            .child(
                div()
                    .rounded_lg()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(tech_row(
                        "about-tech-rust",
                        "Rust",
                        tr("Memory-safe systems programming language powering the terminal core and native platform bindings."),
                        "https://www.rust-lang.org/",
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(tech_row(
                        "about-tech-gpui",
                        "GPUI",
                        tr("Hardware-accelerated GPU UI framework used to render the terminal and interface."),
                        "https://www.gpui.rs/",
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(tech_row(
                        "about-tech-alacritty",
                        "alacritty_terminal",
                        tr("VT/ANSI terminal emulation state machine, grid, and scrollback engine."),
                        "https://github.com/alacritty/alacritty",
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(tech_row(
                        "about-tech-pty",
                        "portable-pty",
                        tr("Cross-platform pseudo-terminal (PTY) spawning and resizing library."),
                        "https://github.com/wezterm/wezterm",
                    )),
            )
    }
}
