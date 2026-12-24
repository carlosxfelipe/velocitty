mod close_confirm;
mod custom_tabs_page;
mod customize;
mod headerbar;
mod main_menu;
mod overview;
mod projects_sidebar;
mod skill_launcher;
mod split;

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui::{
    Context, Entity, FocusHandle, Focusable, KeyDownEvent, MouseButton, Subscription, Window, div,
    prelude::*,
};

use crate::ai::sessions::{AiSessionRecord, AiSessionsStore, build_resume_command, now_ms};
use crate::app_state::{
    AppState, CloseTab, CopyAction, CustomizeTab, DetachTabToWindow, FindAction, FocusNextPane,
    FocusPaneDown, FocusPaneLeft, FocusPaneRight, FocusPaneUp, FocusPrevPane, FocusProjectsSearch,
    LastActiveTab, MoveTabLeft, MoveTabRight, NewTab, NewWindow, NextTab, OpenAbout,
    OpenPreferences, OpenShortcuts, OpenSkillLauncher, PasteAction, PrevTab,
    ReattachTabToMainWindow, SelectAllAction, SplitHorizontal, SplitVertical, SwitchTab1,
    SwitchTab2, SwitchTab3, SwitchTab4, SwitchTab5, SwitchTab6, SwitchTab7, SwitchTab8, SwitchTab9,
    SwitchTab10, ToggleCustomTabs, ToggleFullscreen, ToggleMainMenu, ToggleOverview,
    ToggleProjectsSidebar, ZoomIn, ZoomOut, ZoomReset, notify_all_windows_ai_sessions,
    notify_all_windows_custom_tabs, notify_all_windows_settings, open_about_window,
    open_preferences_window, open_shortcuts_window, spawn_new_window,
};
use crate::custom_tabs::CustomTabEntry;
use crate::i18n::tr;
use crate::palette::PaletteScheme;
use crate::shell::{SessionKind, existing_directory};
use crate::split_pane::{PaneDirection, SplitAxis, TabSplitState};
use crate::terminal_view::{AiTabLaunch, TermTab, TermTabEvent};

use close_confirm::CloseConfirm;
use customize::CustomizeState;
use projects_sidebar::ProjectsSidebarState;
use skill_launcher::SkillLauncherState;
use split::SplitResizeDrag;

pub(crate) use headerbar::{
    apply_csd_border_and_radii, client_tiling, render_csd_drag_layer, render_resize_handles,
    render_window_control_buttons, sync_linux_client_corners,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Terminal,
    Overview,
    CustomTabs,
}

pub struct TermWindow {
    pub id: u64,
    focus_handle: FocusHandle,
    tabs: Vec<Entity<TermTab>>,
    tab_splits: HashMap<u64, TabSplitState<Entity<TermTab>>>,
    active_index: usize,
    previous_tab_id: Option<u64>,
    tab_subscriptions: Vec<(u64, Subscription)>,
    canvas_drop_zone: Option<PaneDirection>,
    split_drag: Option<SplitResizeDrag>,
    view_mode: ViewMode,
    tty_only: bool,
    #[cfg(target_os = "macos")]
    menu_open: bool,
    #[cfg(not(target_os = "macos"))]
    fallback_menu: Option<crate::native_menu::FallbackMenuState<Self>>,
    customize: Option<CustomizeState>,
    skill_launcher: Option<SkillLauncherState>,
    projects_sidebar: ProjectsSidebarState,
    selected_custom_ids: HashSet<u64>,
    close_confirm: Option<CloseConfirm>,
    force_close: bool,
    bell_flash: bool,
    bell_generation: u64,
    scheme: PaletteScheme,
    pub(crate) applied_window_blur: Option<bool>,
}

impl TermWindow {
    pub fn new(id: u64, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new_with_mode(id, false, window, cx)
    }

    pub fn new_tty_only(id: u64, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new_with_mode(id, true, window, cx)
    }

    pub fn is_tty_only(&self) -> bool {
        self.tty_only
    }

