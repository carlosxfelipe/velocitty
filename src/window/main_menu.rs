#[cfg(not(target_os = "macos"))]
use gpui::AnyElement;
use gpui::{Context, Pixels, Point, Window};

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
use crate::palette::Palette;

use super::TermWindow;

/// Returns `(label_key, sf_symbol, target_scheme)` for the quick style toggle when
/// the active palette provides distinct light and dark variants.
fn style_toggle_option(
    palette: &Palette,
    is_dark: bool,
) -> Option<(&'static str, &'static str, ColorScheme)> {
    if !palette.has_variants() {
        return None;
    }
    if is_dark {
        Some(("Light Style", "sun.max", ColorScheme::Light))
    } else {
        Some(("Dark Style", "moon", ColorScheme::Dark))
    }
}

impl TermWindow {
    fn build_main_menu_items(&self, cx: &Context<Self>) -> Vec<MenuSpecItem<Self>> {
        let state = cx.global::<AppState>();
        let style_toggle = style_toggle_option(state.active_palette(), self.scheme.is_dark);
        let zoom = state.settings.zoom;
        let ai_enabled = state.settings.ai_enabled;
        let min_zoom = ZOOM_LEVELS[0];
        let max_zoom = ZOOM_LEVELS[ZOOM_LEVELS.len() - 1];
        let can_zoom_out = zoom > min_zoom + 0.001;
        let can_zoom_in = zoom < max_zoom - 0.001;
        let can_reset_zoom = (zoom - 1.0).abs() > 0.001;
        let reset_label = format!("{} ({}%)", tr("Reset Zoom"), (zoom * 100.0).round() as i32);

        let mut items = Vec::new();
        if let Some((label_key, sf_symbol, target_scheme)) = style_toggle {
            items.push(MenuSpecItem::action(
                tr(label_key),
                Some(sf_symbol),
                "",
                false,
                false,
                true,
                move |this: &mut Self, window, cx| {
                    cx.global_mut::<AppState>().settings.color_scheme = target_scheme;
                    notify_all_windows_settings(cx);
                    this.focus_active_terminal(window, cx);
                },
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
                    let cwd = this.current_tab().map(|t| {
                        t.read(cx)
                            .current_directory()
                            .to_string_lossy()
                            .into_owned()
                    });
                    spawn_new_window(None, cwd, None, cx);
                },
            ),
        ]);

        if ai_enabled {
            items.push(MenuSpecItem::action(
                tr("Skill Launcher"),
                Some("sparkles"),
                "s",
                true,
                true,
                true,
                |this: &mut Self, window, cx| {
                    this.open_skill_launcher(window, cx);
                },
            ));
        }

        items.extend([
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
        render_fallback_menu(state, |this| &mut this.fallback_menu, |_, _, _| {}, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::{load_all_palettes, resolve_palette};

    #[test]
    fn style_toggle_appears_only_for_dual_variant_palettes() {
        let palettes = load_all_palettes();

        let dual = resolve_palette(&palettes, "Mint");
        assert!(dual.has_variants());
        assert_eq!(
            style_toggle_option(dual, false),
            Some(("Dark Style", "moon", ColorScheme::Dark))
        );
        assert_eq!(
            style_toggle_option(dual, true),
            Some(("Light Style", "sun.max", ColorScheme::Light))
        );

        let single = resolve_palette(&palettes, "Espresso");
        assert!(!single.has_variants());
        assert_eq!(style_toggle_option(single, true), None);
        assert_eq!(style_toggle_option(single, false), None);
    }
}
