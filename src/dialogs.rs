use gpui::{
    Context, FocusHandle, Focusable, KeyDownEvent, Window, WindowAppearance, div, img, prelude::*,
};

use crate::app_state::sp;
use crate::preferences::ui_theme;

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
        let theme = ui_theme(is_dark);
        let bg = theme.content_bg;
        let fg = theme.fg;
        let muted = theme.muted;
        let accent = theme.accent;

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
                img("icons/velocitty.svg")
                    .size(sp(72.0)),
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
                    .child("Rust fork of Linux Mint's Velocitty.\nFast, intuitive, and built to organize your tabs."),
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
