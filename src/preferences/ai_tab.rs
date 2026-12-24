use std::path::Path;

use gpui::{Context, SharedString, div, prelude::*, px, svg};

use crate::ai::hooks::{
    HookInstallStatus, HookTarget, inspect_hook_status, install_hook_target, remove_hook_target,
};
use crate::ai::sessions::{format_session_age, now_ms};
use crate::ai::{AgentProfile, SkillLaunchMode};
use crate::app_state::{
    AppState, notify_all_windows_ai_sessions, notify_all_windows_settings, sp,
    toggle_pin_ai_session_global,
};
use crate::i18n::tr;
use crate::shell::format_with_tilde;

use super::PreferencesWindow;
use super::system_theme::ui_theme;
use super::widgets::{choice_row, section_header, switch_row};

impl PreferencesWindow {
    pub(super) fn render_ai(&self, is_dark: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<AppState>().settings.clone();
        let theme = ui_theme(is_dark);
        let (card_bg, fg, muted, border, accent, accent_fg, ok_col, warn_col, err_col) = (
            theme.card_bg,
            theme.fg,
            theme.muted,
            theme.border,
            theme.accent,
            theme.accent_fg,
            theme.ok,
            theme.warn,
            theme.err,
        );

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(section_header(tr("General"), muted))
            .child(
                div()
                    .rounded_lg()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .child(switch_row(
                        "ai-enabled",
                        tr("Enable AI Integration"),
                        Some(tr("Expose tab hook environment and agent status features")),
                        settings.ai_enabled,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.ai_enabled = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .when(settings.ai_enabled, |d| {
                        d.child(div().h(px(1.0)).bg(border)).child(
                            div()
                                .px_4()
                                .py_2p5()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_4()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .child(div().text_sm().child(tr("Default Agent")))
                                        .child(div().text_xs().text_color(muted).child(tr(
                                            "CLI agent used when launching AI actions",
                                        ))),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .justify_end()
                                        .items_center()
                                        .gap_1p5()
                                        .children(AgentProfile::ALL.into_iter().enumerate().map(
                                            |(idx, agent)| {
                                                let active = settings.ai_default_agent == agent;
                                                let installed =
                                                    self.available_agents.is_available(agent);
                                                div()
                                                    .id(("ai-agent-opt", idx as u64))
                                                    .px_2p5()
                                                    .py_1()
                                                    .rounded_md()
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .bg(if active {
                                                        accent
                                                    } else {
                                                        fg.opacity(0.08)
                                                    })
                                                    .when(!active, |b| {
                                                        b.hover(|s| s.bg(fg.opacity(0.16)))
                                                    })
                                                    .when(active, |b| {
                                                        b.hover(|s| s.bg(accent.opacity(0.88)))
                                                    })
                                                    .flex()
                                                    .items_center()
                                                    .gap_1p5()
                                                    .when(installed, |b| {
                                                        b.child(
                                                            div()
                                                                .w(sp(6.0))
                                                                .h(sp(6.0))
                                                                .rounded_full()
                                                                .bg(if active {
                                                                    accent_fg
                                                                } else {
                                                                    ok_col
                                                                }),
                                                        )
                                                    })
                                                    .child(
                                                        div()
                                                            .text_color(if active {
                                                                accent_fg
                                                            } else if installed {
                                                                fg
                                                            } else {
                                                                muted
                                                            })
                                                            .child(agent.display_name()),
                                                    )
                                                    .on_click(cx.listener(move |_, _, _, cx| {
                                                        cx.global_mut::<AppState>()
                                                            .settings
                                                            .ai_default_agent = agent;
                                                        notify_all_windows_settings(cx);
                                                    }))
                                            },
                                        ))
                                        .child(
                                            div()
                                                .id("ai-rescan-agents")
                                                .w(sp(26.0))
                                                .h(sp(26.0))
                                                .rounded_md()
                                                .cursor_pointer()
                                                .bg(fg.opacity(0.08))
                                                .hover(|s| s.bg(fg.opacity(0.16)))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(
                                                    svg()
                                                        .path("icons/refresh.svg")
                                                        .size(sp(13.0))
                                                        .text_color(fg),
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.rescan_agents(cx);
                                                })),
                                        ),
                                ),
                        )
                    }),
            )
            .when(settings.ai_enabled, |d| {
                d.child(section_header(tr("Activity & Titles"), muted))
                    .child(
                        div()
                            .rounded_lg()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .flex_col()
                            .child(switch_row(
                                "ai-show-activity",
                                tr("Show Agent Activity"),
                                Some(tr("Display working, waiting, and done indicators on tabs")),
                                settings.ai_show_activity,
                                fg,
                                muted,
                                accent,
                                cx,
                                |val, cx| {
                                    cx.global_mut::<AppState>().settings.ai_show_activity = val;
                                    notify_all_windows_settings(cx);
                                },
                            ))
                            .child(div().h(px(1.0)).bg(border))
                            .child(switch_row(
                                "ai-adopt-titles",
                                tr("Adopt Agent Tab Titles"),
                                Some(tr("Use concise task titles reported by running agents")),
                                settings.ai_adopt_agent_titles,
                                fg,
                                muted,
                                accent,
                                cx,
                                |val, cx| {
                                    cx.global_mut::<AppState>()
                                        .settings
                                        .ai_adopt_agent_titles = val;
                                    notify_all_windows_settings(cx);
                                },
                            )),
                    )
                    .child(section_header(tr("Sessions"), muted))
                    .child({
                        let (sessions, live_ids, scheme) = {
                            let state = cx.global::<AppState>();
                            (
                                state.ai_sessions.sessions.clone(),
                                state.collect_live_ai_session_ids(cx),
                                state.scheme_for_app(cx),
                            )
                        };
                        let saved_count = sessions.len();
                        let now = now_ms();
                        div()
                            .rounded_lg()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .flex_col()
                            .child(switch_row(
                                "ai-save-sessions",
                                tr("Save AI Session History"),
                                Some(tr(
                                    "Remember agent sessions to resume or fork later in Overview",
                                )),
                                settings.ai_save_sessions,
                                fg,
                                muted,
                                accent,
                                cx,
                                |val, cx| {
                                    cx.global_mut::<AppState>().settings.ai_save_sessions = val;
                                    notify_all_windows_settings(cx);
                                },
                            ))
                            .when(saved_count > 0, |card| {
                                let has_unpinned = sessions.iter().any(|s| !s.pinned);
                                let expanded = self.ai_sessions_expanded;
                                card.child(div().h(px(1.0)).bg(border))
                                    .child(
                                        div()
                                            .px_4()
                                            .py_2p5()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_4()
                                            .child(
                                                div()
                                                    .id("ai-sessions-toggle")
                                                    .flex_1()
                                                    .min_w_0()
                                                    .cursor_pointer()
                                                    .flex()
                                                    .flex_col()
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.ai_sessions_expanded = !expanded;
                                                        cx.notify();
                                                    }))
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .text_color(fg)
                                                            .child(tr("Saved Sessions")),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(muted)
                                                            .child(format!("{saved_count}")),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .when(expanded && has_unpinned, |hdr| {
                                                        hdr.child(
                                                            div()
                                                                .id("ai-clear-sessions")
                                                                .px_2p5()
                                                                .py_1()
                                                                .rounded_md()
                                                                .cursor_pointer()
                                                                .bg(fg.opacity(0.08))
                                                                .hover(|s| s.bg(fg.opacity(0.16)))
                                                                .text_xs()
                                                                .text_color(fg)
                                                                .child(tr("Clear"))
                                                                .on_click(cx.listener(
                                                                    |_, _, _, cx| {
                                                                        cx.global_mut::<AppState>()
                                                                            .ai_sessions
                                                                            .clear_unpinned();
                                                                        notify_all_windows_ai_sessions(cx);
                                                                    },
                                                                )),
                                                        )
                                                    })
                                                    .child(
                                                        div()
                                                            .id("ai-sessions-chevron")
                                                            .w(sp(26.0))
                                                            .h(sp(26.0))
                                                            .rounded_md()
                                                            .cursor_pointer()
                                                            .bg(fg.opacity(0.08))
                                                            .hover(|s| s.bg(fg.opacity(0.16)))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .child(
                                                                svg()
                                                                    .path(if expanded {
                                                                        "icons/down.svg"
                                                                    } else {
                                                                        "icons/chevron-right.svg"
                                                                    })
                                                                    .size(sp(11.0))
                                                                    .text_color(muted),
                                                            )
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    this.ai_sessions_expanded =
                                                                        !expanded;
                                                                    cx.notify();
                                                                },
                                                            )),
                                                    ),
                                            ),
                                    )
                                    .when(expanded, |card| {
                                        card.child(
                                            div()
                                                .px_4()
                                                .pb_3()
                                                .flex()
                                                .flex_col()
                                                .gap_1p5()
                                                .children(sessions.into_iter().enumerate().map(
                                                |(idx, rec)| {
                                                    let id_pin = rec.id.clone();
                                                    let id_del = rec.id.clone();
                                                    let is_live = live_ids.contains(&rec.id);
                                                    let raw_title = rec.display_title().trim();
                                                    let title = if raw_title.is_empty() {
                                                        rec.agent_profile
                                                            .display_name()
                                                            .to_string()
                                                    } else {
                                                        raw_title.to_string()
                                                    };
                                                    let cwd_label =
                                                        format_with_tilde(Path::new(&rec.cwd));
                                                    let age = format_session_age(
                                                        rec.last_active_at_ms,
                                                        now,
                                                    );
                                                    let swatch = rec
                                                        .parsed_color()
                                                        .map(|c| scheme.custom_color(c).0.to_hsla());

                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "ai-saved-session-{idx}"
                                                        )))
                                                        .flex_shrink_0()
                                                        .relative()
                                                        .overflow_hidden()
                                                        .rounded_md()
                                                        .bg(fg.opacity(0.06))
                                                        .px_3()
                                                        .py_2()
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap_3()
                                                        .when_some(swatch, |row, col| {
                                                            row.child(
                                                                div()
                                                                    .absolute()
                                                                    .left_0()
                                                                    .top_0()
                                                                    .bottom_0()
                                                                    .w(sp(3.0))
                                                                    .bg(col),
                                                            )
                                                        })
                                                        .child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .flex()
                                                                .flex_col()
                                                                .gap_0p5()
                                                                .child(
                                                                    div()
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap_1p5()
                                                                        .min_w_0()
                                                                        .when(is_live, |line| {
                                                                            line.child(
                                                                                div()
                                                                                    .w(sp(6.0))
                                                                                    .h(sp(6.0))
                                                                                    .rounded_full()
                                                                                    .flex_shrink_0()
                                                                                    .bg(ok_col),
                                                                            )
                                                                        })
                                                                        .child(
                                                                            div()
                                                                                .text_xs()
                                                                                .font_weight(
                                                                                    gpui::FontWeight::MEDIUM,
                                                                                )
                                                                                .text_color(fg)
                                                                                .truncate()
                                                                                .child(title),
                                                                        )
                                                                        .when_some(
                                                                            rec.subtopic.as_ref(),
                                                                            |line, sub| {
                                                                                line.child(
                                                                                    div()
                                                                                        .flex_shrink_0()
                                                                                        .px_1p5()
                                                                                        .py_0p5()
                                                                                        .rounded_sm()
                                                                                        .bg(fg.opacity(
                                                                                            0.08,
                                                                                        ))
                                                                                        .text_size(
                                                                                            sp(10.0),
                                                                                        )
                                                                                        .text_color(
                                                                                            muted,
                                                                                        )
                                                                                        .child(
                                                                                            format!(
                                                                                                "#{sub}"
                                                                                            ),
                                                                                        ),
                                                                                )
                                                                            },
                                                                        ),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap_1p5()
                                                                        .min_w_0()
                                                                        .child(
                                                                            div()
                                                                                .flex_shrink_0()
                                                                                .text_xs()
                                                                                .text_color(muted)
                                                                                .child(
                                                                                    rec.agent_profile
                                                                                        .display_name(),
                                                                                ),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .text_xs()
                                                                                .text_color(muted)
                                                                                .child("·"),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .flex_shrink_0()
                                                                                .text_xs()
                                                                                .text_color(muted)
                                                                                .child(age),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .text_xs()
                                                                                .text_color(muted)
                                                                                .child("·"),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .flex_1()
                                                                                .min_w_0()
                                                                                .text_xs()
                                                                                .text_color(muted)
                                                                                .truncate()
                                                                                .child(cwd_label),
                                                                        ),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex_shrink_0()
                                                                .flex()
                                                                .items_center()
                                                                .gap_2()
                                                                .child(
                                                                    div()
                                                                        .id((
                                                                            "ai-session-pin",
                                                                            idx as u64,
                                                                        ))
                                                                        .w(sp(30.0))
                                                                        .h(sp(30.0))
                                                                        .rounded_md()
                                                                        .cursor_pointer()
                                                                        .bg(if rec.pinned {
                                                                            accent.opacity(0.20)
                                                                        } else {
                                                                            fg.opacity(0.08)
                                                                        })
                                                                        .hover(|s| {
                                                                            s.bg(if rec.pinned {
                                                                                accent.opacity(0.30)
                                                                            } else {
                                                                                fg.opacity(0.16)
                                                                            })
                                                                        })
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .child(
                                                                            svg()
                                                                                .path(
                                                                                    "icons/pin.svg",
                                                                                )
                                                                                .size(sp(13.0))
                                                                                .text_color(
                                                                                    if rec.pinned {
                                                                                        accent
                                                                                    } else {
                                                                                        fg.opacity(
                                                                                            0.75,
                                                                                        )
                                                                                    },
                                                                                ),
                                                                        )
                                                                        .on_click(cx.listener(
                                                                            move |_, _, _, cx| {
                                                                                toggle_pin_ai_session_global(&id_pin, cx);
                                                                            },
                                                                        )),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .id((
                                                                            "ai-session-del",
                                                                            idx as u64,
                                                                        ))
                                                                        .w(sp(30.0))
                                                                        .h(sp(30.0))
                                                                        .rounded_md()
                                                                        .cursor_pointer()
                                                                        .bg(fg.opacity(0.08))
                                                                        .hover(|s| {
                                                                            s.bg(fg.opacity(0.16))
                                                                        })
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .child(
                                                                            svg()
                                                                                .path(
                                                                                    "icons/close.svg",
                                                                                )
                                                                                .size(sp(12.0))
                                                                                .text_color(
                                                                                    fg.opacity(
                                                                                        0.75,
                                                                                    ),
                                                                                ),
                                                                        )
                                                                        .on_click(cx.listener(
                                                                            move |_, _, _, cx| {
                                                                                cx.global_mut::<AppState>()
                                                                                    .ai_sessions
                                                                                    .remove(&id_del);
                                                                                notify_all_windows_ai_sessions(cx);
                                                                            },
                                                                        )),
                                                                ),
                                                        )
                                                },
                                            )),
                                        )
                                    })
                            })
                    })
                    .child(section_header(tr("Skills"), muted))
                    .child(
                        div()
                            .rounded_lg()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .flex_col()
                            .child(choice_row(
                                "ai-skill-mode",
                                tr("Skill Launch Mode"),
                                &[
                                    (SkillLaunchMode::Draft, tr("Stage Draft")),
                                    (SkillLaunchMode::Immediate, tr("Run Immediately")),
                                ],
                                settings.ai_skill_launch_mode,
                                fg,
                                muted,
                                (accent, accent_fg),
                                cx,
                                |val, cx| {
                                    cx.global_mut::<AppState>().settings.ai_skill_launch_mode = val;
                                    notify_all_windows_settings(cx);
                                },
                            )),
                    )
                    .child(section_header(tr("Projects Sidebar"), muted))
                    .child(
                        div()
                            .rounded_lg()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .flex_col()
                            .child(switch_row(
                                "ai-sidebar-enabled",
                                tr("Enable Projects Sidebar"),
                                Some(tr(
                                    "Show a collapsible sidebar grouping tabs and AI sessions by project",
                                )),
                                settings.ai_sidebar_enabled,
                                fg,
                                muted,
                                accent,
                                cx,
                                |val, cx| {
                                    let state = &mut cx.global_mut::<AppState>().settings;
                                    state.ai_sidebar_enabled = val;
                                    if val {
                                        state.ai_sidebar_open = true;
                                    }
                                    notify_all_windows_settings(cx);
                                },
                            ))
                            .when(settings.ai_sidebar_enabled, |card| {
                                let roots = settings.ai_workspace_roots.clone();
                                card.child(div().h(px(1.0)).bg(border))
                                    .child(switch_row(
                                        "ai-sidebar-open",
                                        tr("Open Sidebar on Startup"),
                                        None,
                                        settings.ai_sidebar_open,
                                        fg,
                                        muted,
                                        accent,
                                        cx,
                                        |val, cx| {
                                            cx.global_mut::<AppState>().settings.ai_sidebar_open =
                                                val;
                                            notify_all_windows_settings(cx);
                                        },
                                    ))
                                    .child(div().h(px(1.0)).bg(border))
                                    .child(switch_row(
                                        "ai-only-context-folders",
                                        tr("Only Show AI Context Folders"),
                                        Some(tr(
                                            "Filter folders to *-Hub or directories with AGENTS.md / CLAUDE.md",
                                        )),
                                        settings.ai_only_context_folders,
                                        fg,
                                        muted,
                                        accent,
                                        cx,
                                        |val, cx| {
                                            cx.global_mut::<AppState>()
                                                .settings
                                                .ai_only_context_folders = val;
                                            notify_all_windows_settings(cx);
                                        },
                                    ))
                                    .child(div().h(px(1.0)).bg(border))
                                    .child(
                                        div()
                                            .px_4()
                                            .py_3()
                                            .flex()
                                            .flex_col()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .text_color(fg)
                                                            .child(tr("Workspace Folders")),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(muted)
                                                            .child(tr(
                                                                "Parent directories scanned for projects",
                                                            )),
                                                    ),
                                            )
                                            .when(!roots.is_empty(), |list| {
                                                list.child(
                                                    div().flex().flex_col().gap_1().children(
                                                        roots.into_iter().enumerate().map(
                                                            |(idx, root)| {
                                                                let display = format_with_tilde(
                                                                    std::path::Path::new(&root),
                                                                );
                                                                div()
                                                                    .id(("ws-root", idx as u64))
                                                                    .px_2p5()
                                                                    .py_1()
                                                                    .rounded_md()
                                                                    .bg(fg.opacity(0.06))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_between()
                                                                    .gap_2()
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .text_xs()
                                                                            .text_color(fg)
                                                                            .truncate()
                                                                            .child(display),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .id((
                                                                                "ws-root-del",
                                                                                idx as u64,
                                                                            ))
                                                                            .w(sp(20.0))
                                                                            .h(sp(20.0))
                                                                            .rounded_md()
                                                                            .cursor_pointer()
                                                                            .hover(|s| {
                                                                                s.bg(fg.opacity(0.14))
                                                                            })
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_center()
                                                                            .child(
                                                                                svg()
                                                                                    .path(
                                                                                        "icons/close.svg",
                                                                                    )
                                                                                    .size(sp(10.0))
                                                                                    .text_color(muted),
                                                                            )
                                                                            .on_click(cx.listener(
                                                                                move |_, _, _, cx| {
                                                                                    let roots = &mut cx
                                                                                        .global_mut::<AppState>()
                                                                                        .settings
                                                                                        .ai_workspace_roots;
                                                                                    if idx < roots.len() {
                                                                                        roots.remove(idx);
                                                                                        notify_all_windows_settings(cx);
                                                                                    }
                                                                                },
                                                                            )),
                                                                    )
                                                            },
                                                        ),
                                                    ),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .child(self.workspace_root_input.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .id("ws-root-add")
                                                            .px_3()
                                                            .py_1()
                                                            .rounded_md()
                                                            .cursor_pointer()
                                                            .bg(accent)
                                                            .hover(|s| s.bg(accent.opacity(0.88)))
                                                            .text_xs()
                                                            .font_weight(gpui::FontWeight::MEDIUM)
                                                            .text_color(accent_fg)
                                                            .child(tr("Add"))
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.add_workspace_root(cx);
                                                                },
                                                            )),
                                                    ),
                                            )
                                            .when_some(
                                                self.workspace_root_error.as_ref(),
                                                |col, err| {
                                                    col.child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(err_col)
                                                            .child(err.clone()),
                                                    )
                                                },
                                            ),
                                    )
                            }),
                    )
                    .child(section_header(tr("Agent Hooks"), muted))
                    .child(
                        div()
                            .rounded_lg()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .flex_col()
                            .children(HookTarget::ALL.into_iter().enumerate().map(|(idx, target)| {
                                let status = inspect_hook_status(target);
                                let (status_label, dot_col, status_fg) = match status {
                                    HookInstallStatus::Installed => {
                                        (tr("Installed"), ok_col, ok_col)
                                    }
                                    HookInstallStatus::NeedsUpdate => {
                                        (tr("Update Available"), warn_col, warn_col)
                                    }
                                    HookInstallStatus::NotInstalled => {
                                        (tr("Not Installed"), muted.opacity(0.55), muted)
                                    }
                                    HookInstallStatus::InvalidConfig => {
                                        (tr("Invalid Config"), err_col, err_col)
                                    }
                                };
                                let show_install = status != HookInstallStatus::Installed;
                                let install_label = if matches!(
                                    status,
                                    HookInstallStatus::NeedsUpdate
                                        | HookInstallStatus::InvalidConfig
                                ) {
                                    tr("Update")
                                } else {
                                    tr("Install")
                                };
                                let show_remove = status != HookInstallStatus::NotInstalled;

                                div()
                                    .flex()
                                    .flex_col()
                                    .when(idx > 0, |row| row.child(div().h(px(1.0)).bg(border)))
                                    .child(
                                        div()
                                            .px_4()
                                            .py_2p5()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_4()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_col()
                                                    .gap_0p5()
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .text_color(fg)
                                                            .child(target.display_name()),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap_1p5()
                                                            .child(
                                                                div()
                                                                    .w(sp(6.0))
                                                                    .h(sp(6.0))
                                                                    .rounded_full()
                                                                    .flex_shrink_0()
                                                                    .bg(dot_col),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex_shrink_0()
                                                                    .text_xs()
                                                                    .text_color(status_fg)
                                                                    .child(status_label),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .text_color(muted)
                                                                    .child("·"),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .text_xs()
                                                                    .text_color(muted)
                                                                    .truncate()
                                                                    .child(
                                                                        target
                                                                            .config_display_path(),
                                                                    ),
                                                            ),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .when(show_install, |btns| {
                                                        btns.child(
                                                            div()
                                                                .id(("hook-install", idx as u64))
                                                                .px_2p5()
                                                                .py_1()
                                                                .rounded_md()
                                                                .cursor_pointer()
                                                                .bg(accent)
                                                                .hover(|s| {
                                                                    s.bg(accent.opacity(0.88))
                                                                })
                                                                .text_xs()
                                                                .font_weight(
                                                                    gpui::FontWeight::MEDIUM,
                                                                )
                                                                .text_color(accent_fg)
                                                                .child(install_label)
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        match install_hook_target(
                                                                            target,
                                                                        ) {
                                                                            Ok(()) => {
                                                                                this.ai_hook_notice =
                                                                                    None;
                                                                            }
                                                                            Err(err) => {
                                                                                this.ai_hook_notice =
                                                                                    Some((
                                                                                        true,
                                                                                        err.to_string(),
                                                                                    ));
                                                                            }
                                                                        }
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                        )
                                                    })
                                                    .when(show_remove, |btns| {
                                                        btns.child(
                                                            div()
                                                                .id(("hook-remove", idx as u64))
                                                                .px_2p5()
                                                                .py_1()
                                                                .rounded_md()
                                                                .cursor_pointer()
                                                                .bg(fg.opacity(0.08))
                                                                .hover(|s| s.bg(fg.opacity(0.16)))
                                                                .text_xs()
                                                                .text_color(fg)
                                                                .child(tr("Remove"))
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        match remove_hook_target(
                                                                            target,
                                                                        ) {
                                                                            Ok(()) => {
                                                                                this.ai_hook_notice =
                                                                                    None;
                                                                            }
                                                                            Err(err) => {
                                                                                this.ai_hook_notice =
                                                                                    Some((
                                                                                        true,
                                                                                        err.to_string(),
                                                                                    ));
                                                                            }
                                                                        }
                                                                        cx.notify();
                                                                    },
                                                                )),
                                                        )
                                                    }),
                                            ),
                                    )
                            })),
                    )
                    .when_some(self.ai_hook_notice.as_ref(), |d, (is_err, msg)| {
                        let col = if *is_err { err_col } else { ok_col };
                        d.child(
                            div()
                                .px_3()
                                .py_2()
                                .rounded_md()
                                .bg(col.opacity(0.14))
                                .border_1()
                                .border_color(col.opacity(0.35))
                                .text_xs()
                                .text_color(fg)
                                .child(msg.clone()),
                        )
                    })
            })
    }
}
