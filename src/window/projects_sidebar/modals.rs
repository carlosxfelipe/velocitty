use std::path::PathBuf;

use gpui::{ClipboardItem, Context, Entity, MouseButton, Window, div, prelude::*, svg};

use crate::ai::projects::{
    CreateProjectRequest, MAX_PROJECT_NAME_LEN, ProjectDocKind, create_project, expand_tilde,
    scaffold_or_read_doc_file, validate_project_name,
};
use crate::ai::sessions::normalize_subtopic;
use crate::app_state::{AppState, notify_all_windows_ai_sessions, sp};
use crate::i18n::tr;
use crate::text_input::TextInput;

use super::super::TermWindow;
use super::apply_sidebar_input_scheme;

/// Evaluates New Project form validity; leaves empty names quiet until typed or submitted.
fn evaluate_project_form(
    roots: &[String],
    root_index: usize,
    name: &str,
) -> (bool, Option<String>) {
    let Some(raw_root) = roots.get(root_index) else {
        return (
            false,
            Some(tr("No workspace folder configured.").to_string()),
        );
    };
    if name.trim().is_empty() {
        return (false, None);
    }
    let root_path = expand_tilde(raw_root);
    match validate_project_name(&root_path, name) {
        Ok(_) => (true, None),
        Err(err) => (false, Some(err)),
    }
}

pub(super) struct NewProjectModalState {
    pub(super) root_index: usize,
    pub(super) root_picker_open: bool,
    pub(super) name_input: Entity<TextInput>,
    pub(super) name: String,
    pub(super) init_git: bool,
    pub(super) create_agents_md: bool,
    pub(super) create_context_md: bool,
    pub(super) can_create: bool,
    pub(super) error: Option<String>,
}

pub(super) struct DocViewerState {
    pub(super) project_path: PathBuf,
    pub(super) project_name: String,
    pub(super) kind: ProjectDocKind,
    pub(super) file_path: PathBuf,
    pub(super) content: String,
    pub(super) exists: bool,
}

pub(super) struct SubtopicModalState {
    pub(super) tab_id: Option<u64>,
    pub(super) session_id: Option<String>,
    pub(super) input: Entity<TextInput>,
    pub(super) text: String,
}

impl TermWindow {
    pub(super) fn open_new_project_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_main_menu(cx);
        self.customize = None;
        self.projects_sidebar.close_modals();

