#[cfg(not(target_os = "macos"))]
use gpui::{Context, MouseButton, div, prelude::*, px, rems, svg};
#[cfg(target_os = "macos")]
use gpui::{Context, Pixels, Point, Window};

#[cfg(not(target_os = "macos"))]
use crate::app_state::sp;
use crate::app_state::{
    AppState, notify_all_windows_settings, open_about_window, open_preferences_window,
    open_shortcuts_window, spawn_new_window,
};
use crate::config::ColorScheme;
#[cfg(target_os = "macos")]
use crate::config::ZOOM_LEVELS;
use crate::i18n::tr;
#[cfg(target_os = "macos")]
use crate::native_menu::{MenuSpecItem, show_native_menu};

use super::TermWindow;

impl TermWindow {
    #[cfg(target_os = "macos")]
    pub(super) fn open_native_main_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (scheme_mode, zoom) = {
            let s = &cx.global::<AppState>().settings;
            (s.color_scheme, s.zoom)
        };
        let min_zoom = ZOOM_LEVELS[0];
        let max_zoom = ZOOM_LEVELS[ZOOM_LEVELS.len() - 1];
        let can_zoom_out = zoom > min_zoom + 0.001;
        let can_zoom_in = zoom < max_zoom - 0.001;
        let can_reset_zoom = (zoom - 1.0).abs() > 0.001;
        let reset_label = format!("{} ({}%)", tr("Reset Zoom"), (zoom * 100.0).round() as i32);

        let appearance_items: Vec<MenuSpecItem<Self>> = vec![
            MenuSpecItem::radio(
                tr("Follow System Style"),
                scheme_mode == ColorScheme::System,
                |this: &mut Self, window, cx| {
                    cx.global_mut::<AppState>().settings.color_scheme = ColorScheme::System;
                    notify_all_windows_settings(cx);
                    this.focus_active_terminal(window, cx);
                },
            ),
            MenuSpecItem::radio(
                tr("Light Style"),
                scheme_mode == ColorScheme::Light,
                |this: &mut Self, window, cx| {
                    cx.global_mut::<AppState>().settings.color_scheme = ColorScheme::Light;
                    notify_all_windows_settings(cx);
                    this.focus_active_terminal(window, cx);
                },
            ),
            MenuSpecItem::radio(
                tr("Dark Style"),
                scheme_mode == ColorScheme::Dark,
                |this: &mut Self, window, cx| {
                    cx.global_mut::<AppState>().settings.color_scheme = ColorScheme::Dark;
                    notify_all_windows_settings(cx);
                    this.focus_active_terminal(window, cx);
                },
            ),
        ];

        let items: Vec<MenuSpecItem<Self>> = vec![
            MenuSpecItem::submenu(
                tr("Appearance"),
                Some("circle.lefthalf.filled"),
                appearance_items,
            ),
            MenuSpecItem::Divider,
            MenuSpecItem::action(
                tr("Zoom In"),
                Some("plus.magnifyingglass"),
                "+",
                true,
                false,
                can_zoom_in,
                |this: &mut Self, window, cx| {
                    this.zoom_step(1, cx);
                    this.focus_active_terminal(window, cx);
                },
            ),
            MenuSpecItem::action(
                tr("Zoom Out"),
                Some("minus.magnifyingglass"),
                "-",
                true,
                false,
                can_zoom_out,
                |this: &mut Self, window, cx| {
                    this.zoom_step(-1, cx);
                    this.focus_active_terminal(window, cx);
                },
            ),
            MenuSpecItem::action(
                reset_label,
                Some("1.magnifyingglass"),
                "0",
                true,
                false,
                can_reset_zoom,
                |this: &mut Self, window, cx| {
                    this.zoom_step(0, cx);
                    this.focus_active_terminal(window, cx);
                },
            ),
            MenuSpecItem::Divider,
            MenuSpecItem::action(
                tr("New Tab"),
                Some("plus.square.on.square"),
                "t",
                true,
                false,
                true,
                |this: &mut Self, window, cx| {
                    this.new_tab(None, None, None, false, window, cx);
                },
            ),
            MenuSpecItem::action(
                tr("New Window"),
                Some("macwindow.badge.plus"),
                "n",
                true,
                false,
                true,
                |this: &mut Self, _, cx| {
                    let cwd = this
                        .current_tab()
                        .map(|t| t.read(cx).current_directory().to_string_lossy().into_owned());
                    spawn_new_window(None, cwd, None, cx);
                },
            ),
            MenuSpecItem::Divider,
            MenuSpecItem::action(
                tr("Preferences"),
                Some("gearshape"),
                ",",
                true,
                false,
                true,
                |_, _, cx| open_preferences_window(cx),
            ),
            MenuSpecItem::action(
                tr("Keyboard Shortcuts"),
                Some("keyboard"),
                "/",
                true,
                false,
                true,
                |_, _, cx| open_shortcuts_window(cx),
            ),
            MenuSpecItem::action(
                tr("About"),
                Some("info.circle"),
                "",
                false,
                false,
                true,
                |_, _, cx| open_about_window(cx),
            ),
        ];

        show_native_menu(position, true, items, window, cx);
    }

    #[cfg(not(target_os = "macos"))]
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
                .child(div().text_size(rems(13.0 / 16.0)).text_color(fg).child(label))
                .when_some(shortcut, |d, sc| {
                    d.child(div().text_xs().text_color(muted).child(sc))
                })
        };

        div()
            .id("main-menu-popover")
            .absolute()
            .top(sp(42.0))
            .right(sp(10.0))
            .w(sp(if is_mac { 236.0 } else { 258.0 }))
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
                                .child(svg().path(icon).size(sp(14.0)).text_color(icon_col))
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
                            .w(sp(36.0))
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
                            .w(sp(36.0))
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
