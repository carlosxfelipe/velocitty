use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, ClipboardItem, Context, CursorStyle, Entity, MouseButton, SharedString, Window,
    div, prelude::*, svg,
};

use crate::ai::projects::{
    CreateProjectRequest, DiscoveredProject, ProjectDocKind, ProjectOrderOp,
    apply_project_preferences, create_project, discover_projects, filter_projects,
    reorder_project_ids, resolve_cli_project, scaffold_or_read_doc_file, validate_project_name,
};
use crate::ai::sessions::{AiSessionRecord, normalize_subtopic, supports_fork};
use crate::app_state::{AppState, notify_all_windows_ai_sessions, open_ai_preferences_window, sp};
use crate::i18n::tr;
use crate::palette::{CustomColor, PaletteScheme};
use crate::terminal_view::AiTabLaunch;
use crate::text_input::TextInput;

use super::headerbar::activity_color;
use super::{TermWindow, ViewMode};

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

pub(super) struct ProjectsSidebarState {
    pub(super) open: bool,
    pub(super) width: f32,
    pub(super) projects: Vec<DiscoveredProject>,
    pub(super) selected_project_id: Option<String>,
    pub(super) collapsed_projects: HashSet<String>,
    pub(super) collapsed_subtopics: HashSet<String>,
    pub(super) show_hidden_projects: bool,
    pub(super) search_input: Entity<TextInput>,
    pub(super) search_query: String,
    pub(super) scan_generation: u64,
    pub(super) is_scanning: bool,
    pub(super) resize_drag: Option<(f32, f32)>,
    pub(super) cli_launch_applied: bool,
    pub(super) new_project_modal: Option<NewProjectModalState>,
    pub(super) doc_viewer: Option<DocViewerState>,
    pub(super) subtopic_modal: Option<SubtopicModalState>,
}

fn apply_sidebar_input_scheme(input: &mut TextInput, scheme: &PaletteScheme) {
    input.apply_colors(
        scheme.foreground.to_hsla(),
        scheme.background.to_hsla(),
        scheme.foreground.to_rgba(0.18),
        scheme.remote.to_hsla(),
    );
}

fn subtopic_key(project_id: &str, topic: &str) -> String {
    format!("{project_id}::{topic}")
}

impl ProjectsSidebarState {
    pub(super) fn new(scheme: &PaletteScheme, cx: &mut Context<TermWindow>) -> Self {
        let (open, width) = {
            let s = &cx.global::<AppState>().settings;
            (
                s.ai_enabled && s.ai_sidebar_enabled && s.ai_sidebar_open,
                s.ai_sidebar_width.clamp(200.0, 420.0),
            )
        };
        let weak = cx.weak_entity();
        let search_input = cx.new(|cx| {
            let mut input = TextInput::new(tr("Filter projects…"), cx);
            apply_sidebar_input_scheme(&mut input, scheme);
            input
                .on_change({
                    let weak = weak.clone();
                    move |text, _, cx| {
                        let text = text.to_string();
                        let _ = weak.update(cx, |this, cx| {
                            this.projects_sidebar.search_query = text;
                            cx.notify();
                        });
                    }
                })
                .on_escape({
                    let weak = weak.clone();
                    move |window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.focus_active_terminal(window, cx);
                            cx.notify();
                        });
                    }
                })
        });

        Self {
            open,
            width,
            projects: Vec::new(),
            selected_project_id: None,
            collapsed_projects: HashSet::new(),
            collapsed_subtopics: HashSet::new(),
            show_hidden_projects: false,
            search_input,
            search_query: String::new(),
            scan_generation: 0,
            is_scanning: false,
            resize_drag: None,
            cli_launch_applied: false,
            new_project_modal: None,
            doc_viewer: None,
            subtopic_modal: None,
        }
    }

    pub(super) fn has_modal(&self) -> bool {
        self.new_project_modal.is_some()
            || self.doc_viewer.is_some()
            || self.subtopic_modal.is_some()
    }

    pub(super) fn close_modals(&mut self) -> bool {
        let had = self.has_modal();
        self.new_project_modal = None;
        self.doc_viewer = None;
        self.subtopic_modal = None;
        had
    }

    pub(super) fn sync_input_colors(&mut self, scheme: &PaletteScheme, cx: &mut gpui::App) {
        self.search_input.update(cx, |input, cx| {
            apply_sidebar_input_scheme(input, scheme);
            cx.notify();
        });
        if let Some(modal) = &self.new_project_modal {
            modal.name_input.update(cx, |input, cx| {
                apply_sidebar_input_scheme(input, scheme);
                cx.notify();
            });
        }
        if let Some(modal) = &self.subtopic_modal {
            modal.input.update(cx, |input, cx| {
                apply_sidebar_input_scheme(input, scheme);
                cx.notify();
            });
        }
    }
}

struct LiveTabInfo {
    idx: usize,
    id: u64,
    ai_session_record_id: Option<String>,
    subtopic: Option<String>,
    title: String,
    cwd: PathBuf,
    dot_col: Option<gpui::Hsla>,
}