        let roots = cx.global::<AppState>().effective_workspace_roots();
        let (can_create, initial_error) = evaluate_project_form(&roots, 0, "");
        let scheme = &self.scheme;
        let weak = cx.weak_entity();
        let name_input = cx.new(|cx| {
            let mut input = TextInput::new(tr("my-project"), cx).with_max_len(MAX_PROJECT_NAME_LEN);
            apply_sidebar_input_scheme(&mut input, scheme);
            input
                .on_change({
                    let weak = weak.clone();
                    move |text, _, cx| {
                        let text = text.to_string();
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(modal) = &mut this.projects_sidebar.new_project_modal {
                                modal.name = text;
                            }
                            this.sync_new_project_validation(cx);
                            cx.notify();
                        });
                    }
                })
                .on_submit({
                    let weak = weak.clone();
                    move |_, _, window, cx| {
                        let weak = weak.clone();
                        let wh = window.window_handle();
                        cx.defer(move |cx| {
                            let _ = wh.update(cx, |_, window, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.submit_new_project_in_active_window(cx);
                                    if this.projects_sidebar.new_project_modal.is_none() {
                                        this.focus_active_terminal(window, cx);
                                    }
                                });
                            });
                        });
                    }
                })
                .on_escape({
                    let weak = weak.clone();
                    move |window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(modal) = &mut this.projects_sidebar.new_project_modal
                                && modal.root_picker_open
                            {
                                modal.root_picker_open = false;
                                cx.notify();
                                return;
                            }
                            this.projects_sidebar.new_project_modal = None;
                            this.focus_active_terminal(window, cx);
                            cx.notify();
                        });
                    }
                })
        });
        let focus = name_input.read(cx).focus_handle.clone();
        self.projects_sidebar.new_project_modal = Some(NewProjectModalState {
            root_index: 0,
            root_picker_open: false,
            name_input,
            name: String::new(),
            init_git: true,
            create_agents_md: true,
            create_context_md: false,
            can_create,
            error: initial_error,
        });
        focus.focus(window, cx);
        cx.notify();
    }

    fn sync_new_project_validation(&mut self, cx: &mut Context<Self>) {
        let roots = cx.global::<AppState>().effective_workspace_roots();
        if let Some(modal) = &mut self.projects_sidebar.new_project_modal {
            let (can_create, error) = evaluate_project_form(&roots, modal.root_index, &modal.name);
            modal.can_create = can_create;
            modal.error = error;
        }
    }

    fn submit_new_project_in_active_window(&mut self, cx: &mut Context<Self>) {
        let roots = cx.global::<AppState>().effective_workspace_roots();
        let Some(modal) = self.projects_sidebar.new_project_modal.as_ref() else {
            return;
        };
        let Some(raw_root) = roots.get(modal.root_index) else {
            if let Some(modal) = &mut self.projects_sidebar.new_project_modal {
                modal.can_create = false;
                modal.error = Some(tr("No workspace folder configured.").to_string());
            }
            cx.notify();
            return;
        };
        let root_path = expand_tilde(raw_root);
        let req = CreateProjectRequest {
            root_path: root_path.clone(),
            name: modal.name.clone(),
            init_git: modal.init_git,
            create_agents_md: modal.create_agents_md,
            create_context_md: modal.create_context_md,
        };
        if let Err(err) = validate_project_name(&root_path, &req.name) {
            if let Some(modal) = &mut self.projects_sidebar.new_project_modal {
                modal.can_create = false;
                modal.error = Some(err);
            }
            cx.notify();
            return;
        }
        match create_project(&req) {
            Ok(created_path) => {
                let id = created_path.to_string_lossy().into_owned();
                self.projects_sidebar.new_project_modal = None;
                self.projects_sidebar.selected_project_id = Some(id);
                self.start_projects_scan(cx);
            }
            Err(err) => {
                if let Some(modal) = &mut self.projects_sidebar.new_project_modal {
                    modal.error = Some(err);
                }
                cx.notify();
            }
        }
    }

    pub(super) fn open_doc_viewer(
        &mut self,
        project_path: PathBuf,
        project_name: String,
        kind: ProjectDocKind,
        create_if_missing: bool,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_main_menu(cx);
        self.customize = None;
        self.projects_sidebar.close_modals();
        if let Ok((file_path, content)) =
            scaffold_or_read_doc_file(&project_path, &project_name, kind, create_if_missing)
        {
            let exists = file_path.is_file();
            self.projects_sidebar.doc_viewer = Some(DocViewerState {
                project_path,
                project_name,
                kind,
                file_path,
                content,
                exists,
            });
            if create_if_missing {
                self.start_projects_scan(cx);
            }
            cx.notify();
        }
    }

    pub(super) fn open_subtopic_modal(
        &mut self,
        tab_id: Option<u64>,
        session_id: Option<String>,
        current: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_main_menu(cx);
        self.customize = None;
        self.projects_sidebar.close_modals();
        let scheme = &self.scheme;
        let weak = cx.weak_entity();
        let initial = current.unwrap_or_default();
        let input = cx.new(|cx| {
            let mut inp =
                TextInput::new(tr("e.g. Auth, API, Refactor…"), cx).with_text(initial.clone());
            apply_sidebar_input_scheme(&mut inp, scheme);
            inp.on_change({
                let weak = weak.clone();
                move |text, _, cx| {
                    let text = text.to_string();
                    let _ = weak.update(cx, |this, _| {
                        if let Some(m) = &mut this.projects_sidebar.subtopic_modal {
                            m.text = text;
                        }
                    });
                }
            })
            .on_submit({
                let weak = weak.clone();
                move |_, _, window, cx| {
                    let weak = weak.clone();
                    let wh = window.window_handle();
                    cx.defer(move |cx| {
                        let _ = wh.update(cx, |_, window, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.apply_subtopic_modal(cx);
                                this.focus_active_terminal(window, cx);
                            });
                        });
                    });
                }
            })
            .on_escape({
                let weak = weak.clone();
                move |window, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.projects_sidebar.subtopic_modal = None;
                        this.focus_active_terminal(window, cx);
                        cx.notify();
                    });
                }
            })
        });
        let focus = input.read(cx).focus_handle.clone();
        self.projects_sidebar.subtopic_modal = Some(SubtopicModalState {
            tab_id,
            session_id,
            input,
            text: initial,
        });
        focus.focus(window, cx);
        cx.notify();
    }

    fn apply_subtopic_modal(&mut self, cx: &mut Context<Self>) {
        let Some(modal) = self.projects_sidebar.subtopic_modal.take() else {
            return;
        };
        let normalized = normalize_subtopic(Some(&modal.text));
        let mut session_id = modal.session_id;
        if let Some(tid) = modal.tab_id
            && let Some(tab) = self
                .tabs
                .iter()
                .flat_map(|t| self.all_panes_for_tab(t, cx))
                .find(|t| t.read(cx).id == tid)
        {
            session_id = tab.update(cx, |t, _| {
                t.subtopic = normalized.clone();
                t.ai_session_record_id.clone()
            });
            self.sync_entity_to_ai_sessions(&tab, cx);
        }
        if let Some(sid) = session_id {
            let store = &mut cx.global_mut::<AppState>().ai_sessions;
            if let Some(mut rec) = store.get(&sid).cloned() {
                rec.subtopic = normalized;
                store.upsert(rec);
                notify_all_windows_ai_sessions(cx);
            }
        }
        cx.notify();
    }

    pub(in crate::window) fn render_projects_overlays(
        &self,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let mut out = Vec::new();
        let card_bg = self.scheme.background.to_hsla();
        let tb = self.scheme.titlebar.to_hsla();
        let fg = self.scheme.foreground.to_hsla();
        let muted = fg.opacity(0.58);
        let border = fg.opacity(0.16);
        let accent = self.scheme.remote.to_hsla();
        let accent_fg = self.scheme.remote_text.to_hsla();

        if let Some(modal) = &self.projects_sidebar.new_project_modal {
            let roots = cx.global::<AppState>().effective_workspace_roots();
            let has_roots = !roots.is_empty();
            let can_create = modal.can_create && has_roots;
            let multiple_roots = roots.len() > 1;
            let root_label = roots
                .get(modal.root_index)
                .cloned()
                .unwrap_or_else(|| tr("No workspace folder").to_string());

            out.push(
                div()
                    .id("new-project-overlay")
                    .absolute()
                    .inset_0()
                    .bg(gpui::black().opacity(0.45))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.projects_sidebar.new_project_modal = None;
                            this.focus_active_terminal(window, cx);
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("new-project-card")
                            .w(sp(420.0))
                            .p_5()
                            .rounded_xl()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .shadow_lg()
                            .flex()
                            .flex_col()
                            .gap_3p5()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(m) = &mut this.projects_sidebar.new_project_modal
                                        && m.root_picker_open
                                    {
                                        m.root_picker_open = false;
                                        cx.notify();
                                    }
                                }),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(fg)
                                    .child(tr("New Project")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(tr("Workspace Folder")),
                                    )
                                    .child(
                                        div()
                                            .id("new-proj-root-select")
                                            .px_2p5()
                                            .py_1p5()
                                            .rounded_md()
                                            .bg(tb)
                                            .border_1()
                                            .border_color(if modal.root_picker_open {
                                                accent
                                            } else {
                                                border
                                            })
                                            .when(multiple_roots, |d| {
                                                d.cursor_pointer()
                                                    .hover(|s| s.bg(fg.opacity(0.06)))
                                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                        cx.stop_propagation();
                                                    })
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        if let Some(m) = &mut this
                                                            .projects_sidebar
                                                            .new_project_modal
                                                        {
                                                            m.root_picker_open =
                                                                !m.root_picker_open;
                                                            cx.notify();
                                                        }
                                                    }))
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_xs()
                                                    .text_color(if has_roots { fg } else { muted })
                                                    .truncate()
                                                    .child(root_label),
                                            )
                                            .when(multiple_roots, |d| {
                                                d.child(
                                                    svg()
                                                        .path(if modal.root_picker_open {
                                                            "icons/up.svg"
                                                        } else {
                                                            "icons/down.svg"
                                                        })
                                                        .size(sp(11.0))
                                                        .flex_shrink_0()
                                                        .text_color(muted),
                                                )
                                            }),
                                    )
                                    .when(modal.root_picker_open && multiple_roots, |d| {
                                        d.child(
                                            div()
                                                .id("new-proj-root-list")
                                                .mt_1()
                                                .max_h(sp(150.0))
                                                .overflow_y_scroll()
                                                .p_1()
                                                .rounded_md()
                                                .bg(tb)
                                                .border_1()
                                                .border_color(border)
                                                .shadow_md()
                                                .flex()
                                                .flex_col()
                                                .gap_0p5()
                                                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                                    cx.stop_propagation();
                                                })
                                                .children(roots.iter().enumerate().map(
                                                    |(idx, root)| {
                                                        let selected = idx == modal.root_index;
                                                        div()
                                                            .id(("np-root-opt", idx))
                                                            .px_2()
                                                            .py_1()
                                                            .rounded_sm()
                                                            .cursor_pointer()
                                                            .bg(if selected {
                                                                accent.opacity(0.18)
                                                            } else {
                                                                gpui::transparent_black()
                                                            })
                                                            .hover(|s| s.bg(fg.opacity(0.08)))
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
                                                                    .child(root.clone()),
                                                            )
                                                            .when(selected, |row| {
                                                                row.child(
                                                                    svg()
                                                                        .path("icons/check.svg")
                                                                        .size(sp(11.0))
                                                                        .flex_shrink_0()
                                                                        .text_color(accent),
                                                                )
                                                            })
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    if let Some(m) = &mut this
                                                                        .projects_sidebar
                                                                        .new_project_modal
                                                                    {
                                                                        m.root_index = idx;
                                                                        m.root_picker_open = false;
                                                                    }
                                                                    this.sync_new_project_validation(
                                                                        cx,
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            ))
                                                    },
                                                )),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div().text_xs().text_color(muted).child(tr("Folder Name")),
                                    )
                                    .child(modal.name_input.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_4()
                                    .child(modal_checkbox(
                                        "np-git",
                                        "git init",
                                        modal.init_git,
                                        fg,
                                        tb,
                                        border,
                                        accent,
                                        accent_fg,
                                        cx.listener(|this, _, _, cx| {
                                            if let Some(m) =
                                                &mut this.projects_sidebar.new_project_modal
                                            {
                                                m.init_git = !m.init_git;
                                                cx.notify();
                                            }
                                        }),
                                    ))
                                    .child(modal_checkbox(
                                        "np-agents",
                                        "AGENTS.md",
                                        modal.create_agents_md,
                                        fg,
                                        tb,
                                        border,
                                        accent,
                                        accent_fg,
                                        cx.listener(|this, _, _, cx| {
                                            if let Some(m) =
                                                &mut this.projects_sidebar.new_project_modal
                                            {
                                                m.create_agents_md = !m.create_agents_md;
                                                cx.notify();
                                            }
                                        }),
                                    ))
                                    .child(modal_checkbox(
                                        "np-ctx",
                                        "CONTEXT.md",
                                        modal.create_context_md,
                                        fg,
                                        tb,
                                        border,
                                        accent,
                                        accent_fg,
                                        cx.listener(|this, _, _, cx| {
                                            if let Some(m) =
                                                &mut this.projects_sidebar.new_project_modal
                                            {
                                                m.create_context_md = !m.create_context_md;
                                                cx.notify();
                                            }
                                        }),
                                    )),
                            )
                            .when_some(modal.error.as_ref(), |d, err| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(gpui::rgb(0xe05252))
                                        .child(err.clone()),
                                )
                            })
                            .child(
                                div()
                                    .pt_1()
                                    .flex()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("np-cancel")
                                            .px_3p5()
                                            .py_1p5()
                                            .rounded_md()
                                            .cursor_pointer()
                                            .bg(fg.opacity(0.08))
                                            .hover(|s| s.bg(fg.opacity(0.16)))
                                            .text_xs()
                                            .text_color(fg)
                                            .child(tr("Cancel"))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.projects_sidebar.new_project_modal = None;
                                                this.focus_active_terminal(window, cx);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        div()
                                            .id("np-create")
                                            .px_3p5()
                                            .py_1p5()
                                            .rounded_md()
                                            .bg(if can_create {
                                                accent
                                            } else {
                                                accent.opacity(0.45)
                                            })
                                            .when(can_create, |d| {
                                                d.cursor_pointer()
                                                    .hover(|s| s.bg(accent.opacity(0.88)))
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.submit_new_project_in_active_window(
                                                            cx,
                                                        );
                                                        if this
                                                            .projects_sidebar
                                                            .new_project_modal
                                                            .is_none()
                                                        {
                                                            this.focus_active_terminal(window, cx);
                                                        }
                                                    }))
                                            })
                                            .text_xs()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(accent_fg)
                                            .child(tr("Create")),
                                    ),
                            ),
                    )
                    .into_any_element(),
            );
        }

        if let Some(doc) = &self.projects_sidebar.doc_viewer {
            let p_path = doc.project_path.clone();
            let p_name = doc.project_name.clone();
            let kind = doc.kind;
            let file_path = doc.file_path.clone();
            let copy_content = doc.content.clone();
            let body_text = if doc.exists {
                doc.content.clone()
            } else {
                format!("{} — {}", kind.filename(), tr("File not found yet"))
            };

            out.push(
                div()
                    .id("doc-viewer-overlay")
                    .absolute()
                    .inset_0()
                    .bg(gpui::black().opacity(0.45))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.projects_sidebar.doc_viewer = None;
                            this.focus_active_terminal(window, cx);
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("doc-viewer-card")
                            .w(sp(560.0))
                            .max_h(sp(460.0))
                            .p_4()
                            .rounded_lg()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .shadow_lg()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div().flex().items_center().gap_2().child(
                                            div()
                                                .text_sm()
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(fg)
                                                .child(format!(
                                                    "{} · {}",
                                                    doc.project_name,
                                                    doc.kind.filename()
                                                )),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .id("doc-close")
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
                                                    .size(sp(12.0))
                                                    .text_color(fg),
                                            )
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.projects_sidebar.doc_viewer = None;
                                                this.focus_active_terminal(window, cx);
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .id("doc-viewer-scroll")
                                    .flex_1()
                                    .min_h(sp(180.0))
                                    .overflow_y_scroll()
                                    .p_3()
                                    .rounded_md()
                                    .bg(tb)
                                    .border_1()
                                    .border_color(border)
                                    .text_xs()
                                    .text_color(if doc.exists { fg } else { muted })
                                    .child(body_text),
                            )
                            .child(
                                div().flex().justify_between().items_center().gap_2().child(
                                    div()
                                        .flex()
                                        .gap_2()
                                        .when(!doc.exists, |row| {
                                            let p_path = p_path.clone();
                                            let p_name = p_name.clone();
                                            row.child(
                                                div()
                                                    .id("doc-scaffold")
                                                    .px_3()
                                                    .py_1p5()
                                                    .rounded_md()
                                                    .cursor_pointer()
                                                    .bg(accent)
                                                    .hover(|s| s.bg(accent.opacity(0.88)))
                                                    .text_xs()
                                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                                    .text_color(accent_fg)
                                                    .child(tr("Create from Template"))
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.open_doc_viewer(
                                                                p_path.clone(),
                                                                p_name.clone(),
                                                                kind,
                                                                true,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                        })
                                        .when(doc.exists, |row| {
                                            let open_path = file_path.clone();
                                            let reload_path = p_path.clone();
                                            let reload_name = p_name.clone();
                                            row.child(
                                                div()
                                                    .id("doc-copy")
                                                    .px_3()
                                                    .py_1p5()
                                                    .rounded_md()
                                                    .cursor_pointer()
                                                    .bg(fg.opacity(0.08))
                                                    .hover(|s| s.bg(fg.opacity(0.16)))
                                                    .text_xs()
                                                    .text_color(fg)
                                                    .child(tr("Copy"))
                                                    .on_click(cx.listener(move |_, _, _, cx| {
                                                        cx.write_to_clipboard(
                                                            ClipboardItem::new_string(
                                                                copy_content.clone(),
                                                            ),
                                                        );
                                                    })),
                                            )
                                            .child(
                                                div()
                                                    .id("doc-open-ext")
                                                    .px_3()
                                                    .py_1p5()
                                                    .rounded_md()
                                                    .cursor_pointer()
                                                    .bg(fg.opacity(0.08))
                                                    .hover(|s| s.bg(fg.opacity(0.16)))
                                                    .text_xs()
                                                    .text_color(fg)
                                                    .child(tr("Open in Editor"))
                                                    .on_click(cx.listener(move |_, _, _, _| {
                                                        let _ = open::that_detached(&open_path);
                                                    })),
                                            )
                                            .child(
                                                div()
                                                    .id("doc-reload")
                                                    .px_3()
                                                    .py_1p5()
                                                    .rounded_md()
                                                    .cursor_pointer()
                                                    .bg(fg.opacity(0.08))
                                                    .hover(|s| s.bg(fg.opacity(0.16)))
                                                    .text_xs()
                                                    .text_color(fg)
                                                    .child(tr("Reload"))
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.open_doc_viewer(
                                                                reload_path.clone(),
                                                                reload_name.clone(),
                                                                kind,
                                                                false,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                        }),
                                ),
                            ),
                    )
                    .into_any_element(),
            );
        }

        if let Some(modal) = &self.projects_sidebar.subtopic_modal {
            out.push(
                div()
                    .id("subtopic-modal-overlay")
                    .absolute()
                    .inset_0()
                    .bg(gpui::black().opacity(0.45))
                    .flex()
                    .items_center()
                    .justify_center()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.projects_sidebar.subtopic_modal = None;
                            this.focus_active_terminal(window, cx);
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .id("subtopic-modal-card")
                            .w(sp(320.0))
                            .p_4()
                            .rounded_lg()
                            .bg(card_bg)
                            .border_1()
                            .border_color(border)
                            .shadow_lg()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(fg)
                                    .child(tr("Session Subtopic")),
                            )
                            .child(modal.input.clone())
                            .child(
                                div()
                                    .flex()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("subtopic-clear")
                                            .px_2p5()
                                            .py_1()
                                            .rounded_md()
                                            .cursor_pointer()
                                            .bg(fg.opacity(0.08))
                                            .hover(|s| s.bg(fg.opacity(0.16)))
                                            .text_xs()
                                            .text_color(fg)
                                            .child(tr("Clear"))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                if let Some(m) =
                                                    &mut this.projects_sidebar.subtopic_modal
                                                {
                                                    m.text.clear();
                                                }
                                                this.apply_subtopic_modal(cx);
                                                this.focus_active_terminal(window, cx);
                                            })),
                                    )
                                    .child(
                                        div()
                                            .id("subtopic-save")
                                            .px_3()
                                            .py_1()
                                            .rounded_md()
                                            .cursor_pointer()
                                            .bg(accent)
                                            .hover(|s| s.bg(accent.opacity(0.88)))
                                            .text_xs()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(accent_fg)
                                            .child(tr("Save"))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.apply_subtopic_modal(cx);
                                                this.focus_active_terminal(window, cx);
                                            })),
                                    ),
                            ),
                    )
                    .into_any_element(),
            );
        }

        out
    }
}

#[allow(clippy::too_many_arguments)]
fn modal_checkbox(
    id: &'static str,
    label: &'static str,
    checked: bool,
    fg: gpui::Hsla,
    box_bg: gpui::Hsla,
    border: gpui::Hsla,
    accent: gpui::Hsla,
    accent_fg: gpui::Hsla,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap_1p5()
        .on_click(on_click)
        .child(
            div()
                .w(sp(15.0))
                .h(sp(15.0))
                .rounded_sm()
                .border_1()
                .border_color(if checked { accent } else { border })
                .bg(if checked { accent } else { box_bg })
                .flex()
                .items_center()
                .justify_center()
                .when(checked, |d| {
                    d.child(
                        svg()
                            .path("icons/check.svg")
                            .size(sp(10.0))
                            .text_color(accent_fg),
                    )
                }),
        )
        .child(div().text_xs().text_color(fg).child(label))
}