    fn new_with_mode(id: u64, tty_only: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (scheme, window_blur) = {
            let state = cx.global::<AppState>();
            (
                state.scheme_for(window.appearance()),
                state.settings.window_blur,
            )
        };
        let focus_handle = cx.focus_handle();

        cx.observe_window_appearance(window, |this, window, cx| {
            this.apply_appearance(window.appearance(), cx);
        })
        .detach();

        cx.observe_button_layout_changed(window, |_, _, cx| cx.notify())
            .detach();

        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let mut allow = true;
            let _ = weak.update(cx, |this, cx| {
                allow = this.handle_window_close_request(window, cx);
            });
            allow
        });

        let mut projects_sidebar = ProjectsSidebarState::new(&scheme, cx);
        if tty_only {
            projects_sidebar.open = false;
        }

        let mut win = Self {
            id,
            focus_handle,
            tabs: Vec::new(),
            tab_splits: HashMap::new(),
            active_index: 0,
            previous_tab_id: None,
            tab_subscriptions: Vec::new(),
            canvas_drop_zone: None,
            split_drag: None,
            view_mode: ViewMode::Terminal,
            tty_only,
            #[cfg(target_os = "macos")]
            menu_open: false,
            #[cfg(not(target_os = "macos"))]
            fallback_menu: None,
            customize: None,
            skill_launcher: None,
            projects_sidebar,
            selected_custom_ids: HashSet::new(),
            close_confirm: None,
            force_close: false,
            bell_flash: false,
            bell_generation: 0,
            scheme,
            applied_window_blur: Some(window_blur),
        };
        if !tty_only && win.projects_sidebar.open {
            win.start_projects_scan(cx);
        }
        win
    }

    pub fn open_initial_tab(
        &mut self,
        command: Option<Vec<String>>,
        cwd: Option<String>,
        title: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.new_tab(command.as_deref(), cwd.as_deref(), None, true, window, cx);
        if let Some(title) = title
            && let Some(tab) = self.current_tab().cloned()
        {
            tab.update(cx, |t, cx| {
                t.custom_title = Some(title);
                t.recompute_titles(cx);
            });
        }
    }

    pub fn open_startup_entries(
        &mut self,
        entries: &[CustomTabEntry],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for entry in entries {
            self.new_tab(None, Some(&entry.cwd), Some(entry), true, window, cx);
        }
        if !self.tabs.is_empty() {
            self.select_tab(0, window, cx);
        }
    }

    pub fn has_custom_entry(&self, entry_id: u64, cx: &gpui::App) -> bool {
        self.tabs
            .iter()
            .any(|t| t.read(cx).custom_entry_id == Some(entry_id))
    }

    pub(super) fn is_custom_entry_open(&self, entry_id: u64, cx: &Context<Self>) -> bool {
        self.has_custom_entry(entry_id, cx)
            || cx
                .global::<AppState>()
                .is_entry_open_excluding(entry_id, Some(cx.entity_id()), cx)
    }

    pub fn current_tab(&self) -> Option<&Entity<TermTab>> {
        self.tabs.get(self.active_index)
    }

    pub fn new_tab(
        &mut self,
        command: Option<&[String]>,
        cwd: Option<&str>,
        restore: Option<&CustomTabEntry>,
        at_end: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.spawn_tab_internal(command, cwd, restore, None, at_end, window, cx);
    }

    pub(super) fn spawn_tab_internal(
        &mut self,
        command: Option<&[String]>,
        cwd: Option<&str>,
        restore: Option<&CustomTabEntry>,
        ai_launch: Option<AiTabLaunch>,
        at_end: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inherited_cwd = cwd.map(str::to_string).or_else(|| {
            self.current_tab().map(|t| {
                t.read(cx)
                    .current_directory()
                    .to_string_lossy()
                    .into_owned()
            })
        });
        let (tab_id, settings) = {
            let state = cx.global_mut::<AppState>();
            (state.alloc_tab_id(), state.settings.clone())
        };
        let scheme = self.scheme.clone();
        let tab = cx.new(|cx| {
            TermTab::new(
                tab_id,
                settings,
                scheme,
                command,
                inherited_cwd.as_deref(),
                restore,
                ai_launch,
                cx,
            )
            .expect("failed to create terminal tab")
        });

        let sub = cx.subscribe_in(&tab, window, move |this, entity, event, window, cx| {
            this.on_tab_event(entity, event, window, cx);
        });
        self.tab_subscriptions.push((tab_id, sub));

        let insert_idx = if at_end || self.tabs.is_empty() {
            self.tabs.len()
        } else {
            (self.active_index + 1).min(self.tabs.len())
        };
        self.tabs.insert(insert_idx, tab);
        if self.view_mode != ViewMode::Overview {
            self.select_tab(insert_idx, window, cx);
        } else {
            self.update_window_title(window, cx);
        }
        cx.notify();
    }

    fn on_tab_event(
        &mut self,
        entity: &Entity<TermTab>,
        event: &TermTabEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_id = entity.read(cx).id;
        let Some(owner_idx) = self.tab_index_for_pane(tab_id, cx) else {
            return;
        };
        let owner_tab_id = self.tabs[owner_idx].read(cx).id;
        match event {
            TermTabEvent::TitleChanged | TermTabEvent::StateChanged => {
                self.sync_entity_to_ai_sessions(entity, cx);
                if self
                    .current_tab()
                    .is_some_and(|t| t.read(cx).id == owner_tab_id)
                {
                    self.update_window_title(window, cx);
                }
                cx.notify();
            }
            TermTabEvent::ForkSession => {
                self.fork_live_tab(tab_id, window, cx);
            }
            TermTabEvent::Bell => {
                let is_focused = self
                    .active_focused_pane(cx)
                    .is_some_and(|t| t.read(cx).id == tab_id);
                if is_focused && window.is_window_active() {
                    self.trigger_bell_flash(cx);
                } else {
                    entity.update(cx, |t, _| t.needs_attention = true);
                    cx.notify();
                }
            }
            TermTabEvent::ProgramCopied => {
                // The program may be in a background tab, so tell the visible pane.
                if let Some(pane) = self.active_focused_pane(cx).cloned() {
                    pane.update(cx, |t, cx| {
                        t.show_hud_for(
                            tr("A program copied text to the clipboard"),
                            Duration::from_millis(2500),
                            cx,
                        );
                    });
                }
            }
            TermTabEvent::Closed => {
                if self.close_pane_by_id(tab_id, window, cx) {
                    return;
                }
                if let Some(idx) = self.tabs.iter().position(|t| t.read(cx).id == tab_id) {
                    self.finalize_close_tab(idx, window, cx);
                }
            }
            TermTabEvent::NewTab => {
                self.new_tab(None, None, None, false, window, cx);
            }
            TermTabEvent::NewWindow => {
                let cwd = self.active_focused_pane(cx).map(|t| {
                    t.read(cx)
                        .current_directory()
                        .to_string_lossy()
                        .into_owned()
                });
                spawn_new_window(None, cwd, None, cx);
            }
            TermTabEvent::ZoomStep(step) => {
                self.zoom_step(*step, cx);
            }
        }
    }

    fn trigger_bell_flash(&mut self, cx: &mut Context<Self>) {
        self.bell_flash = true;
        self.bell_generation += 1;
        let generation = self.bell_generation;
        cx.notify();
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.bell_generation == generation {
                    this.bell_flash = false;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn select_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx >= self.tabs.len() {
            return;
        }
        if let Some(curr) = self.current_tab() {
            let curr_id = curr.read(cx).id;
            if curr_id != self.tabs[idx].read(cx).id {
                self.previous_tab_id = Some(curr_id);
            }
        }
        self.active_index = idx;
        if let Some(tab) = self.tabs.get(idx).cloned() {
            for pane in self.all_panes_for_tab(&tab, cx) {
                pane.update(cx, |t, _| t.needs_attention = false);
            }
        }
        self.focus_active_terminal(window, cx);
        self.update_window_title(window, cx);
        cx.notify();
    }

    pub(super) fn focus_active_terminal(&self, window: &mut Window, cx: &mut gpui::App) {
        if self.view_mode == ViewMode::Terminal
            && self.customize.is_none()
            && self.skill_launcher.is_none()
            && self.close_confirm.is_none()
            && !self.projects_sidebar.has_modal()
            && let Some(tab) = self.active_focused_pane(cx)
        {
            let focus = tab.read(cx).focus_handle.clone();
            focus.focus(window, cx);
        }
    }

    fn update_window_title(&self, window: &mut Window, cx: &gpui::App) {
        if let Some(tab) = self.active_focused_pane(cx) {
            window.set_window_title(&tab.read(cx).window_title);
        } else {
            window.set_window_title("Velocitty");
        }
    }

    pub(super) fn request_close_tab(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.close_confirm.is_some() {
            return;
        }
        let Some(tab) = self.tabs.get(idx).cloned() else {
            return;
        };
        let panes = self.all_panes_for_tab(&tab, cx);
        if panes.iter().any(|p| p.read(cx).closing) {
            return;
        }
        let has_busy = panes.iter().any(|p| {
            let t = p.read(cx);
            t.session_state.kind != SessionKind::Idle && !t.shell_exited
        });
        if has_busy {
            let tab_id = tab.read(cx).id;
            self.present_close_confirm(CloseConfirm::Tab(tab_id), window, cx);
            return;
        }
        self.finalize_close_tab(idx, window, cx);
    }

    pub(super) fn finalize_close_tab(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if idx >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(idx);
        let tab_id = tab.read(cx).id;
        let panes = if let Some(split) = self.tab_splits.remove(&tab_id) {
            let mut leaves = Vec::new();
            split.root.collect_leaves(&mut leaves);
            leaves
        } else {
            vec![tab]
        };
        let pane_ids: Vec<u64> = panes.iter().map(|p| p.read(cx).id).collect();
        self.tab_subscriptions
            .retain(|(id, _)| !pane_ids.contains(id));

        for pane in panes {
            self.sync_entity_to_ai_sessions(&pane, cx);
            let entry_id_and_snap = pane.update(cx, |t, _| {
                t.closing = true;
                t.cleanup_hook_status();
                let eid = t.custom_entry_id.take();
                let snap = eid.map(|_| t.snapshot());
                t.backend.hangup();
                (eid, snap)
            });
            if let (Some(eid), Some(snap)) = entry_id_and_snap {
                cx.global_mut::<AppState>()
                    .custom_tabs
                    .close(Some(eid), snap);
                notify_all_windows_custom_tabs(cx);
            }
        }

        if let Some(cust) = &self.customize
            && pane_ids.contains(&cust.tab_id)
        {
            self.customize = None;
        }

        if self.tabs.is_empty() {
            self.force_close = true;
            window.remove_window();
            return;
        }

        if self.active_index >= self.tabs.len() {
            self.active_index = self.tabs.len() - 1;
        } else if idx < self.active_index {
            self.active_index = self.active_index.saturating_sub(1);
        }
        self.select_tab(self.active_index, window, cx);
    }

    pub fn hangup_all_tabs(&mut self, cx: &mut Context<Self>) {
        let all_panes: Vec<_> = self
            .tabs
            .iter()
            .flat_map(|t| self.all_panes_for_tab(t, cx))
            .collect();
        for tab in all_panes {
            tab.update(cx, |t, _| {
                t.closing = true;
                t.cleanup_hook_status();
                t.backend.hangup();
            });
        }
    }

    pub fn record_all_tabs(&mut self, cx: &mut Context<Self>) {
        let all_panes: Vec<_> = self
            .tabs
            .iter()
            .rev()
            .flat_map(|t| self.all_panes_for_tab(t, cx))
            .collect();
        for tab in all_panes {
            self.sync_entity_to_ai_sessions(&tab, cx);
            let (eid, snap) = tab.update(cx, |t, _| {
                let eid = t.custom_entry_id.take();
                let snap = eid.map(|_| t.snapshot());
                (eid, snap)
            });
            if let (Some(eid), Some(snap)) = (eid, snap) {
                cx.global_mut::<AppState>()
                    .custom_tabs
                    .close(Some(eid), snap);
            }
        }
        notify_all_windows_custom_tabs(cx);
    }

    pub fn collect_live_ai_session_ids(&self, cx: &gpui::App, out: &mut HashSet<String>) {
        for primary in &self.tabs {
            for pane in self.all_panes_for_tab(primary, cx) {
                if let Some(id) = &pane.read(cx).ai_session_record_id {
                    out.insert(id.clone());
                }
            }
        }
    }

    pub(super) fn sync_entity_to_ai_sessions(&self, tab: &Entity<TermTab>, cx: &mut gpui::App) {
        let should_save = {
            let s = &cx.global::<AppState>().settings;
            s.ai_enabled && s.ai_save_sessions
        };
        if !should_save {
            return;
        }
        let Some(agent_profile) = tab.read(cx).agent_profile else {
            return;
        };
        let (rec_id, cwd, title, custom_title, color, pinned, subtopic, agent_session_id) = tab
            .update(cx, |t, _| {
                let id = t
                    .ai_session_record_id
                    .get_or_insert_with(AiSessionsStore::generate_id)
                    .clone();
                let cwd = t.current_directory().to_string_lossy().into_owned();
                let fallback_title = t
                    .ai_osc_title
                    .as_deref()
                    .or(t.hook_prompt_title.as_deref())
                    .or(t.ai_launch_title.as_deref())
                    .unwrap_or(&t.title)
                    .to_string();
                (
                    id,
                    cwd,
                    fallback_title,
                    t.custom_title.clone(),
                    t.custom_color.map(|c| c.as_str().to_string()),
                    t.pinned,
                    t.subtopic.clone(),
                    t.agent_session_id.clone(),
                )
            });

        let now = now_ms();
        let state = cx.global_mut::<AppState>();
        let existing_pinned = state.ai_sessions.get(&rec_id).is_some_and(|r| r.pinned);
        let created_at_ms = state
            .ai_sessions
            .get(&rec_id)
            .map_or(now, |r| r.created_at_ms);
        state.ai_sessions.upsert(AiSessionRecord {
            id: rec_id,
            cwd,
            title,
            custom_title,
            color,
            pinned: pinned || existing_pinned,
            subtopic,
            agent_profile,
            agent_session_id,
            created_at_ms,
            last_active_at_ms: now,
        });
        notify_all_windows_ai_sessions(cx);
    }

    pub(super) fn resume_ai_session(
        &mut self,
        session_id: String,
        fork: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(rec) = cx
            .global::<AppState>()
            .ai_sessions
            .get(&session_id)
            .cloned()
        else {
            return;
        };

        if !fork
            && let Some(idx) = self
                .tabs
                .iter()
                .position(|t| t.read(cx).ai_session_record_id.as_deref() == Some(&session_id))
        {
            self.view_mode = ViewMode::Terminal;
            self.select_tab(idx, window, cx);
            return;
        }

        let command =
            build_resume_command(rec.agent_profile, rec.agent_session_id.as_deref(), fork);
        let cwd = existing_directory(Some(&rec.cwd))
            .to_string_lossy()
            .into_owned();
        let launch = AiTabLaunch {
            agent: rec.agent_profile,
            command,
            draft: None,
            title: Some(if fork {
                format!("{} (fork)", rec.display_title())
            } else {
                rec.title.clone()
            }),
            session_record_id: if fork { None } else { Some(rec.id.clone()) },
            agent_session_id: if fork {
                None
            } else {
                rec.agent_session_id.clone()
            },
            custom_title: if fork {
                rec.custom_title.clone().map(|t| format!("{t} (fork)"))
            } else {
                rec.custom_title.clone()
            },
            custom_color: rec.parsed_color(),
            pinned: !fork && rec.pinned,
            subtopic: rec.subtopic.clone(),
        };

        self.view_mode = ViewMode::Terminal;
        self.spawn_tab_internal(None, Some(&cwd), None, Some(launch), true, window, cx);
    }

    pub(super) fn fork_live_tab(
        &mut self,
        tab_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.iter().find(|t| t.read(cx).id == tab_id).cloned() else {
            return;
        };
        self.sync_entity_to_ai_sessions(&tab, cx);
        let Some(rec_id) = tab.read(cx).ai_session_record_id.clone() else {
            return;
        };
        self.resume_ai_session(rec_id, true, window, cx);
    }

    pub(crate) fn sync_ai_session_pinned(
        &mut self,
        session_id: &str,
        pinned: bool,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        for primary in &self.tabs {
            for pane in self.all_panes_for_tab(primary, cx) {
                if pane.read(cx).ai_session_record_id.as_deref() == Some(session_id) {
                    pane.update(cx, |t, _| t.pinned = pinned);
                    changed = true;
                }
            }
        }
        if changed {
            cx.notify();
        }
    }

    pub(super) fn toggle_pin_ai_session(&mut self, session_id: &str, cx: &mut Context<Self>) {
        let Some(pinned) = cx
            .global_mut::<AppState>()
            .ai_sessions
            .toggle_pin(session_id)
        else {
            return;
        };
        self.sync_ai_session_pinned(session_id, pinned, cx);
        let other_windows: Vec<_> = cx
            .global::<AppState>()
            .windows
            .iter()
            .filter_map(|w| w.upgrade())
            .filter(|w| w.entity_id() != cx.entity_id())
            .collect();
        for win in other_windows {
            win.update(cx, |w, cx| {
                w.sync_ai_session_pinned(session_id, pinned, cx);
            });
        }
        notify_all_windows_ai_sessions(cx);
        cx.notify();
    }

    pub(super) fn dismiss_main_menu(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        {
            let _ = cx;
            self.menu_open = false;
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.fallback_menu = None;
            crate::native_menu::dismiss_active_native_menu(cx);
        }
    }

    fn handle_window_close_request(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.force_close {
            return true;
        }
        if self.close_confirm.is_some() {
            return false;
        }
        let all_panes: Vec<_> = self
            .tabs
            .iter()
            .flat_map(|t| self.all_panes_for_tab(t, cx))
            .collect();
        let has_busy = all_panes
            .iter()
            .any(|t| t.read(cx).session_state.kind != SessionKind::Idle);
        if !has_busy {
            self.record_all_tabs(cx);
            for tab in all_panes {
                tab.update(cx, |t, _| {
                    t.closing = true;
                    t.cleanup_hook_status();
                    t.backend.hangup();
                });
            }
            return true;
        }
        self.present_close_confirm(CloseConfirm::Window, window, cx);
        false
    }

    pub fn apply_appearance(&mut self, appearance: gpui::WindowAppearance, cx: &mut Context<Self>) {
        let scheme = cx.global::<AppState>().scheme_for(appearance);
        self.scheme = scheme.clone();
        self.sync_skill_launcher_colors(cx);
        self.projects_sidebar.sync_input_colors(&scheme, cx);
        let all_panes: Vec<_> = self
            .tabs
            .iter()
            .flat_map(|t| self.all_panes_for_tab(t, cx))
            .collect();
        for tab in all_panes {
            tab.update(cx, |t, cx| t.apply_scheme(scheme.clone(), cx));
        }
        cx.notify();
    }

    pub fn on_settings_updated(&mut self, cx: &mut Context<Self>) {
        let (settings, scheme) = {
            let state = cx.global::<AppState>();
            (state.settings.clone(), state.scheme_for_app(cx))
        };
        self.scheme = scheme.clone();
        if !settings.ai_enabled {
            self.skill_launcher = None;
            self.projects_sidebar.open = false;
        } else if !settings.ai_sidebar_enabled {
            self.projects_sidebar.open = false;
        } else {
            self.projects_sidebar.open = settings.ai_sidebar_open;
        }
        self.sync_skill_launcher_colors(cx);
        self.projects_sidebar.sync_input_colors(&scheme, cx);
        self.start_projects_scan(cx);
        let all_panes: Vec<_> = self
            .tabs
            .iter()
            .flat_map(|t| self.all_panes_for_tab(t, cx))
            .collect();
        for tab in all_panes {
            tab.update(cx, |t, cx| {
                t.apply_settings(settings.clone(), cx);
                t.apply_scheme(scheme.clone(), cx);
            });
        }
        cx.notify();
    }

    pub fn on_custom_tabs_updated(&mut self, cx: &mut Context<Self>) {
        let entries_empty = cx.global::<AppState>().custom_tabs.entries.is_empty();
        if entries_empty && self.view_mode == ViewMode::CustomTabs {
            self.view_mode = ViewMode::Terminal;
        }
        cx.notify();
    }

    fn sync_scheme_with_window(&mut self, window: &Window, cx: &mut Context<Self>) {
        let next = cx.global::<AppState>().scheme_for(window.appearance());
        if next.background != self.scheme.background
            || next.titlebar != self.scheme.titlebar
            || next.foreground != self.scheme.foreground
        {
            self.scheme = next.clone();
            self.sync_skill_launcher_colors(cx);
            self.projects_sidebar.sync_input_colors(&next, cx);
            let all_panes: Vec<_> = self
                .tabs
                .iter()
                .flat_map(|t| self.all_panes_for_tab(t, cx))
                .collect();
            for tab in all_panes {
                tab.update(cx, |t, cx| t.apply_scheme(next.clone(), cx));
            }
        }
    }

    pub(super) fn zoom_step(&mut self, step: i32, cx: &mut Context<Self>) {
        let next_zoom = {
            let state = cx.global_mut::<AppState>();
            let z = state.settings.next_zoom(step);
            state.settings.zoom = z;
            z
        };
        notify_all_windows_settings(cx);
        if let Some(tab) = self.active_focused_pane(cx).cloned() {
            tab.update(cx, |t, cx| {
                t.show_hud(format!("{}%", (next_zoom * 100.0).round() as i32), cx);
            });
        }
    }

    fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from >= self.tabs.len() || to >= self.tabs.len() || from == to {
            return;
        }
        let active_id = self.current_tab().map(|t| t.read(cx).id);
        let item = self.tabs.remove(from);
        self.tabs.insert(to, item);
        if let Some(aid) = active_id
            && let Some(new_active) = self.tabs.iter().position(|t| t.read(cx).id == aid)
        {
            self.active_index = new_active;
        }
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.handle_skill_launcher_key(
            event.keystroke.key.as_str(),
            event.keystroke.modifiers.shift,
            window,
            cx,
        ) {
            cx.stop_propagation();
            return;
        }
        if event.keystroke.key == "escape" {
            #[cfg(not(target_os = "macos"))]
            if self.close_confirm.is_some() {
                self.finish_close_confirm(false, window, cx);
                return;
            }
            if self.customize.is_some() {
                self.customize = None;
                self.focus_active_terminal(window, cx);
                cx.notify();
                return;
            }
            if self.projects_sidebar.close_modals() {
                self.focus_active_terminal(window, cx);
                cx.notify();
                return;
            }
            #[cfg(target_os = "macos")]
            if self.menu_open {
                self.menu_open = false;
                self.focus_active_terminal(window, cx);
                cx.notify();
                return;
            }
            #[cfg(not(target_os = "macos"))]
            if self.fallback_menu.is_some() {
                self.fallback_menu = None;
                self.focus_active_terminal(window, cx);
                cx.notify();
                return;
            }
            if self.view_mode != ViewMode::Terminal {
                self.view_mode = ViewMode::Terminal;
                self.focus_active_terminal(window, cx);
                cx.notify();
            }
        }
    }
}