struct SubtopicBucket<'a> {
    topic: String,
    tabs: Vec<&'a LiveTabInfo>,
    dormant: Vec<&'a AiSessionRecord>,
}

impl TermWindow {
    pub(super) fn start_projects_scan(&mut self, cx: &mut Context<Self>) {
        let (enabled, roots, only_ai) = {
            let state = cx.global::<AppState>();
            let s = &state.settings;
            (
                s.ai_enabled && s.ai_sidebar_enabled,
                state.effective_workspace_roots(),
                s.ai_only_context_folders,
            )
        };
        if !enabled {
            self.projects_sidebar.projects.clear();
            self.projects_sidebar.is_scanning = false;
            return;
        }
        self.projects_sidebar.scan_generation =
            self.projects_sidebar.scan_generation.wrapping_add(1);
        let gen_id = self.projects_sidebar.scan_generation;
        self.projects_sidebar.is_scanning = true;
        cx.notify();

        cx.spawn(async move |weak, cx| {
            let projects = cx
                .background_executor()
                .spawn(async move { discover_projects(&roots, only_ai) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.projects_sidebar.scan_generation != gen_id {
                    return;
                }
                this.projects_sidebar.is_scanning = false;
                let mut sorted = projects;
                {
                    let s = &cx.global::<AppState>().settings;
                    apply_project_preferences(
                        &mut sorted,
                        &s.ai_project_order,
                        &s.ai_project_colors,
                        &s.ai_hidden_projects,
                    );
                }
                this.projects_sidebar.projects = sorted;
                if let Some(id) = &this.projects_sidebar.selected_project_id
                    && !this.projects_sidebar.projects.iter().any(|p| &p.id == id)
                {
                    this.projects_sidebar.selected_project_id = None;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn apply_pending_cli_project(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.projects_sidebar.cli_launch_applied || self.projects_sidebar.projects.is_empty() {
            return;
        }
        let query = {
            let state = cx.global::<AppState>();
            state.cli_project_query.clone()
        };
        let Some(query) = query else {
            return;
        };
        self.projects_sidebar.cli_launch_applied = true;
        let Some(project) = resolve_cli_project(&self.projects_sidebar.projects, &query).cloned()
        else {
            return;
        };
        let launch_agent = cx.global::<AppState>().cli_agent_override.is_some();
        self.projects_sidebar.selected_project_id = Some(project.id.clone());
        self.open_project_tab(&project.path, &project.name, launch_agent, None, window, cx);
    }

    pub(super) fn toggle_projects_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (ai_enabled, sidebar_enabled) = {
            let s = &cx.global::<AppState>().settings;
            (s.ai_enabled, s.ai_sidebar_enabled)
        };
        if !ai_enabled {
            open_ai_preferences_window(cx);
            return;
        }
        if !sidebar_enabled {
            {
                let s = &mut cx.global_mut::<AppState>().settings;
                s.ai_sidebar_enabled = true;
                s.ai_sidebar_open = true;
            }
            self.projects_sidebar.open = true;
            crate::app_state::notify_all_windows_settings(cx);
            self.start_projects_scan(cx);
            self.focus_active_terminal(window, cx);
            cx.notify();
            return;
        }
        self.projects_sidebar.open = !self.projects_sidebar.open;
        {
            let state = cx.global_mut::<AppState>();
            state.settings.ai_sidebar_open = self.projects_sidebar.open;
            state.settings.save();
        }
        if self.projects_sidebar.open && self.projects_sidebar.projects.is_empty() {
            self.start_projects_scan(cx);
        }
        self.focus_active_terminal(window, cx);
        cx.notify();
    }

    pub(super) fn focus_projects_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (ai_enabled, sidebar_enabled) = {
            let s = &cx.global::<AppState>().settings;
            (s.ai_enabled, s.ai_sidebar_enabled)
        };
        if !ai_enabled {
            open_ai_preferences_window(cx);
            return;
        }
        if !sidebar_enabled {
            {
                let s = &mut cx.global_mut::<AppState>().settings;
                s.ai_sidebar_enabled = true;
                s.ai_sidebar_open = true;
            }
            crate::app_state::notify_all_windows_settings(cx);
        }
        if !self.projects_sidebar.open {
            self.projects_sidebar.open = true;
            let state = cx.global_mut::<AppState>();
            state.settings.ai_sidebar_open = true;
            state.settings.save();
            if self.projects_sidebar.projects.is_empty() {
                self.start_projects_scan(cx);
            }
        }
        self.view_mode = ViewMode::Terminal;
        self.dismiss_main_menu(cx);
        self.customize = None;
        self.projects_sidebar.close_modals();
        let focus = self
            .projects_sidebar
            .search_input
            .read(cx)
            .focus_handle
            .clone();
        focus.focus(window, cx);
        cx.notify();
    }

    fn open_project_tab(
        &mut self,
        project_path: &Path,
        project_name: &str,
        launch_default_agent: bool,
        subtopic: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cwd = project_path.to_string_lossy().into_owned();
        let clean_subtopic = normalize_subtopic(subtopic.as_deref());
        self.view_mode = ViewMode::Terminal;
        if launch_default_agent {
            let agent = cx.global::<AppState>().effective_ai_agent();
            let launch = AiTabLaunch {
                agent,
                command: agent.command_name().to_string(),
                draft: None,
                title: Some(project_name.to_string()),
                session_record_id: None,
                agent_session_id: None,
                custom_title: None,
                custom_color: None,
                pinned: false,
                subtopic: clean_subtopic,
            };
            self.spawn_tab_internal(None, Some(&cwd), None, Some(launch), true, window, cx);
        } else {
            self.spawn_tab_internal(None, Some(&cwd), None, None, true, window, cx);
            if let Some(topic) = clean_subtopic
                && let Some(tab) = self.active_focused_pane(cx).cloned()
            {
                tab.update(cx, |t, _| t.subtopic = Some(topic));
            }
        }
    }

    fn select_or_open_project(
        &mut self,
        project: &DiscoveredProject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.projects_sidebar.selected_project_id = Some(project.id.clone());
        self.projects_sidebar.collapsed_projects.remove(&project.id);
        self.view_mode = ViewMode::Terminal;

        if let Some(idx) = self
            .tabs
            .iter()
            .position(|t| t.read(cx).current_directory().starts_with(&project.path))
        {
            self.select_tab(idx, window, cx);
            return;
        }

        let has_dormant = cx
            .global::<AppState>()
            .ai_sessions
            .sessions
            .iter()
            .any(|s| Path::new(&s.cwd).starts_with(&project.path));
        if !has_dormant && project.sub_repos.is_empty() {
            self.open_project_tab(&project.path, &project.name, false, None, window, cx);
        } else {
            self.focus_active_terminal(window, cx);
            cx.notify();
        }
    }

    fn cycle_project_color(&mut self, project_id: &str, cx: &mut Context<Self>) {
        let Some(current) = self
            .projects_sidebar
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .map(|p| p.color)
        else {
            return;
        };
        let pos = CustomColor::ALL
            .iter()
            .position(|c| *c == current)
            .unwrap_or(0);
        let next = CustomColor::ALL[(pos + 1) % CustomColor::ALL.len()];
        {
            let s = &mut cx.global_mut::<AppState>().settings;
            s.ai_project_colors
                .insert(project_id.to_string(), next.as_str().to_string());
        }
        crate::app_state::notify_all_windows_settings(cx);
        self.reapply_project_preferences(cx);
    }

    fn move_project_order(&mut self, project_id: &str, op: ProjectOrderOp, cx: &mut Context<Self>) {
        let current_ids: Vec<String> = self
            .projects_sidebar
            .projects
            .iter()
            .map(|p| p.id.clone())
            .collect();
        let next_order = reorder_project_ids(&current_ids, project_id, op);
        {
            let s = &mut cx.global_mut::<AppState>().settings;
            s.ai_project_order = next_order;
        }
        crate::app_state::notify_all_windows_settings(cx);
        self.reapply_project_preferences(cx);
    }

    fn toggle_project_hidden(&mut self, project_id: &str, cx: &mut Context<Self>) {
        {
            let s = &mut cx.global_mut::<AppState>().settings;
            if let Some(pos) = s.ai_hidden_projects.iter().position(|id| id == project_id) {
                s.ai_hidden_projects.remove(pos);
            } else {
                s.ai_hidden_projects.push(project_id.to_string());
            }
        }
        crate::app_state::notify_all_windows_settings(cx);
        self.reapply_project_preferences(cx);
    }

    fn reapply_project_preferences(&mut self, cx: &mut Context<Self>) {
        let s = &cx.global::<AppState>().settings;
        apply_project_preferences(
            &mut self.projects_sidebar.projects,
            &s.ai_project_order,
            &s.ai_project_colors,
            &s.ai_hidden_projects,
        );
        cx.notify();
    }

    fn open_new_project_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn open_doc_viewer(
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

    fn open_subtopic_modal(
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

    pub(super) fn render_projects_sidebar(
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
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.projects_sidebar.search_input.clone()),
                    )
                    .when(has_roots, |bar| {
                        bar.child(
                            div()
                                .id("sidebar-new-project-btn")
                                .w(sp(24.0))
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
                            .w(sp(24.0))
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
                            .w(sp(24.0))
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
                            .w(sp(24.0))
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

    pub(super) fn render_projects_overlays(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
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

#[cfg(test)]
mod tests {
    use gpui::{px, size};

    use super::*;

    #[gpui::test]
    async fn sidebar_renders_in_a_registered_window(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            let mut state = AppState::new();
            state.settings.shell = "/bin/sh".to_string();
            state.settings.ai_enabled = true;
            state.settings.ai_save_sessions = true;
            state.settings.ai_sidebar_enabled = true;
            state.settings.ai_sidebar_open = true;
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
            .update(cx, |win, _, cx| {
                let entity = cx.entity().downgrade();
                cx.global_mut::<AppState>().windows.push(entity);
                win.tabs[0].update(cx, |tab, _| {
                    tab.ai_session_record_id = Some("live-session".to_string());
                });
            })
            .unwrap();
        cx.run_until_parked();

        handle
            .update(cx, |win, window, cx| {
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
