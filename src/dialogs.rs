use gpui::{
    Context, FocusHandle, Focusable, Hsla, KeyDownEvent, Window, WindowAppearance, div,
    prelude::*, px, rgb, svg,
};

use crate::i18n::tr;

pub struct ShortcutsWindow {
    focus_handle: FocusHandle,
}

impl ShortcutsWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        Self { focus_handle }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, _cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            window.remove_window();
        }
    }
}

impl Focusable for ShortcutsWindow {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ShortcutsWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let bg = if is_dark { rgb(0x1e1e22) } else { rgb(0xf5f5f7) };
        let card = if is_dark { rgb(0x2a2a30) } else { rgb(0xffffff) };
        let fg: Hsla = if is_dark {
            rgb(0xf2f2f7).into()
        } else {
            rgb(0x1c1c1e).into()
        };
        let muted = fg.opacity(0.6);
        let border = fg.opacity(0.12);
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
                    (tr("Main Menu"), "F10"),
                    (tr("Full Screen"), if is_mac { "⌃⌘F / F11" } else { "F11" }),
                    (tr("Preferences"), if is_mac { "⌘," } else { "Ctrl+," }),
                    (
                        tr("Keyboard Shortcuts"),
                        if is_mac { "⌘/" } else { "Ctrl+Shift+?" },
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
                    (tr("Zoom In"), if is_mac { "⌘+" } else { "Ctrl++" }),
                    (tr("Zoom Out"), if is_mac { "⌘-" } else { "Ctrl+-" }),
                    (tr("Reset Zoom"), if is_mac { "⌘0" } else { "Ctrl+0" }),
                ],
            ),
            (
                tr("Tabs"),
                &[
                    (
                        tr("Previous Tab"),
                        if is_mac {
                            "⌘⇧[ / Ctrl+PageUp"
                        } else {
                            "Ctrl+PageUp"
                        },
                    ),
                    (
                        tr("Next Tab"),
                        if is_mac {
                            "⌘⇧] / Ctrl+PageDown"
                        } else {
                            "Ctrl+PageDown"
                        },
                    ),
                    (tr("Last Active Tab"), "Ctrl+End"),
                    (tr("Move Tab Left"), "Ctrl+Shift+PageUp"),
                    (tr("Move Tab Right"), "Ctrl+Shift+PageDown"),
                    (tr("Switch to Tab 1"), if is_mac { "⌘1 / ⌥1" } else { "Alt+1" }),
                    (tr("Switch to Tab 10"), "Alt+0"),
                ],
            ),
        ];

        div()
            .id("shortcuts-window")
            .size_full()
            .bg(bg)
            .text_color(fg)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_col()
            .child(
                div()
                    .px_5()
                    .py_3p5()
                    .border_b_1()
                    .border_color(border)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_base()
                    .child(tr("Keyboard Shortcuts")),
            )
            .child(
                div()
                    .id("shortcuts-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_5()
                    .children(sections.iter().map(|(section_title, items)| {
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(muted)
                                    .child(*section_title),
                            )
                            .child(
                                div()
                                    .rounded_lg()
                                    .bg(card)
                                    .border_1()
                                    .border_color(border)
                                    .overflow_hidden()
                                    .children(items.iter().enumerate().map(|(idx, (label, accel))| {
                                        div()
                                            .px_3p5()
                                            .py_2()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .when(idx > 0, |d| d.border_t_1().border_color(border))
                                            .child(div().text_sm().child(*label))
                                            .child(
                                                div()
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded_sm()
                                                    .bg(kbd_bg)
                                                    .text_xs()
                                                    .text_color(muted)
                                                    .child(*accel),
                                            )
                                    })),
                            )
                    })),
            )
    }
}

pub struct AboutWindow {
    focus_handle: FocusHandle,
}

impl AboutWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        Self { focus_handle }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, _cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            window.remove_window();
        }
    }
}

impl Focusable for AboutWindow {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for AboutWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_dark = matches!(
            window.appearance(),
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let bg = if is_dark { rgb(0x1e1e22) } else { rgb(0xf5f5f7) };
        let fg: Hsla = if is_dark {
            rgb(0xf2f2f7).into()
        } else {
            rgb(0x1c1c1e).into()
        };
        let muted = fg.opacity(0.65);
        let accent: Hsla = rgb(0x3584e4).into();

        div()
            .id("about-window")
            .size_full()
            .bg(bg)
            .text_color(fg)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .p_6()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                svg()
                    .path("icons/velocitty.svg")
                    .size(px(64.0)),
            )
            .child(
                div()
                    .text_xl()
                    .font_weight(gpui::FontWeight::BOLD)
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
                    .child("Cross-platform terminal emulator inspired by Linux Mint's Velocitty.\nIntuitive, fast, and built to organize your important tabs."),
            )
            .child(
                div()
                    .id("about-repo")
                    .mt_1()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .bg(fg.opacity(0.08))
                    .hover(|s| s.bg(fg.opacity(0.14)))
                    .cursor_pointer()
                    .text_xs()
                    .text_color(accent)
                    .child("github.com/carlosxfelipe/velocitty")
                    .on_click(|_, _, _| {
                        let _ = open::that_detached("https://github.com/carlosxfelipe/velocitty");
                    }),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("License: GPL-3.0-or-later"),
            )
    }
}