impl Focusable for TermWindow {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TermWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_scheme_with_window(window, cx);
        self.apply_pending_cli_project(window, cx);
        let show_sidebar = if self.tty_only {
            false
        } else {
            let s = &cx.global::<AppState>().settings;
            s.ai_enabled && s.ai_sidebar_enabled && self.projects_sidebar.open
        };
        let show_tab_bar = self.view_mode == ViewMode::Terminal && self.tabs.len() > 1;
        let viewport_w = f32::from(window.viewport_size().width);
        let (window_blur, window_opacity) = {
            let s = &cx.global::<AppState>().settings;
            (s.window_blur, s.effective_window_opacity())
        };
        let bg = if window_blur && (!self.tabs.is_empty() || self.view_mode != ViewMode::Terminal) {
            gpui::transparent_black()
        } else {
            self.scheme.background.to_rgba(window_opacity)
        };
        let client_tiling = client_tiling(window);
        let border_col = self.scheme.titlebar_text.to_rgba(0.14);

        sync_linux_client_corners(window, client_tiling);

        let root = div()
            .id(("term-window", self.id))
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(bg)
            .when_some(client_tiling, |d, tiling| {
                apply_csd_border_and_radii(d, tiling, border_col)
            })
            .flex()
            .flex_col()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| {
                this.new_tab(None, None, None, false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewWindow, _, cx| {
                let cwd = this.active_focused_pane(cx).map(|t| {
                    t.read(cx)
                        .current_directory()
                        .to_string_lossy()
                        .into_owned()
                });
                spawn_new_window(None, cwd, None, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                this.close_active_pane_or_tab(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SplitVertical, window, cx| {
                this.split_active_pane(SplitAxis::Vertical, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SplitHorizontal, window, cx| {
                this.split_active_pane(SplitAxis::Horizontal, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPaneUp, window, cx| {
                this.focus_pane_in_direction(PaneDirection::Up, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPaneDown, window, cx| {
                this.focus_pane_in_direction(PaneDirection::Down, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPaneLeft, window, cx| {
                this.focus_pane_in_direction(PaneDirection::Left, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPaneRight, window, cx| {
                this.focus_pane_in_direction(PaneDirection::Right, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusNextPane, window, cx| {
                this.cycle_split_pane(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPrevPane, window, cx| {
                this.cycle_split_pane(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &DetachTabToWindow, window, cx| {
                this.detach_tab_to_tty_window(this.active_index, window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &ReattachTabToMainWindow, window, cx| {
                    this.reattach_tab_to_main(this.active_index, window, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &CustomizeTab, window, cx| {
                if let Some(tab_id) = this.current_tab().map(|t| t.read(cx).id) {
                    this.open_customize_for_tab(tab_id, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleCustomTabs, window, cx| {
                this.toggle_custom_tabs(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleOverview, window, cx| {
                this.toggle_overview(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleProjectsSidebar, window, cx| {
                this.toggle_projects_sidebar(window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusProjectsSearch, window, cx| {
                this.focus_projects_search(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSkillLauncher, window, cx| {
                this.open_skill_launcher(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleMainMenu, window, cx| {
                #[cfg(target_os = "macos")]
                {
                    this.menu_open = false;
                    this.customize = None;
                    let anchor_x = window.viewport_size().width - gpui::px(10.0);
                    this.open_native_main_menu(gpui::point(anchor_x, gpui::px(42.0)), window, cx);
                }
                #[cfg(not(target_os = "macos"))]
                {
                    this.customize = None;
                    let anchor_x = window.viewport_size().width - gpui::px(10.0);
                    this.toggle_desktop_main_menu(
                        gpui::point(anchor_x, gpui::px(42.0)),
                        window,
                        cx,
                    );
                }
            }))
            .on_action(cx.listener(|_, _: &ToggleFullscreen, window, _| {
                window.toggle_fullscreen();
            }))
            .on_action(cx.listener(|_, _: &OpenPreferences, _, cx| {
                open_preferences_window(cx);
            }))
            .on_action(cx.listener(|_, _: &OpenShortcuts, _, cx| {
                open_shortcuts_window(cx);
            }))
            .on_action(cx.listener(|_, _: &OpenAbout, _, cx| {
                open_about_window(cx);
            }))
            .on_action(cx.listener(|this, _: &CopyAction, _, cx| {
                if let Some(tab) = this.active_focused_pane(cx).cloned() {
                    tab.update(cx, |t, cx| t.copy_selection(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &PasteAction, _, cx| {
                if let Some(tab) = this.active_focused_pane(cx).cloned() {
                    tab.update(cx, |t, cx| t.paste_clipboard(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &SelectAllAction, _, cx| {
                if let Some(tab) = this.active_focused_pane(cx).cloned() {
                    tab.update(cx, |t, cx| t.select_all(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &FindAction, window, cx| {
                if let Some(tab) = this.active_focused_pane(cx).cloned() {
                    tab.update(cx, |t, cx| t.open_search(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.zoom_step(1, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.zoom_step(-1, cx)))
            .on_action(cx.listener(|this, _: &ZoomReset, _, cx| this.zoom_step(0, cx)))
            .on_action(cx.listener(|this, _: &PrevTab, window, cx| {
                if !this.tabs.is_empty() {
                    let prev = if this.active_index == 0 {
                        this.tabs.len() - 1
                    } else {
                        this.active_index - 1
                    };
                    this.select_tab(prev, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                if !this.tabs.is_empty() {
                    let next = (this.active_index + 1) % this.tabs.len();
                    this.select_tab(next, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &LastActiveTab, window, cx| {
                if let Some(prev_id) = this.previous_tab_id
                    && let Some(idx) = this.tabs.iter().position(|t| t.read(cx).id == prev_id)
                {
                    this.select_tab(idx, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &MoveTabLeft, _, cx| {
                if this.active_index > 0 {
                    this.move_tab(this.active_index, this.active_index - 1, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &MoveTabRight, _, cx| {
                if this.active_index + 1 < this.tabs.len() {
                    this.move_tab(this.active_index, this.active_index + 1, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SwitchTab1, w, cx| this.select_tab(0, w, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab2, w, cx| this.select_tab(1, w, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab3, w, cx| this.select_tab(2, w, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab4, w, cx| this.select_tab(3, w, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab5, w, cx| this.select_tab(4, w, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab6, w, cx| this.select_tab(5, w, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab7, w, cx| this.select_tab(6, w, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab8, w, cx| this.select_tab(7, w, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab9, w, cx| this.select_tab(8, w, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab10, w, cx| this.select_tab(9, w, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    #[cfg(target_os = "macos")]
                    let had_menu = this.menu_open;
                    #[cfg(not(target_os = "macos"))]
                    let had_menu = this.fallback_menu.is_some()
                        || crate::native_menu::is_active_native_menu("main-menu")
                        || crate::native_menu::is_active_native_menu("context-menu");
                    if had_menu || this.customize.is_some() {
                        this.dismiss_main_menu(cx);
                        this.customize = None;
                        this.focus_active_terminal(window, cx);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(
                cx.listener(|this, event: &gpui::MouseMoveEvent, window, cx| {
                    if !cx.has_active_drag() && this.canvas_drop_zone.is_some() {
                        this.canvas_drop_zone = None;
                        cx.notify();
                    }
                    if this.split_drag.is_some() {
                        this.handle_split_mouse_move(event, cx);
                        return;
                    }
                    if let Some((start_x, start_w)) = this.projects_sidebar.resize_drag {
                        let scale = crate::app_state::ui_scale(window).max(0.5);
                        let logical_vp = f32::from(window.viewport_size().width) / scale;
                        let max_w = (logical_vp - 280.0).clamp(200.0, 420.0);
                        let delta = (f32::from(event.position.x) - start_x) / scale;
                        this.projects_sidebar.width = (start_w + delta).clamp(200.0, max_w);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.canvas_drop_zone = None;
                    if this.split_drag.take().is_some() {
                        cx.notify();
                    }
                    if this.projects_sidebar.resize_drag.take().is_some() {
                        let s = &mut cx.global_mut::<AppState>().settings;
                        s.ai_sidebar_width = this.projects_sidebar.width;
                        s.save();
                        cx.notify();
                    }
                }),
            )
            .child(self.render_headerbar(window, cx))
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .when(show_sidebar, |row| {
                        row.child(self.render_projects_sidebar(viewport_w, cx))
                    })
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .when(show_tab_bar, |d| d.child(self.render_tab_bar(cx)))
                            .child(match self.view_mode {
                                ViewMode::Terminal => self.render_active_terminal_canvas(
                                    show_sidebar,
                                    show_tab_bar,
                                    window,
                                    cx,
                                ),
                                ViewMode::Overview => self.render_overview(cx).into_any_element(),
                                ViewMode::CustomTabs => {
                                    self.render_custom_tabs_page(cx).into_any_element()
                                }
                            }),
                    ),
            );

        #[cfg(not(target_os = "macos"))]
        let root = root.when_some(self.fallback_menu.as_ref(), |d, menu| {
            d.child(self.render_fallback_main_menu(menu, cx))
        });

        let root = root.when_some(self.customize.as_ref(), |d, cust| {
            d.child(self.render_customize_popover(cust, cx))
        });

        let root = root.when_some(self.skill_launcher.as_ref(), |d, launcher| {
            d.child(self.render_skill_launcher(launcher, cx))
        });

        let root = root.children(self.render_projects_overlays(cx));

        #[cfg(not(target_os = "macos"))]
        let root = root.when_some(self.close_confirm.as_ref(), |d, confirm| {
            d.child(self.render_close_confirm(confirm, cx))
        });

        root.when_some(client_tiling, |d, tiling| {
            d.children(render_resize_handles(tiling))
        })
    }
}
