use gpui::{Context, MouseButton, div, prelude::*, px, svg};

use crate::app_state::{
    AppState, notify_all_windows_settings, open_about_window, open_preferences_window,
    open_shortcuts_window, spawn_new_window,
};
use crate::config::ColorScheme;
use crate::i18n::tr;

use super::TermWindow;

impl TermWindow {
    pub(super) fn render_main_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let bg = self.scheme.titlebar.to_hsla();
        let fg = self.scheme.titlebar_text.to_hsla();
        let muted = fg.opacity(0.52);
        let track_bg = fg.opacity(0.07);
        let border = self.scheme.titlebar_text.to_rgba(0.15);
        let hover_bg = self.scheme.titlebar_text.to_rgba(0.10);
        let active_bg = self.scheme.remote.to_hsla();
        let is_mac = cfg!(target_os = "macos");

        let (scheme_mode, zoom) = {
            let s = &cx.global::<AppState>().settings;
            (s.color_scheme, s.zoom)
        };

        let menu_item = |id: &'static str, label: &'static str, shortcut: Option<&'static str>| {
            div()
                .id(id)
                .px_2p5()
                .py_1p5()
                .rounded_md()
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .hover(move |s| s.bg(hover_bg))
                .child(div().text_size(px(13.0)).text_color(fg).child(label))
                .when_some(shortcut, |d, sc| {
                    d.child(div().text_xs().text_color(muted).child(sc))
                })
        };

        div()
            .id("main-menu-popover")
            .absolute()
            .top(px(42.0))
            .right(px(10.0))
            .w(px(if is_mac { 236.0 } else { 258.0 }))
            .p_2()
            .rounded_xl()
            .bg(bg)
            .border_1()
            .border_color(border)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap_1p5()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .p_0p5()
                    .rounded_lg()
                    .bg(track_bg)
                    .flex()
                    .gap_0p5()
                    .children(
                        [
                            (ColorScheme::System, "icons/system-style.svg"),
                            (ColorScheme::Light, "icons/light-style.svg"),
                            (ColorScheme::Dark, "icons/dark-style.svg"),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(idx, (mode, icon))| {
                            let active = scheme_mode == mode;
                            let icon_col = if active {
                                self.scheme.remote_text.to_hsla()
                            } else {
                                fg.opacity(0.85)
                            };
                            div()
                                .id(("menu-scheme", idx))
                                .flex_1()
                                .py_1p5()
                                .rounded_md()
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(active, |d| d.bg(active_bg).shadow_sm())
                                .when(!active, |d| d.hover(|s| s.bg(hover_bg)))
                                .child(svg().path(icon).size(px(14.0)).text_color(icon_col))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.global_mut::<AppState>().settings.color_scheme = mode;
                                    notify_all_windows_settings(cx);
                                }))
                        }),
                    ),
            )
            .child(
                div()
                    .p_0p5()
                    .rounded_lg()
                    .bg(track_bg)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_0p5()
                    .child(
                        div()
                            .id("menu-zoom-out")
                            .w(px(36.0))
                            .py_1()
                            .rounded_md()
                            .hover(|s| s.bg(hover_bg))
                            .cursor_pointer()
                            .text_center()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(fg)
                            .child("−")
                            .on_click(cx.listener(|this, _, _, cx| this.zoom_step(-1, cx))),
                    )
                    .child(
                        div()
                            .id("menu-zoom-reset")
                            .flex_1()
                            .py_1()
                            .rounded_md()
                            .hover(|s| s.bg(hover_bg))
                            .cursor_pointer()
                            .text_center()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(fg)
                            .child(format!("{}%", (zoom * 100.0).round() as i32))
                            .on_click(cx.listener(|this, _, _, cx| this.zoom_step(0, cx))),
                    )
                    .child(
                        div()
                            .id("menu-zoom-in")
                            .w(px(36.0))
                            .py_1()
                            .rounded_md()
                            .hover(|s| s.bg(hover_bg))
                            .cursor_pointer()
                            .text_center()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(fg)
                            .child("+")
                            .on_click(cx.listener(|this, _, _, cx| this.zoom_step(1, cx))),
                    ),
            )
            .child(div().h(px(1.0)).mx_1().my_0p5().bg(border))
            .child(
                menu_item(
                    "menu-new-tab",
                    tr("New Tab"),
                    Some(if is_mac { "⌘T" } else { "Ctrl+Shift+T" }),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.menu_open = false;
                    this.new_tab(None, None, None, false, window, cx);
                })),
            )
            .child(
                menu_item(
                    "menu-new-win",
                    tr("New Window"),
                    Some(if is_mac { "⌘N" } else { "Ctrl+Shift+N" }),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.menu_open = false;
                    let cwd = this
                        .current_tab()
                        .map(|t| t.read(cx).current_directory().to_string_lossy().into_owned());
                    spawn_new_window(None, cwd, None, cx);
                    cx.notify();
                })),
            )
            .child(div().h(px(1.0)).mx_1().my_0p5().bg(border))
            .child(
                menu_item(
                    "menu-prefs",
                    tr("Preferences"),
                    Some(if is_mac { "⌘," } else { "Ctrl+," }),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.menu_open = false;
                    open_preferences_window(cx);
                    cx.notify();
                })),
            )
            .child(
                menu_item(
                    "menu-shortcuts",
                    tr("Keyboard Shortcuts"),
                    Some(if is_mac { "⌘/" } else { "Ctrl+Shift+?" }),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.menu_open = false;
                    open_shortcuts_window(cx);
                    cx.notify();
                })),
            )
            .child(menu_item("menu-about", tr("About"), None).on_click(cx.listener(
                |this, _, _, cx| {
                    this.menu_open = false;
                    open_about_window(cx);
                    cx.notify();
                },
            )))
    }
}
