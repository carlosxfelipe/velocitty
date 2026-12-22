use gpui::{Context, Window, div, prelude::*, svg};

use crate::app_state::sp;

use super::TermTab;

impl TermTab {
    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sel) = self.backend.selection_text() {
            let trimmed = sel.trim();
            if !trimmed.is_empty() && !trimmed.contains('\n') {
                let text = trimmed.to_string();
                self.search_input.update(cx, |input, cx| {
                    input.set_text(text, cx);
                });
            }
        }
        self.search_open = true;
        self.search_error = false;
        self.last_searched.clear();
        let focus = self.search_input.read(cx).focus_handle.clone();
        focus.focus(window, cx);
        self.search_input.update(cx, |input, cx| {
            input.error = false;
            input.select_all(cx);
        });
        cx.notify();
    }

    pub fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = false;
        self.search_error = false;
        self.last_searched.clear();
        self.backend.clear_selection();
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(super) fn sync_search_input_error(&self, cx: &mut Context<Self>) {
        let search_input = self.search_input.clone();
        let error = self.search_error;
        // Defer so on_change/on_submit callbacks from TextInput don't re-entrantly borrow search_input.
        cx.defer(move |cx| {
            let _ = search_input.update(cx, |input, cx| {
                if input.error != error {
                    input.error = error;
                    cx.notify();
                }
            });
        });
    }

    pub fn perform_search(&mut self, query: &str, backwards: bool, cx: &mut Context<Self>) {
        if query.is_empty() {
            return;
        }
        let mut pattern = if self.settings.search_regex {
            query.to_string()
        } else {
            regex::escape(query)
        };
        if self.settings.search_whole_words {
            pattern = format!(r"\b(?:{pattern})\b");
        }
        if !self.settings.search_match_case {
            pattern = format!("(?i){pattern}");
        }

        let step_from_selection = self.last_searched == query;
        self.last_searched = query.to_string();

        let found = self.backend.search(
            &pattern,
            backwards,
            self.settings.search_wrap,
            step_from_selection,
        );
        if found.is_none() && !step_from_selection {
            self.backend.clear_selection();
        }
        self.search_error = found.is_none();
        self.sync_search_input_error(cx);
        cx.notify();
    }

    pub(super) fn render_search_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tb = self
            .scheme
            .titlebar
            .to_rgba(self.settings.effective_window_opacity());
        let tf = self.scheme.titlebar_text.to_hsla();
        let border = self.scheme.titlebar_text.to_rgba(0.14);
        let active_bg = self.scheme.remote.to_rgba(0.28);
        let idle_bg = self.scheme.titlebar_text.to_rgba(0.08);

        let toggle_chip = |id: &'static str, label: &'static str, active: bool| {
            div()
                .id(id)
                .px_2()
                .py_1()
                .rounded_sm()
                .text_xs()
                .cursor_pointer()
                .bg(if active { active_bg } else { idle_bg })
                .text_color(if active { tf } else { tf.opacity(0.7) })
                .child(label)
        };

        div()
            .w_full()
            .px_2p5()
            .py_1p5()
            .bg(tb)
            .border_t_1()
            .border_color(border)
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().child(self.search_input.clone()))
            .child(
                div()
                    .id("search-prev")
                    .w(sp(26.0))
                    .h(sp(26.0))
                    .rounded_sm()
                    .bg(idle_bg)
                    .hover(|s| s.bg(active_bg))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg().path("icons/up.svg").size(sp(13.0)).text_color(tf))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let q = this.search_input.read(cx).text.clone();
                        this.perform_search(&q, true, cx);
                    })),
            )
            .child(
                div()
                    .id("search-next")
                    .w(sp(26.0))
                    .h(sp(26.0))
                    .rounded_sm()
                    .bg(idle_bg)
                    .hover(|s| s.bg(active_bg))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg().path("icons/down.svg").size(sp(13.0)).text_color(tf))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let q = this.search_input.read(cx).text.clone();
                        this.perform_search(&q, false, cx);
                    })),
            )
            .child(
                toggle_chip("search-case", "Aa", self.settings.search_match_case).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.settings.search_match_case = !this.settings.search_match_case;
                        this.settings.save();
                        this.last_searched.clear();
                        let q = this.search_input.read(cx).text.clone();
                        if !q.is_empty() {
                            this.perform_search(&q, true, cx);
                        } else {
                            cx.notify();
                        }
                    }),
                ),
            )
            .child(
                toggle_chip("search-word", "\\b", self.settings.search_whole_words).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.settings.search_whole_words = !this.settings.search_whole_words;
                        this.settings.save();
                        this.last_searched.clear();
                        let q = this.search_input.read(cx).text.clone();
                        if !q.is_empty() {
                            this.perform_search(&q, true, cx);
                        } else {
                            cx.notify();
                        }
                    }),
                ),
            )
            .child(
                toggle_chip("search-regex", ".*", self.settings.search_regex).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.settings.search_regex = !this.settings.search_regex;
                        this.settings.save();
                        this.last_searched.clear();
                        let q = this.search_input.read(cx).text.clone();
                        if !q.is_empty() {
                            this.perform_search(&q, true, cx);
                        } else {
                            cx.notify();
                        }
                    }),
                ),
            )
            .child(
                toggle_chip("search-wrap", "↻", self.settings.search_wrap).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.settings.search_wrap = !this.settings.search_wrap;
                        this.settings.save();
                        cx.notify();
                    },
                )),
            )
            .child(
                div()
                    .id("search-close")
                    .w(sp(24.0))
                    .h(sp(24.0))
                    .rounded_full()
                    .hover(|s| s.bg(idle_bg))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg().path("icons/close.svg").size(sp(12.0)).text_color(tf))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_search(window, cx);
                    })),
            )
    }
}
