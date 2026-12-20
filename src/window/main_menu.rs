use gpui::{Context, Pixels, Point, Window};
#[cfg(not(target_os = "macos"))]
use gpui::AnyElement;

use crate::app_state::{
    AppState, notify_all_windows_settings, open_about_window, open_preferences_window,
    open_shortcuts_window, spawn_new_window,
};
use crate::config::{ColorScheme, ZOOM_LEVELS};
use crate::i18n::tr;
use crate::native_menu::MenuSpecItem;
#[cfg(target_os = "macos")]
use crate::native_menu::show_native_menu;
#[cfg(not(target_os = "macos"))]
use crate::native_menu::{FallbackMenuState, MenuTheme, render_fallback_menu, show_popup_menu};

use super::TermWindow;

impl TermWindow {
    fn build_main_menu_items(&self, cx: &Context<Self>) -> Vec<MenuSpecItem<Self>> {
        let (scheme_mode, zoom, has_appearance_variants) = {
            let state = cx.global::<AppState>();
            (
                state.settings.color_scheme,
                state.settings.zoom,
                state.active_palette().has_variants(),
            )
        };
        let min_zoom = ZOOM_LEVELS[0];
        let max_zoom = ZOOM_LEVELS[ZOOM_LEVELS.len() - 1];
        let can_zoom_out = zoom > min_zoom + 0.001;
        let can_zoom_in = zoom < max_zoom - 0.001;
        let can_reset_zoom = (zoom - 1.0).abs() > 0.001;
        let reset_label = format!("{} ({}%)", tr("Reset Zoom"), (zoom * 100.0).round() as i32);

        let mut items = Vec::new();
        if has_appearance_variants {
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
            items.push(MenuSpecItem::submenu(
                tr("Appearance"),
                Some("circle.lefthalf.filled"),
                appearance_items,
            ));
            items.push(MenuSpecItem::Divider);
        }

        items.extend([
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
        ]);
        items
    }

    #[cfg(target_os = "macos")]
    pub(super) fn open_native_main_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = self.build_main_menu_items(cx);
        show_native_menu(position, true, items, window, cx);
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn toggle_desktop_main_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.fallback_menu.take().is_some() {
            cx.notify();
            return;
        }
        let theme = MenuTheme::from_scheme(&self.scheme);
        let items = self.build_main_menu_items(cx);
        show_popup_menu(
            "main-menu",
            position,
            true,
            theme,
            items,
            |this, state, cx| {
                this.fallback_menu = Some(state);
                cx.notify();
            },
            window,
            cx,
        );
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn render_fallback_main_menu(
        &self,
        state: &FallbackMenuState<Self>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        render_fallback_menu(
            state,
            |this| &mut this.fallback_menu,
            |_, _, _| {},
            cx,
        )
    }
}
