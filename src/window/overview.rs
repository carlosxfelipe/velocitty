use std::collections::HashSet;
use std::path::Path;

use gpui::{Context, MouseButton, SharedString, Window, div, prelude::*, rems, svg};

use crate::ai::sessions::{AiSessionRecord, now_ms, supports_fork};
use crate::app_state::{AppState, notify_all_windows_ai_sessions, sp};
use crate::i18n::tr;
use crate::shell::format_with_tilde;

use super::headerbar::activity_color;
use super::{TermWindow, ViewMode};

fn format_session_age(last_active_ms: u64, now: u64) -> String {
    if last_active_ms == 0 || now <= last_active_ms {
        return tr("Just now").to_string();
    }
    let secs = (now - last_active_ms) / 1000;
    if secs < 60 {
        return tr("Just now").to_string();
    }
    let mins = secs / 60;
    if mins < 60 {
        return format!("{mins}m");
    }
    let hours = mins / 60;
    if hours < 24 {
        return format!("{hours}h");
    }
    let days = hours / 24;
    format!("{days}d")
}

impl TermWindow {
    /// Sessions open in any window. This window is read through `self`, because it is already
    /// being updated when views are drawn or clicked, and reading it again would panic.
    pub(super) fn all_live_ai_session_ids(&self, cx: &Context<Self>) -> HashSet<String> {
        let mut live_ids = HashSet::new();
        self.collect_live_ai_session_ids(cx, &mut live_ids);
        for weak in &cx.global::<AppState>().windows {
            if let Some(win) = weak.upgrade()
                && win.entity_id() != cx.entity_id()
            {
                win.read(cx).collect_live_ai_session_ids(cx, &mut live_ids);
            }
        }
        live_ids
    }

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
        let window_opacity = cx.global::<AppState>().settings.effective_window_opacity();
        let ov_bg = self.scheme.overview_bg.to_rgba(window_opacity);
        let fg = self.scheme.foreground.to_hsla();
        let muted = fg.opacity(0.58);
        let border = fg.opacity(0.14);
        let accent = self.scheme.remote.to_hsla();
        let accent_fg = self.scheme.remote_text.to_hsla();
        let wash = self.scheme.active_wash();
        let disable_ligatures = cx.global::<AppState>().settings.disable_ligatures;
        let mono = crate::fonts::terminal_font(
            crate::config::default_monospace_family(),
            disable_ligatures,
        );

        let (ai_sessions_enabled, dormant_sessions) = {
            let enabled = {
                let s = &cx.global::<AppState>().settings;
                s.ai_enabled && s.ai_save_sessions
            };
            if !enabled {
                (false, Vec::new())
            } else {
                let live_ids = self.all_live_ai_session_ids(cx);
                let dormant: Vec<AiSessionRecord> = cx
                    .global::<AppState>()
                    .ai_sessions
                    .sessions
                    .iter()
                    .filter(|s| !live_ids.contains(&s.id))
                    .take(12)
                    .cloned()
                    .collect();
                (true, dormant)
            }
        };
        let now = now_ms();

