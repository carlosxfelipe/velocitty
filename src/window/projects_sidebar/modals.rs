use std::path::PathBuf;

use gpui::{ClipboardItem, Context, Entity, MouseButton, Window, div, prelude::*, svg};

use crate::ai::projects::{
    CreateProjectRequest, ProjectDocKind, create_project, scaffold_or_read_doc_file,
    validate_project_name,
};
use crate::ai::sessions::normalize_subtopic;
use crate::app_state::{AppState, notify_all_windows_ai_sessions, sp};
use crate::i18n::tr;
use crate::text_input::TextInput;

use super::super::TermWindow;
use super::apply_sidebar_input_scheme;

pub(super) struct NewProjectModalState {
    pub(super) root_index: usize,
    pub(super) name_input: Entity<TextInput>,
    pub(super) name: String,
    pub(super) init_git: bool,
    pub(super) create_agents_md: bool,
    pub(super) create_context_md: bool,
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
        let scheme = &self.scheme;
        let weak = cx.weak_entity();
        let name_input = cx.new(|cx| {
            let mut input = TextInput::new(tr("my-project"), cx);
            apply_sidebar_input_scheme(&mut input, scheme);
            input
                .on_change({
                    let weak = weak.clone();
                    move |text, _, cx| {
                        let text = text.to_string();
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(modal) = &mut this.projects_sidebar.new_project_modal {
                                modal.name = text;
                                modal.error = None;
                                cx.notify();
                            }
                        });
                    }
                })
                .on_submit({
                    let weak = weak.clone();
                    move |_, _, window, cx| {
                        let weak = weak.clone();
                        cx.defer(move |cx| {
                            let _ = weak.update(cx, |this, cx| {
                                let _ = cx;
                                let _ = window;
                                this.submit_new_project_in_active_window(cx);
                            });
                        });
                    }
                })
                .on_escape({
                    let weak = weak.clone();
                    move |window, cx| {
                        let _ = weak.update(cx, |this, cx| {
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
            name_input,
            name: String::new(),
            init_git: true,
            create_agents_md: true,
            create_context_md: false,
            error: None,
        });
        focus.focus(window, cx);
        cx.notify();
    }

    fn submit_new_project_in_active_window(&mut self, cx: &mut Context<Self>) {
        let roots = cx.global::<AppState>().effective_workspace_roots();
        let Some(modal) = self.projects_sidebar.new_project_modal.as_ref() else {
            return;
        };
        let Some(raw_root) = roots.get(modal.root_index) else {
            if let Some(modal) = &mut self.projects_sidebar.new_project_modal {
                modal.error = Some(tr("No workspace folder configured.").to_string());
            }
            cx.notify();
            return;
        };
        let root_path = crate::ai::projects::expand_tilde(raw_root);
        let req = CreateProjectRequest {
            root_path: root_path.clone(),
            name: modal.name.clone(),
            init_git: modal.init_git,
            create_agents_md: modal.create_agents_md,
            create_context_md: modal.create_context_md,
        };
        if let Err(err) = validate_project_name(&root_path, &req.name) {
            if let Some(modal) = &mut self.projects_sidebar.new_project_modal {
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
            let root_label = roots
                .get(modal.root_index)
                .cloned()
                .unwrap_or_else(|| tr("No workspace folder").to_string());
            let total_roots = roots.len().max(1);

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
                            .w(sp(380.0))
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
                                            .id("new-proj-root-cycle")
                                            .px_2p5()
                                            .py_1p5()
                                            .rounded_md()
                                            .bg(tb)
                                            .border_1()
                                            .border_color(border)
                                            .cursor_pointer()
                                            .text_xs()
                                            .text_color(fg)
                                            .truncate()
                                            .child(root_label)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(m) =
                                                    &mut this.projects_sidebar.new_project_modal
                                                {
                                                    m.root_index = (m.root_index + 1) % total_roots;
                                                    cx.notify();
                                                }
                                            })),
                                    ),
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
                                    .gap_2()
                                    .child(modal_flag_chip(
                                        "np-git",
                                        "git init",
                                        modal.init_git,
                                        fg,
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
                                    .child(modal_flag_chip(
                                        "np-agents",
                                        "AGENTS.md",
                                        modal.create_agents_md,
                                        fg,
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
                                    .child(modal_flag_chip(
                                        "np-ctx",
                                        "CONTEXT.md",
                                        modal.create_context_md,
                                        fg,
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
                                    .flex()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("np-cancel")
                                            .px_3()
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
                                            .px_3()
                                            .py_1p5()
                                            .rounded_md()
                                            .cursor_pointer()
                                            .bg(accent)
                                            .hover(|s| s.bg(accent.opacity(0.88)))
                                            .text_xs()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(accent_fg)
                                            .child(tr("Create"))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.submit_new_project_in_active_window(cx);
                                                if this.projects_sidebar.new_project_modal.is_none()
                                                {
                                                    this.focus_active_terminal(window, cx);
                                                }
                                            })),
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

fn modal_flag_chip(
    id: &'static str,
    label: &'static str,
    active: bool,
    fg: gpui::Hsla,
    accent: gpui::Hsla,
    accent_fg: gpui::Hsla,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px_2p5()
        .py_1()
        .rounded_full()
        .cursor_pointer()
        .bg(if active { accent } else { fg.opacity(0.08) })
        .text_xs()
        .text_color(if active { accent_fg } else { fg })
        .child(label)
        .on_click(on_click)
}
