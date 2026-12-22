use std::collections::BTreeMap;
use std::path::Path;

use gpui::{AnyElement, Context, CursorStyle, MouseButton, SharedString, div, prelude::*, svg};

use crate::ai::projects::{DiscoveredProject, ProjectDocKind, ProjectOrderOp, filter_projects};
use crate::ai::sessions::{AiSessionRecord, normalize_subtopic, supports_fork};
use crate::app_state::{AppState, open_ai_preferences_window, sp};
use crate::i18n::tr;

use super::super::headerbar::activity_color;
use super::super::{TermWindow, ViewMode};
use super::{LiveTabInfo, SubtopicBucket, subtopic_key};

impl TermWindow {
    pub(in crate::window) fn render_projects_sidebar(
        &self,
        window_width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let max_w = (window_width - 280.0).clamp(200.0, 420.0);
        let sidebar_w = self.projects_sidebar.width.clamp(200.0, max_w);

        let window_opacity = cx.global::<AppState>().settings.effective_window_opacity();
        let bg = self.scheme.overview_bg.to_rgba(window_opacity);
        let card_bg = self.scheme.background.to_hsla();
        let fg = self.scheme.foreground.to_hsla();
        let muted = fg.opacity(0.58);
        let border = fg.opacity(0.11);
        let accent = self.scheme.remote.to_hsla();

        let hidden_count = self
            .projects_sidebar
            .projects
            .iter()
            .filter(|p| p.hidden)
            .count();
        let show_hidden = self.projects_sidebar.show_hidden_projects;
        let filtered_projects: Vec<&DiscoveredProject> = filter_projects(
            &self.projects_sidebar.projects,
            &self.projects_sidebar.search_query,
        )
        .into_iter()
        .filter(|p| show_hidden || !p.hidden)
        .collect();
        let q_lower = self
            .projects_sidebar
            .search_query
            .trim()
            .to_ascii_lowercase();
        let total_tabs = self.tabs.len();
        let active_tab_id = self.current_tab().map(|t| t.read(cx).id);
        let selected_id = self.projects_sidebar.selected_project_id.as_deref();
        let has_roots = !cx
            .global::<AppState>()
            .effective_workspace_roots()
            .is_empty();

        let ai_save_sessions = {
            let s = &cx.global::<AppState>().settings;
            s.ai_enabled && s.ai_save_sessions
        };
        let dormant_sessions: Vec<AiSessionRecord> = if ai_save_sessions {
            let live_ws_ids = self.all_live_ai_session_ids(cx);
            cx.global::<AppState>()
                .ai_sessions
                .sessions
                .iter()
                .filter(|r| !live_ws_ids.contains(&r.id))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };

        let live_tabs: Vec<LiveTabInfo> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(idx, entity)| {
                let t = entity.read(cx);
                let panes = self.all_panes_for_tab(entity, cx);
                let attention = panes.iter().any(|p| p.read(cx).needs_attention);
                let dot_col =
                    activity_color(&self.scheme, self.tab_aggregated_activity(entity, cx))
                        .or_else(|| attention.then_some(accent));
                LiveTabInfo {
                    idx,
                    id: t.id,
                    ai_session_record_id: t.ai_session_record_id.clone(),
                    subtopic: t.subtopic.clone(),
                    title: t.title.clone(),
                    cwd: t.current_directory(),
                    dot_col,
                }
            })
            .collect();

        let tab_owner: Vec<Option<String>> = live_tabs
            .iter()
            .map(|tab| {
                self.projects_sidebar
                    .projects
                    .iter()
                    .filter(|p| tab.cwd.starts_with(&p.path))
                    .max_by_key(|p| p.path.as_os_str().len())
                    .map(|p| p.id.clone())
            })
            .collect();

