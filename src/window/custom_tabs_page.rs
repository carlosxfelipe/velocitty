use std::collections::HashSet;

use gpui::{Context, Window, div, prelude::*, px, svg};

use crate::app_state::{AppState, notify_all_windows_custom_tabs, sp};
use crate::custom_tabs::CustomTabEntry;
use crate::i18n::tr;
use crate::shell::{existing_directory, format_with_tilde};

use super::{TermWindow, ViewMode};

#[derive(Clone)]
struct DraggedCustomEntry {
    id: u64,
}

struct DragCustomPreview {
    pos: gpui::Point<gpui::Pixels>,
}

impl Render for DragCustomPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .pl(self.pos.x - px(40.0))
            .pt(self.pos.y - px(12.0))
            .child(
                div()
                    .w(sp(90.0))
                    .h(sp(24.0))
                    .rounded_md()
                    .bg(gpui::black().opacity(0.65))
                    .text_color(gpui::white())
                    .text_xs()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child("Move Tab"),
            )
    }
}

impl TermWindow {
    pub(super) fn toggle_custom_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view_mode == ViewMode::CustomTabs {
            self.view_mode = ViewMode::Terminal;
            self.focus_active_terminal(window, cx);
        } else if !cx.global::<AppState>().custom_tabs.entries.is_empty() {
            self.view_mode = ViewMode::CustomTabs;
            self.dismiss_main_menu(cx);
            self.customize = None;
            self.selected_custom_ids.clear();
        }
        cx.notify();
    }

    fn open_selected_custom_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries: Vec<CustomTabEntry> = cx
            .global::<AppState>()
            .custom_tabs
            .entries
            .clone()
            .into_iter()
            .filter(|e| {
                self.selected_custom_ids.contains(&e.id) && !self.is_custom_entry_open(e.id, cx)
            })
            .collect();
        self.selected_custom_ids.clear();
        self.view_mode = ViewMode::Terminal;
        let first_idx = self.tabs.len();
        for entry in &entries {
            let cwd = existing_directory(Some(&entry.cwd))
                .to_string_lossy()
                .into_owned();
            self.new_tab(None, Some(&cwd), Some(entry), true, window, cx);
        }
        if !entries.is_empty() && first_idx < self.tabs.len() {
            self.select_tab(first_idx, window, cx);
        } else {
            self.focus_active_terminal(window, cx);
        }
        cx.notify();
    }

    fn remove_custom_entry(&mut self, entry_id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let open_idx = self
            .tabs
            .iter()
            .position(|t| t.read(cx).custom_entry_id == Some(entry_id));
        if let Some(idx) = open_idx {
            self.tabs[idx].update(cx, |t, _| t.custom_entry_id = None);
        }
        cx.global_mut::<AppState>().custom_tabs.remove(entry_id);
        self.selected_custom_ids.remove(&entry_id);
        notify_all_windows_custom_tabs(cx);
        if let Some(idx) = open_idx {
            self.request_close_tab(idx, window, cx);
        }
        cx.notify();
    }

    pub(super) fn render_custom_tabs_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let window_opacity = cx.global::<AppState>().settings.effective_window_opacity();
        let ov_bg = self.scheme.overview_bg.to_rgba(window_opacity);
        let card_bg = self.scheme.background.to_hsla();
        let fg = self.scheme.foreground.to_hsla();
        let muted = fg.opacity(0.6);
        let border = fg.opacity(0.14);
        let accent = self.scheme.remote.to_hsla();

        let entries = cx.global::<AppState>().custom_tabs.entries.clone();
        let open_ids: HashSet<u64> = entries
            .iter()
            .filter(|e| self.is_custom_entry_open(e.id, cx))
            .map(|e| e.id)
            .collect();

        let closed_ids: Vec<u64> = entries
            .iter()
            .filter(|e| !open_ids.contains(&e.id))
            .map(|e| e.id)
            .collect();
        let chosen_count = closed_ids
            .iter()
            .filter(|id| self.selected_custom_ids.contains(id))
            .count();
        let all_selected = !closed_ids.is_empty() && chosen_count == closed_ids.len();

        div()
            .id("custom-tabs-page")
            .flex_1()
            .size_full()
            .relative()
            .bg(ov_bg)
            .flex()
            .flex_col()
            .child(
                div()
                    .id("custom-tabs-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .p_6()
                    .pb(sp(84.0))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(sp(660.0))
                            .rounded_lg()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .overflow_hidden()
                            .children(entries.iter().enumerate().map(|(idx, entry)| {
                                let eid = entry.id;
                                let is_open = open_ids.contains(&eid);
                                let checked = is_open || self.selected_custom_ids.contains(&eid);
                                let color_bar = entry
                                    .custom_color()
                                    .map(|c| self.scheme.custom_color(c).0.to_hsla());
                                let folder = format_with_tilde(std::path::Path::new(&entry.cwd));
                                let subtitle = match &entry.run {
                                    Some(r) => format!("{folder}\n{r}"),
                                    None => folder,
                                };
                                let drag_info = DraggedCustomEntry { id: eid };
                                let startup = entry.startup;

                                div()
                                    .id(("custom-row", eid))
                                    .px_3()
                                    .py_2p5()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .when(idx > 0, |d| d.border_t_1().border_color(border))
                                    .on_drag(drag_info, move |_, pos, _, cx| {
                                        cx.new(|_| DragCustomPreview { pos })
                                    })
                                    .on_drop(cx.listener(
                                        move |this, dragged: &DraggedCustomEntry, _, cx| {
                                            cx.global_mut::<AppState>()
                                                .custom_tabs
                                                .move_entry(dragged.id, idx);
                                            notify_all_windows_custom_tabs(cx);
                                            let _ = this;
                                        },
                                    ))
                                    .child(
                                        div().text_xs().text_color(muted).cursor_move().child("⋮⋮"),
                                    )
                                    .child(
                                        div()
                                            .w(sp(4.0))
                                            .h(sp(30.0))
                                            .rounded_sm()
                                            .bg(color_bar.unwrap_or(gpui::transparent_black())),
                                    )
                                    .child(
                                        div()
                                            .id(("custom-check", eid))
                                            .w(sp(18.0))
                                            .h(sp(18.0))
                                            .rounded_sm()
                                            .border_1()
                                            .border_color(if checked { accent } else { border })
                                            .bg(if checked {
                                                accent.opacity(if is_open { 0.45 } else { 1.0 })
                                            } else {
                                                gpui::transparent_black()
                                            })
                                            .when(!is_open, |d| d.cursor_pointer())
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_xs()
                                            .text_color(self.scheme.remote_text.to_hsla())
                                            .when(checked, |d| d.child("✓"))
                                            .when(!is_open, |d| {
                                                d.on_click(cx.listener(move |this, _, _, cx| {
                                                    if !this.selected_custom_ids.remove(&eid) {
                                                        this.selected_custom_ids.insert(eid);
                                                    }
                                                    cx.notify();
                                                }))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(gpui::FontWeight::MEDIUM)
                                                    .text_color(fg)
                                                    .truncate()
                                                    .child(entry.display_title()),
                                            )
                                            .child(
                                                div().text_xs().text_color(muted).child(subtitle),
                                            ),
                                    )
                                    .child(
                                        div().text_xs().text_color(muted).child(tr("Startup Tab")),
                                    )
                                    .child(
                                        div()
                                            .id(("custom-startup", eid))
                                            .w(sp(36.0))
                                            .h(sp(20.0))
                                            .p(sp(2.0))
                                            .rounded_full()
                                            .cursor_pointer()
                                            .bg(if startup { accent } else { fg.opacity(0.20) })
                                            .flex()
                                            .items_center()
                                            .when(startup, |d| d.justify_end())
                                            .child(
                                                div()
                                                    .w(sp(16.0))
                                                    .h(sp(16.0))
                                                    .rounded_full()
                                                    .bg(gpui::white()),
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(tab) = this
                                                    .tabs
                                                    .iter()
                                                    .find(|t| {
                                                        t.read(cx).custom_entry_id == Some(eid)
                                                    })
                                                    .cloned()
                                                {
                                                    tab.update(cx, |t, _| t.startup = !startup);
                                                    let id = tab.read(cx).id;
                                                    this.save_tab_customization(id, cx);
                                                } else {
                                                    cx.global_mut::<AppState>()
                                                        .custom_tabs
                                                        .set_startup(eid, !startup);
                                                    notify_all_windows_custom_tabs(cx);
                                                }
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        div()
                                            .id(("custom-remove", eid))
                                            .w(sp(24.0))
                                            .h(sp(24.0))
                                            .rounded_full()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(fg.opacity(0.12)))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                svg()
                                                    .path("icons/close.svg")
                                                    .size(sp(11.0))
                                                    .text_color(muted),
                                            )
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.remove_custom_entry(eid, window, cx);
                                            })),
                                    )
                            })),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .bottom(sp(20.0))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .gap_3()
                    .child(
                        div()
                            .id("custom-select-all")
                            .px_4()
                            .py_2()
                            .rounded_full()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .when(!closed_ids.is_empty(), |d| {
                                d.cursor_pointer().hover(|s| s.bg(fg.opacity(0.08)))
                            })
                            .text_sm()
                            .text_color(if closed_ids.is_empty() { muted } else { fg })
                            .child(if all_selected {
                                tr("Select None")
                            } else {
                                tr("Select All")
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if closed_ids.is_empty() {
                                    return;
                                }
                                if all_selected {
                                    this.selected_custom_ids.clear();
                                } else {
                                    this.selected_custom_ids.extend(closed_ids.iter().copied());
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("custom-open-selected")
                            .px_5()
                            .py_2()
                            .rounded_full()
                            .bg(if chosen_count > 0 {
                                accent
                            } else {
                                accent.opacity(0.35)
                            })
                            .when(chosen_count > 0, |d| d.cursor_pointer())
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(self.scheme.remote_text.to_hsla())
                            .child(tr("Open"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if chosen_count > 0 {
                                    this.open_selected_custom_tabs(window, cx);
                                }
                            })),
                    ),
            )
    }
}
