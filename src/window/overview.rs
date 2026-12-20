use gpui::{Context, MouseButton, Window, div, font, prelude::*, rems, svg};

use crate::app_state::sp;

use super::{TermWindow, ViewMode};

impl TermWindow {
    pub(super) fn toggle_overview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view_mode == ViewMode::Overview {
            self.view_mode = ViewMode::Terminal;
            self.focus_active_terminal(window, cx);
        } else {
            self.view_mode = ViewMode::Overview;
            self.dismiss_main_menu(cx);
            self.customize = None;
        }
        cx.notify();
    }

    pub(super) fn render_overview(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ov_bg = self.scheme.overview_bg.to_hsla();
        let fg = self.scheme.foreground.to_hsla();
        let wash = self.scheme.active_wash();
        let mono = font(crate::config::default_monospace_family());

        div()
            .id("tab-overview")
            .flex_1()
            .size_full()
            .bg(ov_bg)
            .overflow_y_scroll()
            .p_6()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_5()
                    .children(self.tabs.iter().enumerate().map(|(idx, entity)| {
                        let tab = entity.read(cx);
                        let tab_id = tab.id;
                        let active = idx == self.active_index;
                        let (card_bg, card_fg) = tab
                            .accent_color()
                            .map(|(b, f)| (b.to_hsla(), f.to_hsla()))
                            .unwrap_or((self.scheme.background.to_hsla(), fg));
                        let running = tab.is_running_highlighted();
                        let preview = tab.preview_lines(8).join("\n");

                        div()
                            .id(("overview-card", tab_id))
                            .w(sp(270.0))
                            .h(sp(185.0))
                            .rounded_lg()
                            .overflow_hidden()
                            .relative()
                            .cursor_pointer()
                            .bg(card_bg)
                            .border_2()
                            .border_color(if active {
                                self.scheme.remote.to_hsla()
                            } else {
                                fg.opacity(0.18)
                            })
                            .hover(|s| s.border_color(fg.opacity(0.55)))
                            .shadow_md()
                            .flex()
                            .flex_col()
                            .when(running, |d| d.child(div().absolute().inset_0().bg(wash)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.view_mode = ViewMode::Terminal;
                                this.select_tab(idx, window, cx);
                            }))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, _, window, cx| {
                                    this.open_customize_for_tab(tab_id, window, cx);
                                }),
                            )
                            .child(
                                div()
                                    .relative()
                                    .px_3()
                                    .py_2()
                                    .border_b_1()
                                    .border_color(card_fg.opacity(0.14))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(if tab.startup {
                                                gpui::FontWeight::BOLD
                                            } else {
                                                gpui::FontWeight::SEMIBOLD
                                            })
                                            .text_color(card_fg)
                                            .truncate()
                                            .child(tab.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .id(("ov-close", tab_id))
                                            .w(sp(20.0))
                                            .h(sp(20.0))
                                            .rounded_full()
                                            .bg(card_fg.opacity(0.15))
                                            .hover(|s| s.bg(card_fg.opacity(0.30)))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                svg()
                                                    .path("icons/close.svg")
                                                    .size(sp(10.0))
                                                    .text_color(card_fg),
                                            )
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.request_close_tab(idx, window, cx);
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .p_2p5()
                                    .overflow_hidden()
                                    .font(mono.clone())
                                    .text_size(rems(10.0 / 16.0))
                                    .text_color(card_fg.opacity(0.85))
                                    .child(preview),
                            )
                    })),
            )
    }
}
