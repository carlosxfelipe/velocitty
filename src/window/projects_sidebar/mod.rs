mod modals;
mod render;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gpui::{AppContext, Context, Entity, Window};

use crate::ai::projects::{
    DiscoveredProject, ProjectOrderOp, apply_project_preferences, discover_projects,
    reorder_project_ids, resolve_cli_project,
};
use crate::ai::sessions::{AiSessionRecord, normalize_subtopic};
use crate::app_state::{AppState, open_ai_preferences_window};
use crate::i18n::tr;
use crate::palette::PaletteScheme;
use crate::terminal_view::AiTabLaunch;
use crate::text_input::TextInput;

use super::{TermWindow, ViewMode};
use modals::{DocViewerState, NewProjectModalState, SubtopicModalState};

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
    new_project_modal: Option<NewProjectModalState>,
    doc_viewer: Option<DocViewerState>,
    subtopic_modal: Option<SubtopicModalState>,
}

pub(super) fn apply_sidebar_input_scheme(input: &mut TextInput, scheme: &PaletteScheme) {
    input.apply_colors(
        scheme.foreground.to_hsla(),
        scheme.background.to_hsla(),
        scheme.foreground.to_rgba(0.18),
        scheme.remote.to_hsla(),
    );
}

pub(super) fn subtopic_key(project_id: &str, topic: &str) -> String {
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

pub(super) struct LiveTabInfo {
    pub(super) idx: usize,
    pub(super) id: u64,
    pub(super) ai_session_record_id: Option<String>,
    pub(super) subtopic: Option<String>,
    pub(super) title: String,
    pub(super) cwd: PathBuf,
    pub(super) dot_col: Option<gpui::Hsla>,
}

pub(super) struct SubtopicBucket<'a> {
    pub(super) topic: String,
    pub(super) tabs: Vec<&'a LiveTabInfo>,
    pub(super) dormant: Vec<&'a AiSessionRecord>,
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

    pub(super) fn open_project_tab(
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

    pub(super) fn select_or_open_project(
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

    pub(super) fn cycle_project_color(&mut self, project_id: &str, cx: &mut Context<Self>) {
        let Some(current) = self
            .projects_sidebar
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .map(|p| p.color)
        else {
            return;
        };
        let pos = crate::palette::CustomColor::ALL
            .iter()
            .position(|c| *c == current)
            .unwrap_or(0);
        let next =
            crate::palette::CustomColor::ALL[(pos + 1) % crate::palette::CustomColor::ALL.len()];
        {
            let s = &mut cx.global_mut::<AppState>().settings;
            s.ai_project_colors
                .insert(project_id.to_string(), next.as_str().to_string());
        }
        crate::app_state::notify_all_windows_settings(cx);
        self.reapply_project_preferences(cx);
    }

    pub(super) fn move_project_order(
        &mut self,
        project_id: &str,
        op: ProjectOrderOp,
        cx: &mut Context<Self>,
    ) {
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

    pub(super) fn toggle_project_hidden(&mut self, project_id: &str, cx: &mut Context<Self>) {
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