        div()
            .id("tab-overview")
            .flex_1()
            .size_full()
            .bg(ov_bg)
            .overflow_y_scroll()
            .p_6()
            .flex()
            .flex_col()
            .gap_6()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_5()
                    .children(self.tabs.iter().enumerate().map(|(idx, entity)| {
                        let tab = entity.read(cx);
                        let tab_id = tab.id;
                        let active = idx == self.active_index;
                        let panes = self.all_panes_for_tab(entity, cx);
                        let pane_count = panes.len();
                        let focused = if active {
                            self.active_focused_pane(cx).map(|p| p.read(cx))
                        } else {
                            None
                        };
                        let display_tab = focused.unwrap_or(tab);
                        let (card_bg, card_fg) = display_tab
                            .accent_color()
                            .or_else(|| tab.accent_color())
                            .map(|(b, f)| (b.to_hsla(), f.to_hsla()))
                            .unwrap_or((self.scheme.background.to_hsla(), fg));
                        let running = panes.iter().any(|p| p.read(cx).is_running_highlighted());
                        let activity = self.tab_aggregated_activity(entity, cx);
                        let activity_col = activity_color(&self.scheme, activity);
                        let activity_label = activity.label_key().map(tr);
                        let can_fork = ai_sessions_enabled
                            && display_tab.agent_profile.is_some_and(supports_fork);
                        let preview = display_tab.preview_lines(8).join("\n");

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
                                accent
                            } else if let Some(col) = activity_col {
                                col.opacity(0.68)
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
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .when_some(activity_col, |d, col| {
                                                d.child(
                                                    div()
                                                        .w(sp(6.0))
                                                        .h(sp(6.0))
                                                        .rounded_full()
                                                        .flex_shrink_0()
                                                        .bg(col),
                                                )
                                            })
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
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .when(pane_count > 1, |d| {
                                                d.child(
                                                    div()
                                                        .px_1p5()
                                                        .py_0p5()
                                                        .rounded_full()
                                                        .bg(card_fg.opacity(0.12))
                                                        .text_size(sp(10.0))
                                                        .text_color(card_fg)
                                                        .child(format!(
                                                            "{pane_count} {}",
                                                            tr("panes")
                                                        )),
                                                )
                                            })
                                            .when_some(activity_label, |d, label| {
                                                d.child(
                                                    div()
                                                        .px_1p5()
                                                        .py_0p5()
                                                        .rounded_full()
                                                        .bg(card_fg.opacity(0.12))
                                                        .text_size(sp(10.0))
                                                        .text_color(card_fg)
                                                        .child(label),
                                                )
                                            })
                                            .when(can_fork, |d| {
                                                d.child(
                                                    div()
                                                        .id(("ov-fork", tab_id))
                                                        .w(sp(20.0))
                                                        .h(sp(20.0))
                                                        .rounded_full()
                                                        .bg(card_fg.opacity(0.12))
                                                        .hover(|s| s.bg(card_fg.opacity(0.28)))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .child(
                                                            svg()
                                                                .path("icons/fork.svg")
                                                                .size(sp(10.0))
                                                                .text_color(card_fg),
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                cx.stop_propagation();
                                                                this.fork_live_tab(
                                                                    tab_id, window, cx,
                                                                );
                                                            },
                                                        )),
                                                )
                                            })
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
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            cx.stop_propagation();
                                                            this.request_close_tab(idx, window, cx);
                                                        },
                                                    )),
                                            ),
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
            .when(ai_sessions_enabled && !dormant_sessions.is_empty(), |d| {
                let has_unpinned = dormant_sessions.iter().any(|s| !s.pinned);
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .pt_2()
                        .border_t_1()
                        .border_color(border)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            svg()
                                                .path("icons/prefs-ai.svg")
                                                .size(sp(14.0))
                                                .text_color(muted),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(muted)
                                                .child(tr("Recent AI Sessions")),
                                        ),
                                )
                                .when(has_unpinned, |hdr| {
                                    hdr.child(
                                        div()
                                            .id("ov-clear-ai-sessions")
                                            .px_2p5()
                                            .py_1()
                                            .rounded_md()
                                            .cursor_pointer()
                                            .bg(fg.opacity(0.08))
                                            .hover(|s| s.bg(fg.opacity(0.16)))
                                            .text_xs()
                                            .text_color(muted)
                                            .child(tr("Clear"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let live_ids = this.all_live_ai_session_ids(cx);
                                                cx.global_mut::<AppState>()
                                                    .ai_sessions
                                                    .clear_dormant(&live_ids);
                                                notify_all_windows_ai_sessions(cx);
                                            })),
                                    )
                                }),
                        )
                        .child(div().flex().flex_wrap().gap_3().children(
                            dormant_sessions.into_iter().enumerate().map(|(idx, rec)| {
                                let id_resume = rec.id.clone();
                                let id_fork = rec.id.clone();
                                let id_pin = rec.id.clone();
                                let id_del = rec.id.clone();
                                let can_fork = supports_fork(rec.agent_profile);
                                let title = rec.display_title().to_string();
                                let cwd_label = format_with_tilde(Path::new(&rec.cwd));
                                let age = format_session_age(rec.last_active_at_ms, now);
                                let swatch = rec
                                    .parsed_color()
                                    .map(|c| self.scheme.custom_color(c).0.to_hsla());
                                let card_bg = self.scheme.background.to_hsla();

                                div()
                                    .id(SharedString::from(format!("ov-ai-session-{idx}")))
                                    .w(sp(270.0))
                                    .rounded_lg()
                                    .bg(card_bg)
                                    .border_1()
                                    .border_color(border)
                                    .hover(|s| s.border_color(fg.opacity(0.35)))
                                    .overflow_hidden()
                                    .relative()
                                    .cursor_pointer()
                                    .p_3()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .when_some(swatch, |card, col| {
                                        card.child(
                                            div()
                                                .absolute()
                                                .left_0()
                                                .top_0()
                                                .bottom_0()
                                                .w(sp(3.0))
                                                .bg(col),
                                        )
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.resume_ai_session(
                                            id_resume.clone(),
                                            false,
                                            window,
                                            cx,
                                        );
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_xs()
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(fg)
                                                    .truncate()
                                                    .child(title),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "ov-ai-pin-{idx}"
                                                            )))
                                                            .w(sp(20.0))
                                                            .h(sp(20.0))
                                                            .rounded_md()
                                                            .cursor_pointer()
                                                            .bg(if rec.pinned {
                                                                accent.opacity(0.22)
                                                            } else {
                                                                fg.opacity(0.06)
                                                            })
                                                            .hover(|s| s.bg(fg.opacity(0.16)))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .child(
                                                                svg()
                                                                    .path("icons/pin.svg")
                                                                    .size(sp(11.0))
                                                                    .text_color(if rec.pinned {
                                                                        accent
                                                                    } else {
                                                                        muted
                                                                    }),
                                                            )
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    cx.stop_propagation();
                                                                    this.toggle_pin_ai_session(
                                                                        &id_pin, cx,
                                                                    );
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "ov-ai-del-{idx}"
                                                            )))
                                                            .w(sp(20.0))
                                                            .h(sp(20.0))
                                                            .rounded_md()
                                                            .cursor_pointer()
                                                            .bg(fg.opacity(0.06))
                                                            .hover(|s| s.bg(fg.opacity(0.16)))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .child(
                                                                svg()
                                                                    .path("icons/close.svg")
                                                                    .size(sp(10.0))
                                                                    .text_color(muted),
                                                            )
                                                            .on_click(cx.listener(
                                                                move |_, _, _, cx| {
                                                                    cx.stop_propagation();
                                                                    cx.global_mut::<AppState>()
                                                                        .ai_sessions
                                                                        .remove(&id_del);
                                                                    notify_all_windows_ai_sessions(
                                                                        cx,
                                                                    );
                                                                },
                                                            )),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_size(sp(11.0))
                                                    .text_color(muted)
                                                    .truncate()
                                                    .child(cwd_label),
                                            )
                                            .child(
                                                div().text_size(sp(10.5)).text_color(muted).child(
                                                    format!(
                                                        "{} · {}",
                                                        rec.agent_profile.display_name(),
                                                        age
                                                    ),
                                                ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                div()
                                                    .px_2p5()
                                                    .py_1()
                                                    .rounded_md()
                                                    .bg(accent)
                                                    .hover(|s| s.bg(accent.opacity(0.88)))
                                                    .flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .child(
                                                        svg()
                                                            .path("icons/play.svg")
                                                            .size(sp(10.0))
                                                            .text_color(accent_fg),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(sp(11.0))
                                                            .font_weight(gpui::FontWeight::MEDIUM)
                                                            .text_color(accent_fg)
                                                            .child(tr("Resume")),
                                                    ),
                                            )
                                            .when(can_fork, |btns| {
                                                btns.child(
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "ov-ai-fork-{idx}"
                                                        )))
                                                        .px_2p5()
                                                        .py_1()
                                                        .rounded_md()
                                                        .cursor_pointer()
                                                        .bg(fg.opacity(0.08))
                                                        .hover(|s| s.bg(fg.opacity(0.16)))
                                                        .flex()
                                                        .items_center()
                                                        .gap_1()
                                                        .child(
                                                            svg()
                                                                .path("icons/fork.svg")
                                                                .size(sp(11.0))
                                                                .text_color(fg),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(sp(11.0))
                                                                .text_color(fg)
                                                                .child(tr("Fork")),
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                cx.stop_propagation();
                                                                this.resume_ai_session(
                                                                    id_fork.clone(),
                                                                    true,
                                                                    window,
                                                                    cx,
                                                                );
                                                            },
                                                        )),
                                                )
                                            }),
                                    )
                            }),
                        )),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui::{px, size};

    use super::*;

    #[gpui::test]
    async fn overview_opens_in_a_registered_window(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            let mut state = AppState::new();
            state.settings.shell = "/bin/sh".to_string();
            state.settings.ai_enabled = true;
            state.settings.ai_save_sessions = true;
            state.settings.ai_workspace_roots.clear();
            cx.set_global(state);
            crate::fonts::setup(cx);
        });
        let handle = cx.open_window(size(px(900.0), px(600.0)), |window, cx| {
            let mut win = TermWindow::new(1, window, cx);
            win.open_initial_tab(None, Some("/tmp".into()), None, window, cx);
            win
        });
        let other_handle = cx.open_window(size(px(900.0), px(600.0)), |window, cx| {
            let mut win = TermWindow::new(2, window, cx);
            win.open_initial_tab(None, Some("/tmp".into()), None, window, cx);
            win
        });
        other_handle
            .update(cx, |win, _, cx| {
                let entity = cx.entity().downgrade();
                cx.global_mut::<AppState>().windows.push(entity);
                win.tabs[0].update(cx, |tab, _| {
                    tab.ai_session_record_id = Some("other-live-session".to_string());
                });
            })
            .unwrap();
        handle
            .update(cx, |win, window, cx| {
                let entity = cx.entity().downgrade();
                cx.global_mut::<AppState>().windows.push(entity);
                win.tabs[0].update(cx, |tab, _| {
                    tab.ai_session_record_id = Some("live-session".to_string());
                });
                win.toggle_overview(window, cx);
            })
            .unwrap();
        // Draws the overview, which looks for live sessions in every window, this one included.
        cx.run_until_parked();

        handle
            .update(cx, |win, window, cx| {
                assert!(win.view_mode == ViewMode::Overview);
                // The "Clear" button makes the same lookup from a click.
                let live_ids = win.all_live_ai_session_ids(cx);
                assert!(live_ids.contains("live-session"));
                assert!(live_ids.contains("other-live-session"));
                win.hangup_all_tabs(cx);
                win.force_close = true;
                window.remove_window();
            })
            .unwrap();
        other_handle
            .update(cx, |win, window, cx| {
                win.hangup_all_tabs(cx);
                win.force_close = true;
                window.remove_window();
            })
            .unwrap();
    }
}
