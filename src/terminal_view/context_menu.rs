use gpui::Context;
#[cfg(not(target_os = "macos"))]
use gpui::IntoElement;
#[cfg(target_os = "macos")]
use gpui::{Pixels, Point, Window};

use crate::ai::sessions::supports_fork;
use crate::i18n::tr;
use crate::native_menu::MenuSpecItem;
#[cfg(target_os = "macos")]
use crate::native_menu::show_native_menu;
#[cfg(not(target_os = "macos"))]
use crate::native_menu::{FallbackMenuState, render_fallback_menu};

use super::links::TermLink;
use super::{TermTab, TermTabEvent};

impl TermTab {
    pub(super) fn build_context_menu_items(
        &self,
        link: Option<TermLink>,
        has_selection: bool,
    ) -> Vec<MenuSpecItem<Self>> {
        let has_last = self.last_output.is_some();
        let mut items: Vec<MenuSpecItem<Self>> = Vec::new();

        if let Some(link) = link {
            items.push(MenuSpecItem::action(
                tr("Open Link"),
                Some("arrow.up.right.square"),
                "",
                false,
                false,
                true,
                move |this: &mut Self, window, cx| {
                    this.open_link(&link, window, cx);
                },
            ));
            items.push(MenuSpecItem::Divider);
        }

        items.extend([
            MenuSpecItem::action(
                tr("New Tab"),
                Some("plus.square.on.square"),
                "t",
                true,
                false,
                true,
                |_, _, cx| {
                    cx.emit(TermTabEvent::NewTab);
                },
            ),
            MenuSpecItem::action(
                tr("New Window"),
                Some("macwindow.badge.plus"),
                "n",
                true,
                false,
                true,
                |_, _, cx| {
                    cx.emit(TermTabEvent::NewWindow);
                },
            ),
            MenuSpecItem::Divider,
            MenuSpecItem::action(
                tr("Copy"),
                Some("doc.on.doc"),
                "c",
                true,
                false,
                has_selection,
                |this: &mut Self, window, cx| {
                    this.copy_selection(cx);
                    this.focus_handle.focus(window, cx);
                },
            ),
            MenuSpecItem::action(
                tr("Copy Last Output"),
                Some("text.quote"),
                "",
                false,
                false,
                has_last,
                |this: &mut Self, window, cx| {
                    this.copy_last_output(cx);
                    this.focus_handle.focus(window, cx);
                },
            ),
            MenuSpecItem::action(
                tr("Paste"),
                Some("doc.on.clipboard"),
                "v",
                true,
                false,
                true,
                |this: &mut Self, window, cx| {
                    this.paste_clipboard(cx);
                    this.focus_handle.focus(window, cx);
                },
            ),
            MenuSpecItem::Divider,
            MenuSpecItem::action(
                tr("Select All"),
                Some("checkmark.square"),
                "a",
                true,
                false,
                true,
                |this: &mut Self, window, cx| {
                    this.select_all(cx);
                    this.focus_handle.focus(window, cx);
                },
            ),
            MenuSpecItem::action(
                tr("Find…"),
                Some("magnifyingglass"),
                "f",
                true,
                false,
                true,
                |this: &mut Self, window, cx| {
                    this.open_search(window, cx);
                },
            ),
        ]);

        if self.settings.ai_enabled
            && self.settings.ai_save_sessions
            && self.agent_profile.is_some_and(supports_fork)
        {
            items.push(MenuSpecItem::Divider);
            items.push(MenuSpecItem::action(
                tr("Fork AI Session"),
                Some("sparkles"),
                "",
                false,
                false,
                true,
                |_, _, cx| {
                    cx.emit(TermTabEvent::ForkSession);
                },
            ));
        }

        items
    }

    #[cfg(target_os = "macos")]
    pub(super) fn open_native_context_menu(
        &mut self,
        position: Point<Pixels>,
        link: Option<TermLink>,
        has_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = self.build_context_menu_items(link, has_selection);
        show_native_menu(position, false, items, window, cx);
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn render_fallback_context_menu(
        &self,
        menu: &FallbackMenuState<Self>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        render_fallback_menu(
            menu,
            |this| &mut this.fallback_context_menu,
            |this, window, cx| {
                this.focus_handle.focus(window, cx);
            },
            cx,
        )
    }
}