        let other_tabs: Vec<&LiveTabInfo> = live_tabs
            .iter()
            .enumerate()
            .filter_map(|(i, tab)| {
                let unmatched = tab_owner[i].is_none();
                let matches_q =
                    q_lower.is_empty() || tab.title.to_ascii_lowercase().contains(&q_lower);
                (unmatched && matches_q).then_some(tab)
            })
            .collect();

        div()
            .id("projects-sidebar-wrap")
            .w(sp(sidebar_w))
            .flex_shrink_0()
            .h_full()
            .bg(bg)
            .border_r_1()
            .border_color(border)
            .relative()
            .flex()
            .flex_col()
            .child(
                div()
                    .p_2p5()
                    .border_b_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .child(self.projects_sidebar.search_input.clone()),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_1()
                            .when(has_roots, |bar| {
                                bar.child(
                                    div()
                                        .id("sidebar-new-project-btn")
                                        .flex_1()
                                        .h(sp(24.0))
                                        .rounded_md()
                                        .cursor_pointer()
                                        .bg(fg.opacity(0.06))
                                        .hover(|s| s.bg(fg.opacity(0.14)))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            svg()
                                                .path("icons/tab-new.svg")
                                                .size(sp(12.0))
                                                .text_color(fg),
                                        )
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_new_project_modal(window, cx);
                                        })),
                                )
                            })
                            .child(
                                div()
                                    .id("sidebar-refresh-btn")
                                    .flex_1()
                                    .h(sp(24.0))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .bg(fg.opacity(0.06))
                                    .hover(|s| s.bg(fg.opacity(0.14)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(svg().path("icons/refresh.svg").size(sp(12.0)).text_color(
                                        if self.projects_sidebar.is_scanning {
                                            accent
                                        } else {
                                            fg
                                        },
                                    ))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.start_projects_scan(cx);
                                    })),
                            )
                            .child(
                                div()
                                    .id("sidebar-skills-btn")
                                    .flex_1()
                                    .h(sp(24.0))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .bg(fg.opacity(0.06))
                                    .hover(|s| s.bg(fg.opacity(0.14)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        svg()
                                            .path("icons/prefs-ai.svg")
                                            .size(sp(12.0))
                                            .text_color(accent),
                                    )
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_skill_launcher(window, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .id("sidebar-prefs-btn")
                                    .flex_1()
                                    .h(sp(24.0))
                                    .rounded_md()
                                    .cursor_pointer()
                                    .bg(fg.opacity(0.06))
                                    .hover(|s| s.bg(fg.opacity(0.14)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        svg()
                                            .path("icons/settings.svg")
                                            .size(sp(12.0))
                                            .text_color(muted),
                                    )
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        open_ai_preferences_window(cx);
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .id("projects-sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .id("sidebar-all-tabs")
                            .px_2p5()
                            .py_1p5()
                            .rounded_md()
                            .cursor_pointer()
                            .bg(if selected_id.is_none() {
                                accent.opacity(0.18)
                            } else {
                                gpui::transparent_black()
                            })
                            .hover(|s| s.bg(fg.opacity(0.08)))
                            .flex()
                            .items_center()
                            .justify_between()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.projects_sidebar.selected_project_id = None;
                                this.focus_active_terminal(window, cx);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(fg)
                                    .child(tr("All Tabs")),
                            )
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(fg.opacity(0.10))
                                    .text_size(sp(10.0))
                                    .text_color(muted)
                                    .child(format!("{total_tabs}")),
                            ),
                    )
                    .when(hidden_count > 0, |d| {
                        let toggle_label = if show_hidden {
                            format!("{} ({hidden_count})", tr("Hide Hidden Projects"))
                        } else {
                            format!("{} ({hidden_count})", tr("Show Hidden Projects"))
                        };
                        d.child(
                            div()
                                .id("sidebar-toggle-hidden")
                                .px_2p5()
                                .py_1()
                                .rounded_sm()
                                .cursor_pointer()
                                .hover(|s| s.bg(fg.opacity(0.06)))
                                .text_size(sp(10.5))
                                .text_color(muted)
                                .child(toggle_label)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.projects_sidebar.show_hidden_projects =
                                        !this.projects_sidebar.show_hidden_projects;
                                    cx.notify();
                                })),
                        )
                    })
                    .when(filtered_projects.is_empty(), |d| {
                        d.child(
                            div()
                                .px_2p5()
                                .py_4()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(muted)
                                        .text_center()
                                        .child(tr("No projects found")),
                                )
                                .child(
                                    div()
                                        .id("sidebar-configure-roots")
                                        .px_2p5()
                                        .py_1()
                                        .rounded_md()
                                        .cursor_pointer()
                                        .bg(fg.opacity(0.08))
                                        .hover(|s| s.bg(fg.opacity(0.16)))
                                        .text_size(sp(11.0))
                                        .text_color(fg)
                                        .text_center()
                                        .child(tr("Configure Workspace Folders in Preferences"))
                                        .on_click(cx.listener(|_, _, _, cx| {
                                            open_ai_preferences_window(cx);
                                        })),
                                ),
                        )
                    })
                    .children(filtered_projects.into_iter().enumerate().map(|(p_idx, project)| {
                        let proj = project.clone();
                        let proj_shell = project.clone();
                        let proj_agent = project.clone();
                        let proj_toggle = project.id.clone();
                        let proj_color_id = project.id.clone();
                        let proj_up_id = project.id.clone();
                        let proj_down_id = project.id.clone();
                        let proj_hide_id = project.id.clone();
                        let is_selected = selected_id == Some(project.id.as_str());
                        let swatch = self.scheme.custom_color(project.color).0.to_hsla();

                        let proj_tabs: Vec<&LiveTabInfo> = live_tabs
                            .iter()
                            .enumerate()
                            .filter_map(|(i, t)| {
                                (tab_owner[i].as_deref() == Some(project.id.as_str())).then_some(t)
                            })
                            .collect();
                        let proj_dormant: Vec<&AiSessionRecord> = dormant_sessions
                            .iter()
                            .filter(|s| Path::new(&s.cwd).starts_with(&project.path))
                            .take(6)
                            .collect();

                        let has_children = !proj_tabs.is_empty()
                            || !proj_dormant.is_empty()
                            || !project.sub_repos.is_empty()
                            || project.has_ai_docs
                            || project.context_files.readme_md;
                        let is_expanded = (has_children || is_selected)
                            && !self.projects_sidebar.collapsed_projects.contains(&project.id);

                        let mut ungrouped_tabs = Vec::new();
                        let mut ungrouped_dormant = Vec::new();
                        let mut topic_map: BTreeMap<String, (Vec<&LiveTabInfo>, Vec<&AiSessionRecord>)> =
                            BTreeMap::new();
                        for tab in proj_tabs.iter().copied() {
                            if let Some(topic) = normalize_subtopic(tab.subtopic.as_deref()) {
                                topic_map.entry(topic).or_default().0.push(tab);
                            } else {
                                ungrouped_tabs.push(tab);
                            }
                        }
                        for rec in proj_dormant.iter().copied() {
                            if let Some(topic) = normalize_subtopic(rec.subtopic.as_deref()) {
                                topic_map.entry(topic).or_default().1.push(rec);
                            } else {
                                ungrouped_dormant.push(rec);
                            }
                        }
                        let subtopic_buckets: Vec<SubtopicBucket<'_>> = topic_map
                            .into_iter()
                            .map(|(topic, (tabs, dormant))| SubtopicBucket {
                                topic,
                                tabs,
                                dormant,
                            })
                            .collect();
                        let live_tab_count = proj_tabs.len();

                        div()
                            .id(SharedString::from(format!("proj-card-{p_idx}")))
                            .rounded_md()
                            .bg(if is_selected {
                                card_bg.opacity(0.75)
                            } else {
                                gpui::transparent_black()
                            })
                            .when(project.hidden, |d| d.opacity(0.6))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id(SharedString::from(format!("proj-row-{p_idx}")))
                                    .px_2()
                                    .py_1p5()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(fg.opacity(0.08)))
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.select_or_open_project(&proj, window, cx);
                                    }))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("proj-tog-{p_idx}")))
                                            .w(sp(14.0))
                                            .h(sp(14.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .when(has_children || is_selected, |c| {
                                                c.child(
                                                    svg()
                                                        .path(if is_expanded {
                                                            "icons/down.svg"
                                                        } else {
                                                            "icons/chevron-right.svg"
                                                        })
                                                        .size(sp(10.0))
                                                        .text_color(muted),
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    if !this
                                                        .projects_sidebar
                                                        .collapsed_projects
                                                        .remove(&proj_toggle)
                                                    {
                                                        this.projects_sidebar
                                                            .collapsed_projects
                                                            .insert(proj_toggle.clone());
                                                    }
                                                    cx.notify();
                                                }))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("proj-swatch-{p_idx}")))
                                            .w(sp(4.0))
                                            .h(sp(14.0))
                                            .rounded_full()
                                            .flex_shrink_0()
                                            .bg(swatch)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.cycle_project_color(&proj_color_id, cx);
                                            })),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(if is_selected {
                                                        gpui::FontWeight::SEMIBOLD
                                                    } else {
                                                        gpui::FontWeight::MEDIUM
                                                    })
                                                    .text_color(fg)
                                                    .truncate()
                                                    .child(project.name.clone()),
                                            )
                                            .when_some(project.git_branch.as_ref(), |col, br| {
                                                col.child(
                                                    div()
                                                        .text_size(sp(10.0))
                                                        .text_color(muted)
                                                        .truncate()
                                                        .child(br.clone()),
                                                )
                                            }),
                                    )
                                    .when(live_tab_count > 0, |r| {
                                        r.child(
                                            div()
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded_full()
                                                .bg(fg.opacity(0.08))
                                                .text_size(sp(10.0))
                                                .text_color(muted)
                                                .child(format!("{live_tab_count}")),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("proj-new-{p_idx}")))
                                            .w(sp(20.0))
                                            .h(sp(20.0))
                                            .rounded_sm()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(fg.opacity(0.14)))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                svg()
                                                    .path("icons/tab-new.svg")
                                                    .size(sp(11.0))
                                                    .text_color(muted),
                                            )
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.open_project_tab(
                                                    &proj_shell.path,
                                                    &proj_shell.name,
                                                    false,
                                                    None,
                                                    window,
                                                    cx,
                                                );
                                            })),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("proj-ai-{p_idx}")))
                                            .w(sp(20.0))
                                            .h(sp(20.0))
                                            .rounded_sm()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(accent.opacity(0.22)))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                svg()
                                                    .path("icons/prefs-ai.svg")
                                                    .size(sp(11.0))
                                                    .text_color(accent),
                                            )
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.open_project_tab(
                                                    &proj_agent.path,
                                                    &proj_agent.name,
                                                    true,
                                                    None,
                                                    window,
                                                    cx,
                                                );
                                            })),
                                    ),
                            )
                            .when(is_expanded, |card| {
                                let doc_chips = ProjectDocKind::ALL.into_iter().enumerate().map(|(d_idx, kind)| {
                                    let present = kind.is_present(&project.context_files);
                                    let p_path = project.path.clone();
                                    let p_name = project.name.clone();
                                    div()
                                        .id(SharedString::from(format!("proj-doc-{p_idx}-{d_idx}")))
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .bg(if present {
                                            accent.opacity(0.14)
                                        } else {
                                            fg.opacity(0.05)
                                        })
                                        .hover(|s| s.bg(accent.opacity(0.24)))
                                        .text_size(sp(9.5))
                                        .text_color(if present { fg } else { muted })
                                        .child(kind.short_label())
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.open_doc_viewer(
                                                p_path.clone(),
                                                p_name.clone(),
                                                kind,
                                                false,
                                                cx,
                                            );
                                        }))
                                });

                                card.child(
                                    div()
                                        .ml_4()
                                        .pl_2()
                                        .pb_1p5()
                                        .border_l_1()
                                        .border_color(border)
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .when(is_selected, |col| {
                                            col.child(
                                                div()
                                                    .pt_0p5()
                                                    .flex()
                                                    .flex_wrap()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap_1()
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_wrap()
                                                            .gap_1()
                                                            .children(doc_chips),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap_0p5()
                                                            .child(
                                                                div()
                                                                    .id(SharedString::from(format!(
                                                                        "proj-up-{p_idx}"
                                                                    )))
                                                                    .w(sp(16.0))
                                                                    .h(sp(16.0))
                                                                    .rounded_sm()
                                                                    .cursor_pointer()
                                                                    .hover(|s| s.bg(fg.opacity(0.12)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .child(
                                                                        svg()
                                                                            .path("icons/up.svg")
                                                                            .size(sp(9.0))
                                                                            .text_color(muted),
                                                                    )
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            cx.stop_propagation();
                                                                            this.move_project_order(
                                                                                &proj_up_id,
                                                                                ProjectOrderOp::Up,
                                                                                cx,
                                                                            );
                                                                        },
                                                                    )),
                                                            )
                                                            .child(
                                                                div()
                                                                    .id(SharedString::from(format!(
                                                                        "proj-down-{p_idx}"
                                                                    )))
                                                                    .w(sp(16.0))
                                                                    .h(sp(16.0))
                                                                    .rounded_sm()
                                                                    .cursor_pointer()
                                                                    .hover(|s| s.bg(fg.opacity(0.12)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .child(
                                                                        svg()
                                                                            .path("icons/down.svg")
                                                                            .size(sp(9.0))
                                                                            .text_color(muted),
                                                                    )
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            cx.stop_propagation();
                                                                            this.move_project_order(
                                                                                &proj_down_id,
                                                                                ProjectOrderOp::Down,
                                                                                cx,
                                                                            );
                                                                        },
                                                                    )),
                                                            )
                                                            .child(
                                                                div()
                                                                    .id(SharedString::from(format!(
                                                                        "proj-hide-{p_idx}"
                                                                    )))
                                                                    .px_1()
                                                                    .h(sp(16.0))
                                                                    .rounded_sm()
                                                                    .cursor_pointer()
                                                                    .hover(|s| s.bg(fg.opacity(0.12)))
                                                                    .flex()
                                                                    .items_center()
                                                                    .text_size(sp(9.5))
                                                                    .text_color(muted)
                                                                    .child(if project.hidden {
                                                                        tr("Unhide")
                                                                    } else {
                                                                        tr("Hide")
                                                                    })
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _, cx| {
                                                                            cx.stop_propagation();
                                                                            this.toggle_project_hidden(
                                                                                &proj_hide_id,
                                                                                cx,
                                                                            );
                                                                        },
                                                                    )),
                                                            ),
                                                    ),
                                            )
                                        })
                                        .when(!project.sub_repos.is_empty(), |col| {
                                            col.child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap_0p5()
                                                    .children(project.sub_repos.iter().enumerate().map(
                                                        |(r_idx, repo)| {
                                                            let r_path = repo.path.clone();
                                                            let r_name = repo.name.clone();
                                                            let label = match &repo.group {
                                                                Some(g) => format!("{g}/{}", repo.name),
                                                                None => repo.name.clone(),
                                                            };
                                                            div()
                                                                .id(SharedString::from(format!(
                                                                    "proj-repo-{p_idx}-{r_idx}"
                                                                )))
                                                                .px_2()
                                                                .py_0p5()
                                                                .rounded_sm()
                                                                .cursor_pointer()
                                                                .hover(|s| s.bg(fg.opacity(0.08)))
                                                                .flex()
                                                                .items_center()
                                                                .justify_between()
                                                                .gap_1()
                                                                .on_click(cx.listener(
                                                                    move |this, _, window, cx| {
                                                                        this.open_project_tab(
                                                                            &r_path,
                                                                            &r_name,
                                                                            false,
                                                                            None,
                                                                            window,
                                                                            cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .child(
                                                                    div()
                                                                        .text_size(sp(10.5))
                                                                        .text_color(muted)
                                                                        .truncate()
                                                                        .child(label),
                                                                )
                                                                .when_some(
                                                                    repo.git_branch.as_ref(),
                                                                    |row, br| {
                                                                        row.child(
                                                                            div()
                                                                                .px_1()
                                                                                .rounded_sm()
                                                                                .bg(fg.opacity(0.06))
                                                                                .text_size(sp(9.5))
                                                                                .text_color(muted)
                                                                                .child(br.clone()),
                                                                        )
                                                                    },
                                                                )
                                                        },
                                                    )),
                                            )
                                        })
                                        .children({
                                            let mut rows: Vec<AnyElement> = Vec::new();
                                            for t in ungrouped_tabs {
                                                rows.push(
                                                    self.render_sidebar_live_tab(
                                                        t,
                                                        active_tab_id,
                                                        fg,
                                                        muted,
                                                        accent,
                                                        cx,
                                                    )
                                                    .into_any_element(),
                                                );
                                            }
                                            for (s_idx, rec) in ungrouped_dormant.into_iter().enumerate() {
                                                rows.push(
                                                    self.render_sidebar_dormant_row(
                                                        rec,
                                                        format!("dormant-{p_idx}-{s_idx}"),
                                                        fg,
                                                        muted,
                                                        cx,
                                                    )
                                                    .into_any_element(),
                                                );
                                            }
                                            rows
                                        })
                                        .children({
                                            let mut bucket_els: Vec<AnyElement> = Vec::new();
                                            for (t_idx, bucket) in subtopic_buckets.into_iter().enumerate() {
                                                let topic = bucket.topic.clone();
                                                let topic_toggle = subtopic_key(&project.id, &topic);
                                                let topic_toggle_click = topic_toggle.clone();
                                                let collapsed = self
                                                    .projects_sidebar
                                                    .collapsed_subtopics
                                                    .contains(&topic_toggle);
                                                let p_path = project.path.clone();
                                                let p_name = project.name.clone();
                                                let topic_plus = topic.clone();

                                                let mut child_rows: Vec<AnyElement> = Vec::new();
                                                if !collapsed {
                                                    for t in bucket.tabs {
                                                        child_rows.push(
                                                            self.render_sidebar_live_tab(
                                                                t,
                                                                active_tab_id,
                                                                fg,
                                                                muted,
                                                                accent,
                                                                cx,
                                                            )
                                                            .into_any_element(),
                                                        );
                                                    }
                                                    for (s_idx, rec) in bucket.dormant.into_iter().enumerate() {
                                                        child_rows.push(
                                                            self.render_sidebar_dormant_row(
                                                                rec,
                                                                format!(
                                                                    "subdorm-{p_idx}-{t_idx}-{s_idx}"
                                                                ),
                                                                fg,
                                                                muted,
                                                                cx,
                                                            )
                                                            .into_any_element(),
                                                        );
                                                    }
                                                }

                                                bucket_els.push(
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "subtopic-grp-{p_idx}-{t_idx}"
                                                        )))
                                                        .flex()
                                                        .flex_col()
                                                        .gap_0p5()
                                                        .child(
                                                            div()
                                                                .id(SharedString::from(format!(
                                                                    "subtopic-hdr-{p_idx}-{t_idx}"
                                                                )))
                                                                .px_1p5()
                                                                .py_0p5()
                                                                .rounded_sm()
                                                                .cursor_pointer()
                                                                .hover(|s| s.bg(fg.opacity(0.06)))
                                                                .flex()
                                                                .items_center()
                                                                .justify_between()
                                                                .gap_1()
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        if !this
                                                                            .projects_sidebar
                                                                            .collapsed_subtopics
                                                                            .remove(
                                                                                &topic_toggle_click,
                                                                            )
                                                                        {
                                                                            this.projects_sidebar
                                                                                .collapsed_subtopics
                                                                                .insert(
                                                                                    topic_toggle_click
                                                                                        .clone(),
                                                                                );
                                                                        }
                                                                        cx.notify();
                                                                    },
                                                                ))
                                                                .child(
                                                                    div()
                                                                        .flex()
                                                                        .items_center()
                                                                        .gap_1()
                                                                        .min_w_0()
                                                                        .child(
                                                                            svg()
                                                                                .path(if collapsed {
                                                                                    "icons/chevron-right.svg"
                                                                                } else {
                                                                                    "icons/down.svg"
                                                                                })
                                                                                .size(sp(9.0))
                                                                                .text_color(muted),
                                                                        )
                                                                        .child(
                                                                            div()
                                                                                .text_size(sp(10.5))
                                                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                                                .text_color(muted)
                                                                                .truncate()
                                                                                .child(topic),
                                                                        ),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .id(SharedString::from(format!(
                                                                            "subtopic-plus-{p_idx}-{t_idx}"
                                                                        )))
                                                                        .w(sp(16.0))
                                                                        .h(sp(16.0))
                                                                        .rounded_sm()
                                                                        .hover(|s| {
                                                                            s.bg(accent.opacity(0.22))
                                                                        })
                                                                        .flex()
                                                                        .items_center()
                                                                        .justify_center()
                                                                        .child(
                                                                            svg()
                                                                                .path("icons/tab-new.svg")
                                                                                .size(sp(10.0))
                                                                                .text_color(accent),
                                                                        )
                                                                        .on_click(cx.listener(
                                                                            move |this,
                                                                                  _,
                                                                                  window,
                                                                                  cx| {
                                                                                cx.stop_propagation();
                                                                                this.open_project_tab(
                                                                                    &p_path,
                                                                                    &p_name,
                                                                                    true,
                                                                                    Some(topic_plus.clone()),
                                                                                    window,
                                                                                    cx,
                                                                                );
                                                                            },
                                                                        )),
                                                                ),
                                                        )
                                                        .when(!collapsed, |grp| {
                                                            grp.child(
                                                                div()
                                                                    .pl_2()
                                                                    .flex()
                                                                    .flex_col()
                                                                    .gap_0p5()
                                                                    .children(child_rows),
                                                            )
                                                        })
                                                        .into_any_element(),
                                                );
                                            }
                                            bucket_els
                                        }),
                                )
                            })
                    }))
                    .when(!other_tabs.is_empty(), |d| {
                        let other_rows: Vec<AnyElement> = other_tabs
                            .into_iter()
                            .map(|t| {
                                self.render_sidebar_live_tab(
                                    t,
                                    active_tab_id,
                                    fg,
                                    muted,
                                    accent,
                                    cx,
                                )
                                .into_any_element()
                            })
                            .collect();
                        d.child(
                            div()
                                .pt_2()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .px_2()
                                        .text_size(sp(10.5))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(muted)
                                        .child(tr("Other Tabs")),
                                )
                                .children(other_rows),
                        )
                    }),
            )
            .child(
                div()
                    .id("projects-sidebar-resize")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(gpui::px(-2.0))
                    .w(gpui::px(5.0))
                    .cursor(CursorStyle::ResizeLeftRight)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.projects_sidebar.resize_drag =
                                Some((f32::from(event.position.x), this.projects_sidebar.width));
                        }),
                    ),
            )
    }

    fn render_sidebar_live_tab(
        &self,
        t: &LiveTabInfo,
        active_tab_id: Option<u64>,
        fg: gpui::Hsla,
        muted: gpui::Hsla,
        accent: gpui::Hsla,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tab_idx = t.idx;
        let tab_id = t.id;
        let rec_id = t.ai_session_record_id.clone();
        let cur_subtopic = t.subtopic.clone();
        let is_active = active_tab_id == Some(t.id);

        div()
            .id(("sidebar-tab", t.id))
            .px_2()
            .py_1()
            .rounded_sm()
            .cursor_pointer()
            .bg(if is_active {
                accent.opacity(0.18)
            } else {
                gpui::transparent_black()
            })
            .hover(|s| s.bg(fg.opacity(0.08)))
            .flex()
            .items_center()
            .gap_1p5()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.view_mode = ViewMode::Terminal;
                this.select_tab(tab_idx, window, cx);
            }))
            .when_some(t.dot_col, |row, col| {
                row.child(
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
                    .flex_1()
                    .min_w_0()
                    .text_size(sp(11.0))
                    .font_weight(if is_active {
                        gpui::FontWeight::SEMIBOLD
                    } else {
                        gpui::FontWeight::NORMAL
                    })
                    .text_color(if is_active { fg } else { muted })
                    .truncate()
                    .child(t.title.clone()),
            )
            .child(
                div()
                    .id(("sidebar-tab-topic", tab_id))
                    .px_1()
                    .rounded_sm()
                    .hover(|s| s.bg(fg.opacity(0.14)))
                    .text_size(sp(9.5))
                    .text_color(muted)
                    .child("#")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_subtopic_modal(
                            Some(tab_id),
                            rec_id.clone(),
                            cur_subtopic.clone(),
                            window,
                            cx,
                        );
                    })),
            )
    }

    fn render_sidebar_dormant_row(
        &self,
        rec: &AiSessionRecord,
        row_id: String,
        fg: gpui::Hsla,
        muted: gpui::Hsla,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let sid_resume = rec.id.clone();
        let sid_fork = rec.id.clone();
        let sid_topic = rec.id.clone();
        let cur_subtopic = rec.subtopic.clone();
        let can_fork = supports_fork(rec.agent_profile);

        div()
            .id(SharedString::from(row_id.clone()))
            .px_2()
            .py_1()
            .rounded_sm()
            .cursor_pointer()
            .hover(|s| s.bg(fg.opacity(0.08)))
            .flex()
            .items_center()
            .gap_1()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.resume_ai_session(sid_resume.clone(), false, window, cx);
            }))
            .child(
                svg()
                    .path("icons/play.svg")
                    .size(sp(9.0))
                    .flex_shrink_0()
                    .text_color(muted),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(sp(11.0))
                    .text_color(muted)
                    .truncate()
                    .child(rec.display_title().to_string()),
            )
            .child(
                div()
                    .id(SharedString::from(format!("{row_id}-topic")))
                    .px_1()
                    .rounded_sm()
                    .hover(|s| s.bg(fg.opacity(0.14)))
                    .text_size(sp(9.5))
                    .text_color(muted)
                    .child("#")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_subtopic_modal(
                            None,
                            Some(sid_topic.clone()),
                            cur_subtopic.clone(),
                            window,
                            cx,
                        );
                    })),
            )
            .when(can_fork, |row| {
                row.child(
                    div()
                        .id(SharedString::from(format!("{row_id}-fork")))
                        .w(sp(18.0))
                        .h(sp(18.0))
                        .rounded_sm()
                        .hover(|s| s.bg(fg.opacity(0.14)))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            svg()
                                .path("icons/fork.svg")
                                .size(sp(10.0))
                                .text_color(muted),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.resume_ai_session(sid_fork.clone(), true, window, cx);
                        })),
                )
            })
    }
}
