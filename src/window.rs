use std::collections::HashSet;
use std::time::Duration;

use gpui::{
    AnyElement, Context, CursorStyle, Decorations, Entity, FocusHandle, Focusable, KeyDownEvent,
    MouseButton, ResizeEdge, SharedString, Subscription, Tiling, Window, WindowButton, div, font,
    prelude::*, px, svg,
};

use crate::app_state::{
    AppState, CloseTab, CopyAction, CustomizeTab, FindAction, LastActiveTab, MoveTabLeft,
    MoveTabRight, NewTab, NewWindow, NextTab, OpenAbout, OpenPreferences, OpenShortcuts, PasteAction, PrevTab, SelectAllAction, SwitchTab1, SwitchTab2, SwitchTab3,
    SwitchTab4, SwitchTab5, SwitchTab6, SwitchTab7, SwitchTab8, SwitchTab9, SwitchTab10,
    ToggleCustomTabs, ToggleFullscreen, ToggleMainMenu, ToggleOverview, ZoomIn, ZoomOut, ZoomReset,
    notify_all_windows_custom_tabs, notify_all_windows_settings, open_about_window,
    open_preferences_window, open_shortcuts_window, spawn_new_window,
};
use crate::config::ColorScheme;
use crate::custom_tabs::CustomTabEntry;
use crate::i18n::tr;
use crate::palette::{CustomColor, PaletteScheme};
use crate::shell::{SessionKind, existing_directory, format_with_tilde};
use crate::terminal_view::{TermTab, TermTabEvent};
use crate::text_input::TextInput;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    Terminal,
    Overview,
    CustomTabs,
}

#[derive(Clone)]
struct DraggedTab {
    index: usize,
}

#[derive(Clone)]
struct DraggedCustomEntry {
    id: u64,
}

struct CustomizeState {
    tab_id: u64,
    name_input: Entity<TextInput>,
    command_input: Entity<TextInput>,
}

enum CloseConfirm {
    Tab(usize),
    Window,
}

pub struct TermWindow {
    pub id: u64,
    focus_handle: FocusHandle,
    tabs: Vec<Entity<TermTab>>,
    active_index: usize,
    previous_tab_id: Option<u64>,
    tab_subscriptions: Vec<(u64, Subscription)>,
    view_mode: ViewMode,
    menu_open: bool,
    customize: Option<CustomizeState>,
    selected_custom_ids: HashSet<u64>,
    close_confirm: Option<CloseConfirm>,
    force_close: bool,
    bell_flash: bool,
    bell_generation: u64,
    scheme: PaletteScheme,
}

impl TermWindow {
    pub fn new(id: u64, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let scheme = cx.global::<AppState>().scheme_for(window.appearance());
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

        Self {
            id,
            focus_handle,
            tabs: Vec::new(),
            active_index: 0,
            previous_tab_id: None,
            tab_subscriptions: Vec::new(),
            view_mode: ViewMode::Terminal,
            menu_open: false,
            customize: None,
            selected_custom_ids: HashSet::new(),
            close_confirm: None,
            force_close: false,
            bell_flash: false,
            bell_generation: 0,
            scheme,
        }
    }

    pub fn open_initial_tab(
        &mut self,
        command: Option<Vec<String>>,
        cwd: Option<String>,
        title: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.new_tab(
            command.as_deref(),
            cwd.as_deref(),
            None,
            true,
            window,
            cx,
        );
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

    fn is_custom_entry_open(&self, entry_id: u64, cx: &Context<Self>) -> bool {
        self.has_custom_entry(entry_id, cx)
            || cx.global::<AppState>().is_entry_open_excluding(
                entry_id,
                Some(cx.entity_id()),
                cx,
            )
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
        let inherited_cwd = cwd.map(str::to_string).or_else(|| {
            self.current_tab()
                .map(|t| t.read(cx).current_directory().to_string_lossy().into_owned())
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
        match event {
            TermTabEvent::TitleChanged | TermTabEvent::StateChanged => {
                if self.current_tab().is_some_and(|t| t.read(cx).id == tab_id) {
                    self.update_window_title(window, cx);
                }
                cx.notify();
            }
            TermTabEvent::Bell => {
                let is_active_tab = self.current_tab().is_some_and(|t| t.read(cx).id == tab_id);
                if is_active_tab && window.is_window_active() {
                    self.trigger_bell_flash(cx);
                } else {
                    entity.update(cx, |t, _| t.needs_attention = true);
                    cx.notify();
                }
            }
            TermTabEvent::Closed => {
                if let Some(idx) = self.tabs.iter().position(|t| t.read(cx).id == tab_id) {
                    self.finalize_close_tab(idx, window, cx);
                }
            }
            TermTabEvent::NewTab => {
                self.new_tab(None, None, None, false, window, cx);
            }
            TermTabEvent::NewWindow => {
                let cwd = self
                    .current_tab()
                    .map(|t| t.read(cx).current_directory().to_string_lossy().into_owned());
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
        let tab = self.tabs[idx].clone();
        tab.update(cx, |t, _| t.needs_attention = false);
        self.focus_active_terminal(window, cx);
        self.update_window_title(window, cx);
        cx.notify();
    }

    fn focus_active_terminal(&self, window: &mut Window, cx: &mut gpui::App) {
        if self.view_mode == ViewMode::Terminal
            && self.customize.is_none()
            && self.close_confirm.is_none()
            && let Some(tab) = self.current_tab()
        {
            let focus = tab.read(cx).focus_handle.clone();
            focus.focus(window, cx);
        }
    }

    fn update_window_title(&self, window: &mut Window, cx: &gpui::App) {
        if let Some(tab) = self.current_tab() {
            window.set_window_title(&tab.read(cx).window_title);
        } else {
            window.set_window_title("Velocitty");
        }
    }

    fn request_close_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(idx) else {
            return;
        };
        let t = tab.read(cx);
        if t.closing {
            return;
        }
        if t.session_state.kind != SessionKind::Idle && !t.shell_exited {
            self.close_confirm = Some(CloseConfirm::Tab(idx));
            cx.notify();
            return;
        }
        self.finalize_close_tab(idx, window, cx);
    }

    fn finalize_close_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(idx);
        let tab_id = tab.read(cx).id;
        self.tab_subscriptions.retain(|(id, _)| *id != tab_id);

        let entry_id_and_snap = tab.update(cx, |t, _| {
            t.closing = true;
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

        if let Some(cust) = &self.customize
            && cust.tab_id == tab_id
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
        for tab in &self.tabs {
            tab.update(cx, |t, _| {
                t.closing = true;
                t.backend.hangup();
            });
        }
    }

    pub fn record_all_tabs(&mut self, cx: &mut Context<Self>) {
        for tab in self.tabs.iter().rev() {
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

    fn handle_window_close_request(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.force_close {
            return true;
        }
        let has_busy = self
            .tabs
            .iter()
            .any(|t| t.read(cx).session_state.kind != SessionKind::Idle);
        if !has_busy {
            self.record_all_tabs(cx);
            for tab in &self.tabs {
                tab.update(cx, |t, _| {
                    t.closing = true;
                    t.backend.hangup();
                });
            }
            return true;
        }
        self.close_confirm = Some(CloseConfirm::Window);
        cx.notify();
        false
    }

    pub fn apply_appearance(&mut self, appearance: gpui::WindowAppearance, cx: &mut Context<Self>) {
        let scheme = cx.global::<AppState>().scheme_for(appearance);
        self.scheme = scheme.clone();
        for tab in &self.tabs {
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
        for tab in &self.tabs {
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
            for tab in &self.tabs {
                tab.update(cx, |t, cx| t.apply_scheme(next.clone(), cx));
            }
        }
    }

    fn zoom_step(&mut self, step: i32, cx: &mut Context<Self>) {
        let next_zoom = {
            let state = cx.global_mut::<AppState>();
            let z = state.settings.next_zoom(step);
            state.settings.zoom = z;
            z
        };
        notify_all_windows_settings(cx);
        if let Some(tab) = self.current_tab().cloned() {
            tab.update(cx, |t, cx| {
                t.show_hud(format!("{}%", (next_zoom * 100.0).round() as i32), cx);
            });
        }
    }

    fn save_tab_customization(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter().find(|t| t.read(cx).id == tab_id).cloned() else {
            return;
        };
        let (should_save, eid, snap) = tab.update(cx, |t, _| {
            let should = t.custom_entry_id.is_some()
                || t.custom_title.is_some()
                || t.custom_color.is_some()
                || t.run_command.is_some()
                || t.startup;
            (should, t.custom_entry_id, t.snapshot())
        });
        if should_save {
            let new_id = cx
                .global_mut::<AppState>()
                .custom_tabs
                .save_open(eid, snap);
            tab.update(cx, |t, _| t.custom_entry_id = Some(new_id));
            notify_all_windows_custom_tabs(cx);
        }
    }

    fn open_customize_for_tab(
        &mut self,
        tab_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(existing) = &self.customize
            && existing.tab_id == tab_id
        {
            self.customize = None;
            self.focus_active_terminal(window, cx);
            cx.notify();
            return;
        }
        let Some(tab) = self.tabs.iter().find(|t| t.read(cx).id == tab_id).cloned() else {
            return;
        };
        let (title_val, cmd_val) = {
            let t = tab.read(cx);
            (
                t.custom_title.clone().unwrap_or_default(),
                t.run_command.clone().unwrap_or_default(),
            )
        };
        let weak = cx.weak_entity();
        let fg = self.scheme.titlebar_text.to_hsla();
        let bg = self.scheme.background.to_hsla();
        let border = self.scheme.titlebar_text.to_rgba(0.22);
        let focus_border = self.scheme.remote.to_hsla();

        let name_input = cx.new(|cx| {
            let mut input = TextInput::new(tr("Name"), cx).with_text(title_val);
            input.apply_colors(fg, bg, border, focus_border);
            input
                .on_change({
                    let weak = weak.clone();
                    move |text, _, cx| {
                        let text = text.to_string();
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(tab) =
                                this.tabs.iter().find(|t| t.read(cx).id == tab_id).cloned()
                            {
                                tab.update(cx, |t, cx| {
                                    t.custom_title = if text.trim().is_empty() {
                                        None
                                    } else {
                                        Some(text)
                                    };
                                    t.recompute_titles(cx);
                                });
                                this.save_tab_customization(tab_id, cx);
                                cx.notify();
                            }
                        });
                    }
                })
                .on_submit({
                    let weak = weak.clone();
                    move |_, _, window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.customize = None;
                            this.focus_active_terminal(window, cx);
                            cx.notify();
                        });
                    }
                })
                .on_escape({
                    let weak = weak.clone();
                    move |window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.customize = None;
                            this.focus_active_terminal(window, cx);
                            cx.notify();
                        });
                    }
                })
        });

        let command_input = cx.new(|cx| {
            let mut input = TextInput::new(tr("Command to run"), cx).with_text(cmd_val);
            input.apply_colors(fg, bg, border, focus_border);
            input
                .on_change({
                    let weak = weak.clone();
                    move |text, _, cx| {
                        let text = text.trim().to_string();
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(tab) =
                                this.tabs.iter().find(|t| t.read(cx).id == tab_id).cloned()
                            {
                                tab.update(cx, |t, _| {
                                    t.run_command = if text.is_empty() { None } else { Some(text) };
                                });
                                this.save_tab_customization(tab_id, cx);
                                cx.notify();
                            }
                        });
                    }
                })
                .on_submit({
                    let weak = weak.clone();
                    move |_, _, window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.customize = None;
                            this.focus_active_terminal(window, cx);
                            cx.notify();
                        });
                    }
                })
                .on_escape({
                    let weak = weak.clone();
                    move |window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.customize = None;
                            this.focus_active_terminal(window, cx);
                            cx.notify();
                        });
                    }
                })
        });

        let focus = name_input.read(cx).focus_handle.clone();
        self.menu_open = false;
        self.customize = Some(CustomizeState {
            tab_id,
            name_input,
            command_input,
        });
        focus.focus(window, cx);
        cx.notify();
    }

    fn toggle_custom_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view_mode == ViewMode::CustomTabs {
            self.view_mode = ViewMode::Terminal;
            self.focus_active_terminal(window, cx);
        } else if !cx.global::<AppState>().custom_tabs.entries.is_empty() {
            self.view_mode = ViewMode::CustomTabs;
            self.menu_open = false;
            self.customize = None;
            self.selected_custom_ids.clear();
        }
        cx.notify();
    }

    fn toggle_overview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view_mode == ViewMode::Overview {
            self.view_mode = ViewMode::Terminal;
            self.focus_active_terminal(window, cx);
        } else {
            self.view_mode = ViewMode::Overview;
            self.menu_open = false;
            self.customize = None;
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
        if event.keystroke.key == "escape" {
            if self.close_confirm.is_some() {
                self.close_confirm = None;
                self.focus_active_terminal(window, cx);
                cx.notify();
                return;
            }
            if self.customize.is_some() {
                self.customize = None;
                self.focus_active_terminal(window, cx);
                cx.notify();
                return;
            }
            if self.menu_open {
                self.menu_open = false;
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

    fn render_window_control_buttons(
        &self,
        buttons: &[Option<WindowButton>],
        header_fg: gpui::Hsla,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let controls = window.window_controls();
        let is_maximized = window.is_maximized();
        let win_btn = |id: &'static str, icon_path: &'static str| {
            div()
                .id(id)
                .occlude()
                .h(px(28.0))
                .w(px(28.0))
                .rounded_md()
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(header_fg.opacity(0.14)))
                .child(svg().path(icon_path).size(px(15.0)).text_color(header_fg))
        };
        let mut out = Vec::new();

        for btn in buttons.iter().flatten() {
            match btn {
                WindowButton::Minimize => {
                    if !controls.minimize || !window.is_minimizable() {
                        continue;
                    }
                    out.push(
                        win_btn("win-ctrl-minimize", "icons/window-minimize.svg")
                            .on_click(cx.listener(|_, _, window, _| {
                                window.minimize_window();
                            }))
                            .into_any_element(),
                    );
                }
                WindowButton::Maximize => {
                    if !controls.maximize || !window.is_resizable() {
                        continue;
                    }
                    let icon = if is_maximized {
                        "icons/window-restore.svg"
                    } else {
                        "icons/window-maximize.svg"
                    };
                    out.push(
                        win_btn("win-ctrl-maximize", icon)
                            .on_click(cx.listener(|_, _, window, _| {
                                window.zoom_window();
                            }))
                            .into_any_element(),
                    );
                }
                WindowButton::Close => {
                    out.push(
                        win_btn("win-ctrl-close", "icons/close.svg")
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.handle_window_close_request(window, cx) {
                                    window.remove_window();
                                }
                            }))
                            .into_any_element(),
                    );
                }
            }
        }
        out
    }

    fn render_resize_handles(&self, tiling: Tiling) -> Vec<AnyElement> {
        let edge_size = px(4.0);
        let corner_size = px(8.0);

        let make_handle = |id: &'static str, edge: ResizeEdge, cursor: CursorStyle| {
            div()
                .id(id)
                .occlude()
                .absolute()
                .cursor(cursor)
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(edge);
                })
        };

        let mut handles = Vec::new();
        if !tiling.top {
            handles.push(
                make_handle("win-resize-top", ResizeEdge::Top, CursorStyle::ResizeUpDown)
                    .top_0()
                    .left(corner_size)
                    .right(corner_size)
                    .h(edge_size)
                    .into_any_element(),
            );
        }
        if !tiling.bottom {
            handles.push(
                make_handle(
                    "win-resize-bottom",
                    ResizeEdge::Bottom,
                    CursorStyle::ResizeUpDown,
                )
                .bottom_0()
                .left(corner_size)
                .right(corner_size)
                .h(edge_size)
                .into_any_element(),
            );
        }
        if !tiling.left {
            handles.push(
                make_handle(
                    "win-resize-left",
                    ResizeEdge::Left,
                    CursorStyle::ResizeLeftRight,
                )
                .left_0()
                .top(corner_size)
                .bottom(corner_size)
                .w(edge_size)
                .into_any_element(),
            );
        }
        if !tiling.right {
            handles.push(
                make_handle(
                    "win-resize-right",
                    ResizeEdge::Right,
                    CursorStyle::ResizeLeftRight,
                )
                .right_0()
                .top(corner_size)
                .bottom(corner_size)
                .w(edge_size)
                .into_any_element(),
            );
        }
        if !tiling.top && !tiling.left {
            handles.push(
                make_handle(
                    "win-resize-top-left",
                    ResizeEdge::TopLeft,
                    CursorStyle::ResizeUpLeftDownRight,
                )
                .top_0()
                .left_0()
                .w(corner_size)
                .h(corner_size)
                .into_any_element(),
            );
        }
        if !tiling.top && !tiling.right {
            handles.push(
                make_handle(
                    "win-resize-top-right",
                    ResizeEdge::TopRight,
                    CursorStyle::ResizeUpRightDownLeft,
                )
                .top_0()
                .right_0()
                .w(corner_size)
                .h(corner_size)
                .into_any_element(),
            );
        }
        if !tiling.bottom && !tiling.left {
            handles.push(
                make_handle(
                    "win-resize-bottom-left",
                    ResizeEdge::BottomLeft,
                    CursorStyle::ResizeUpRightDownLeft,
                )
                .bottom_0()
                .left_0()
                .w(corner_size)
                .h(corner_size)
                .into_any_element(),
            );
        }
        if !tiling.bottom && !tiling.right {
            handles.push(
                make_handle(
                    "win-resize-bottom-right",
                    ResizeEdge::BottomRight,
                    CursorStyle::ResizeUpLeftDownRight,
                )
                .bottom_0()
                .right_0()
                .w(corner_size)
                .h(corner_size)
                .into_any_element(),
            );
        }
        handles
    }

    fn render_headerbar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active_tab = self.current_tab().map(|t| t.read(cx));
        let (base_bg, base_fg) = if self.view_mode == ViewMode::Terminal {
            active_tab
                .and_then(|t| t.accent_color())
                .unwrap_or((self.scheme.titlebar, self.scheme.titlebar_text))
        } else {
            (self.scheme.overview_bg, self.scheme.foreground)
        };
        let header_bg = base_bg.to_hsla();
        let header_fg = base_fg.to_hsla();
        let is_running = self.view_mode == ViewMode::Terminal
            && active_tab.is_some_and(|t| t.is_running_highlighted());
        let wash = self.scheme.active_wash();

        let title: SharedString = match self.view_mode {
            ViewMode::Terminal => active_tab
                .map(|t| t.window_title.clone())
                .unwrap_or_else(|| tr("Terminal").into())
                .into(),
            ViewMode::Overview => tr("View All Tabs").into(),
            ViewMode::CustomTabs => tr("Custom Tabs").into(),
        };

        let session_badge = if self.view_mode == ViewMode::Terminal {
            active_tab.and_then(|t| match t.session_state.kind {
                SessionKind::Remote => Some("SSH"),
                SessionKind::Admin => Some("ROOT"),
                _ => None,
            })
        } else {
            None
        };

        let has_custom_tabs = !cx.global::<AppState>().custom_tabs.entries.is_empty();
        let is_mac = cfg!(target_os = "macos");
        let hdr_btn_size = px(if is_mac { 32.0 } else { 30.0 });
        let hdr_icon_size = px(if is_mac { 20.0 } else { 18.0 });
        let tab_count = self.tabs.len();
        let tab_count_label = if tab_count >= 100 {
            "99+".to_string()
        } else {
            format!("{tab_count}")
        };
        let tab_count_font_size = if tab_count >= 100 {
            px(if is_mac { 8.5 } else { 7.5 })
        } else if tab_count >= 10 {
            px(if is_mac { 9.5 } else { 8.5 })
        } else {
            px(if is_mac { 11.5 } else { 10.5 })
        };
        let tab_count_line_height = px(if is_mac { 12.0 } else { 11.0 });
        let is_fullscreen = window.is_fullscreen();
        let is_client_decorated = matches!(window.window_decorations(), Decorations::Client { .. });
        let button_layout = if is_client_decorated && !is_fullscreen {
            cx.button_layout()
        } else {
            None
        };
        let left_win_buttons = button_layout
            .as_ref()
            .map(|l| self.render_window_control_buttons(&l.left, header_fg, window, cx))
            .unwrap_or_default();
        let right_win_buttons = button_layout
            .as_ref()
            .map(|l| self.render_window_control_buttons(&l.right, header_fg, window, cx))
            .unwrap_or_default();
        let left_pad = if is_mac && !is_fullscreen {
            px(78.0)
        } else {
            px(10.0)
        };

        let icon_btn = |id: &'static str, icon_path: &'static str| {
            div()
                .id(id)
                .occlude()
                .h(hdr_btn_size)
                .w(hdr_btn_size)
                .rounded_md()
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(header_fg.opacity(0.14)))
                .child(
                    svg()
                        .path(icon_path)
                        .size(hdr_icon_size)
                        .text_color(header_fg),
                )
        };

        div()
            .id("headerbar")
            .w_full()
            .h(px(40.0))
            .relative()
            .bg(header_bg)
            .border_b_1()
            .border_color(header_fg.opacity(0.10))
            .flex()
            .items_center()
            .justify_between()
            .pl(left_pad)
            .pr_2p5()
            .when(is_running, |d| {
                d.child(div().absolute().inset_0().bg(wash))
            })
            .when(self.bell_flash, |d| {
                d.child(div().absolute().inset_0().bg(wash))
                    .child(div().absolute().inset_0().bg(wash))
            })
            .when(is_client_decorated, |d| {
                d.child(
                    div()
                        .id("hdr-drag-bg")
                        .absolute()
                        .inset_0()
                        .on_mouse_down(MouseButton::Left, |event, window, _| {
                            if event.click_count == 2 {
                                window.zoom_window();
                            } else {
                                window.start_window_move();
                            }
                        })
                        .on_mouse_down(MouseButton::Right, |event, window, _| {
                            window.show_window_menu(event.position);
                        }),
                )
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(!left_win_buttons.is_empty(), |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_0p5()
                                .mr_1()
                                .children(left_win_buttons),
                        )
                    })
                    .when(self.view_mode != ViewMode::Terminal, |d| {
                        d.child(icon_btn("hdr-back", "icons/back.svg").on_click(cx.listener(
                            |this, _, window, cx| {
                                this.view_mode = ViewMode::Terminal;
                                this.focus_active_terminal(window, cx);
                                cx.notify();
                            },
                        )))
                    })
                    .child(icon_btn("hdr-new-tab", "icons/tab-new.svg").on_click(cx.listener(
                        |this, _, window, cx| {
                            this.new_tab(None, None, None, false, window, cx);
                        },
                    )))
                    .when(has_custom_tabs, |d| {
                        d.child(
                            icon_btn("hdr-custom-tabs", "icons/bookmarks.svg")
                                .when(self.view_mode == ViewMode::CustomTabs, |b| {
                                    b.bg(header_fg.opacity(0.18))
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_custom_tabs(window, cx);
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .overflow_hidden()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(header_fg)
                            .truncate()
                            .child(title),
                    )
                    .when_some(session_badge, |d, badge| {
                        d.child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .bg(header_fg.opacity(0.18))
                                .text_xs()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(header_fg)
                                .child(badge),
                        )
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id("hdr-overview")
                            .occlude()
                            .h(hdr_btn_size)
                            .w(hdr_btn_size)
                            .rounded_md()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(self.view_mode == ViewMode::Overview, |b| {
                                b.bg(header_fg.opacity(0.18))
                            })
                            .hover(|s| s.bg(header_fg.opacity(0.14)))
                            .child(
                                div()
                                    .relative()
                                    .size(hdr_icon_size)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        svg()
                                            .path("icons/overview.svg")
                                            .size(hdr_icon_size)
                                            .text_color(header_fg),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(tab_count_font_size)
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .line_height(tab_count_line_height)
                                            .text_color(header_fg)
                                            .child(tab_count_label),
                                    ),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_overview(window, cx);
                            })),
                    )
                    .child(icon_btn("hdr-menu", "icons/menu.svg").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.menu_open = !this.menu_open;
                            this.customize = None;
                            cx.notify();
                        },
                    )))
                    .when(is_fullscreen, |d| {
                        d.child(
                            icon_btn("hdr-unfullscreen", "icons/fullscreen-exit.svg").on_click(
                                cx.listener(|_, _, window, _| {
                                    window.toggle_fullscreen();
                                }),
                            ),
                        )
                    })
                    .when(!right_win_buttons.is_empty(), |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_0p5()
                                .ml_1()
                                .children(right_win_buttons),
                        )
                    }),
            )
    }

    fn render_tab_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tb = self.scheme.titlebar.to_hsla();
        let tf = self.scheme.titlebar_text.to_hsla();
        let wash = self.scheme.active_wash();

        div()
            .id("tab-bar")
            .w_full()
            .h(px(32.0))
            .bg(tb)
            .border_b_1()
            .border_color(tf.opacity(0.10))
            .flex()
            .items_stretch()
            .overflow_hidden()
            .children(self.tabs.iter().enumerate().map(|(idx, entity)| {
                let tab = entity.read(cx);
                let tab_id = tab.id;
                let active = idx == self.active_index;
                let title: SharedString = tab.title.clone().into();
                let startup = tab.startup;
                let attention = tab.needs_attention;
                let accent = tab.accent_color().map(|(bg, _)| bg.to_hsla());
                let running = tab.is_running_highlighted();
                let drag_info = DraggedTab { index: idx };

                div()
                    .id(("tab-item", tab_id))
                    .flex_1()
                    .min_w(px(90.0))
                    .relative()
                    .px_2p5()
                    .cursor_pointer()
                    .bg(if active {
                        self.scheme.background.to_hsla()
                    } else {
                        tb
                    })
                    .hover(|s| s.bg(tf.opacity(0.08)))
                    .border_r_1()
                    .border_color(tf.opacity(0.08))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .when(running, |d| d.child(div().absolute().inset_0().bg(wash)))
                    .when_some(accent, |d, col| {
                        d.child(div().absolute().left_0().right_0().bottom_0().h(px(3.0)).bg(col))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_tab(idx, window, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _, window, cx| {
                            this.request_close_tab(idx, window, cx);
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, _, window, cx| {
                            this.open_customize_for_tab(tab_id, window, cx);
                        }),
                    )
                    .on_drag(drag_info, move |info, pos, _, cx| {
                        let label = title.clone();
                        cx.new(move |_| DragTabPreview {
                            title: label,
                            pos,
                            _idx: info.index,
                        })
                    })
                    .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                        this.move_tab(dragged.index, idx, cx);
                    }))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap_1p5()
                            .overflow_hidden()
                            .when(attention, |d| {
                                d.child(
                                    div()
                                        .w(px(6.0))
                                        .h(px(6.0))
                                        .rounded_full()
                                        .bg(self.scheme.remote.to_hsla()),
                                )
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if active {
                                        self.scheme.foreground.to_hsla()
                                    } else {
                                        tf.opacity(0.8)
                                    })
                                    .font_weight(if startup {
                                        gpui::FontWeight::BOLD
                                    } else {
                                        gpui::FontWeight::NORMAL
                                    })
                                    .truncate()
                                    .child(tab.title.clone()),
                            ),
                    )
                    .child(
                        div()
                            .id(("tab-close", tab_id))
                            .relative()
                            .w(px(18.0))
                            .h(px(18.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|s| s.bg(tf.opacity(0.18)))
                            .child(svg().path("icons/close.svg").size(px(11.0)).text_color(tf))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.request_close_tab(idx, window, cx);
                            })),
                    )
            }))
    }

    fn render_main_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let bg = self.scheme.titlebar.to_hsla();
        let fg = self.scheme.titlebar_text.to_hsla();
        let muted = fg.opacity(0.52);
        let track_bg = fg.opacity(0.07);
        let border = self.scheme.titlebar_text.to_rgba(0.15);
        let hover_bg = self.scheme.titlebar_text.to_rgba(0.10);
        let active_bg = self.scheme.remote.to_hsla();
        let is_mac = cfg!(target_os = "macos");

        let (scheme_mode, zoom) = {
            let s = &cx.global::<AppState>().settings;
            (s.color_scheme, s.zoom)
        };

        let menu_item = |id: &'static str, label: &'static str, shortcut: Option<&'static str>| {
            div()
                .id(id)
                .px_2p5()
                .py_1p5()
                .rounded_md()
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .hover(move |s| s.bg(hover_bg))
                .child(div().text_size(px(13.0)).text_color(fg).child(label))
                .when_some(shortcut, |d, sc| {
                    d.child(div().text_xs().text_color(muted).child(sc))
                })
        };

        div()
            .id("main-menu-popover")
            .absolute()
            .top(px(42.0))
            .right(px(10.0))
            .w(px(if is_mac { 236.0 } else { 258.0 }))
            .p_2()
            .rounded_xl()
            .bg(bg)
            .border_1()
            .border_color(border)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap_1p5()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .p_0p5()
                    .rounded_lg()
                    .bg(track_bg)
                    .flex()
                    .gap_0p5()
                    .children(
                        [
                            (ColorScheme::System, "icons/system-style.svg"),
                            (ColorScheme::Light, "icons/light-style.svg"),
                            (ColorScheme::Dark, "icons/dark-style.svg"),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(idx, (mode, icon))| {
                            let active = scheme_mode == mode;
                            let icon_col = if active {
                                self.scheme.remote_text.to_hsla()
                            } else {
                                fg.opacity(0.85)
                            };
                            div()
                                .id(("menu-scheme", idx))
                                .flex_1()
                                .py_1p5()
                                .rounded_md()
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(active, |d| d.bg(active_bg).shadow_sm())
                                .when(!active, |d| d.hover(|s| s.bg(hover_bg)))
                                .child(svg().path(icon).size(px(14.0)).text_color(icon_col))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.global_mut::<AppState>().settings.color_scheme = mode;
                                    notify_all_windows_settings(cx);
                                }))
                        }),
                    ),
            )
            .child(
                div()
                    .p_0p5()
                    .rounded_lg()
                    .bg(track_bg)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_0p5()
                    .child(
                        div()
                            .id("menu-zoom-out")
                            .w(px(36.0))
                            .py_1()
                            .rounded_md()
                            .hover(|s| s.bg(hover_bg))
                            .cursor_pointer()
                            .text_center()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(fg)
                            .child("−")
                            .on_click(cx.listener(|this, _, _, cx| this.zoom_step(-1, cx))),
                    )
                    .child(
                        div()
                            .id("menu-zoom-reset")
                            .flex_1()
                            .py_1()
                            .rounded_md()
                            .hover(|s| s.bg(hover_bg))
                            .cursor_pointer()
                            .text_center()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(fg)
                            .child(format!("{}%", (zoom * 100.0).round() as i32))
                            .on_click(cx.listener(|this, _, _, cx| this.zoom_step(0, cx))),
                    )
                    .child(
                        div()
                            .id("menu-zoom-in")
                            .w(px(36.0))
                            .py_1()
                            .rounded_md()
                            .hover(|s| s.bg(hover_bg))
                            .cursor_pointer()
                            .text_center()
                            .text_xs()
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(fg)
                            .child("+")
                            .on_click(cx.listener(|this, _, _, cx| this.zoom_step(1, cx))),
                    ),
            )
            .child(div().h(px(1.0)).mx_1().my_0p5().bg(border))
            .child(
                menu_item(
                    "menu-new-tab",
                    tr("New Tab"),
                    Some(if is_mac { "⌘T" } else { "Ctrl+Shift+T" }),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.menu_open = false;
                    this.new_tab(None, None, None, false, window, cx);
                })),
            )
            .child(
                menu_item(
                    "menu-new-win",
                    tr("New Window"),
                    Some(if is_mac { "⌘N" } else { "Ctrl+Shift+N" }),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.menu_open = false;
                    let cwd = this
                        .current_tab()
                        .map(|t| t.read(cx).current_directory().to_string_lossy().into_owned());
                    spawn_new_window(None, cwd, None, cx);
                    cx.notify();
                })),
            )
            .child(div().h(px(1.0)).mx_1().my_0p5().bg(border))
            .child(
                menu_item(
                    "menu-prefs",
                    tr("Preferences"),
                    Some(if is_mac { "⌘," } else { "Ctrl+," }),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.menu_open = false;
                    open_preferences_window(cx);
                    cx.notify();
                })),
            )
            .child(
                menu_item(
                    "menu-shortcuts",
                    tr("Keyboard Shortcuts"),
                    Some(if is_mac { "⌘/" } else { "Ctrl+Shift+?" }),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.menu_open = false;
                    open_shortcuts_window(cx);
                    cx.notify();
                })),
            )
            .child(menu_item("menu-about", tr("About"), None).on_click(cx.listener(
                |this, _, _, cx| {
                    this.menu_open = false;
                    open_about_window(cx);
                    cx.notify();
                },
            )))
    }

    fn render_customize_popover(
        &self,
        cust: &CustomizeState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(tab) = self.tabs.iter().find(|t| t.read(cx).id == cust.tab_id) else {
            return div().into_any_element();
        };
        let tab_read = tab.read(cx);
        let active_color = tab_read.custom_color;
        let startup = tab_read.startup;
        let tab_id = cust.tab_id;

        let bg = self.scheme.titlebar.to_hsla();
        let fg = self.scheme.titlebar_text.to_hsla();
        let muted = fg.opacity(0.6);
        let border = self.scheme.titlebar_text.to_rgba(0.18);
        let accent = self.scheme.remote.to_hsla();

        div()
            .id("customize-popover")
            .absolute()
            .top(px(74.0))
            .left(px(16.0))
            .w(px(290.0))
            .p_3()
            .rounded_lg()
            .bg(bg)
            .border_1()
            .border_color(border)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap_3()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(cust.name_input.clone())
            .child(cust.command_input.clone())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div()
                            .id("cust-color-none")
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded_full()
                            .cursor_pointer()
                            .bg(fg.opacity(0.10))
                            .border_2()
                            .border_color(if active_color.is_none() {
                                fg
                            } else {
                                gpui::transparent_black()
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(svg().path("icons/close.svg").size(px(11.0)).text_color(fg))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(t) =
                                    this.tabs.iter().find(|t| t.read(cx).id == tab_id).cloned()
                                {
                                    t.update(cx, |t, _| t.custom_color = None);
                                    this.save_tab_customization(tab_id, cx);
                                    cx.notify();
                                }
                            })),
                    )
                    .children(CustomColor::ALL.iter().enumerate().map(|(i, color)| {
                        let color = *color;
                        let (swatch, _) = self.scheme.custom_color(color);
                        let selected = active_color == Some(color);
                        div()
                            .id(("cust-swatch", i))
                            .w(px(24.0))
                            .h(px(24.0))
                            .rounded_full()
                            .cursor_pointer()
                            .bg(swatch.to_hsla())
                            .border_2()
                            .border_color(if selected {
                                fg
                            } else {
                                gpui::transparent_black()
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(t) =
                                    this.tabs.iter().find(|t| t.read(cx).id == tab_id).cloned()
                                {
                                    t.update(cx, |t, _| t.custom_color = Some(color));
                                    this.save_tab_customization(tab_id, cx);
                                    cx.notify();
                                }
                            }))
                    })),
            )
            .child(div().h(px(1.0)).bg(border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_xs().text_color(fg).child(tr("Startup Tab")))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(tr("Opens when the terminal launches")),
                            ),
                    )
                    .child(
                        div()
                            .id("cust-startup-switch")
                            .w(px(38.0))
                            .h(px(20.0))
                            .p(px(2.0))
                            .rounded_full()
                            .cursor_pointer()
                            .bg(if startup { accent } else { fg.opacity(0.20) })
                            .flex()
                            .items_center()
                            .when(startup, |d| d.justify_end())
                            .child(div().w(px(16.0)).h(px(16.0)).rounded_full().bg(gpui::white()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(t) =
                                    this.tabs.iter().find(|t| t.read(cx).id == tab_id).cloned()
                                {
                                    t.update(cx, |t, _| t.startup = !startup);
                                    this.save_tab_customization(tab_id, cx);
                                    cx.notify();
                                }
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_overview(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ov_bg = self.scheme.overview_bg.to_hsla();
        let fg = self.scheme.foreground.to_hsla();
        let wash = self.scheme.active_wash();
        let mono = font(crate::config::default_monospace_family());

        div()
            .id("tab-overview")
            .flex_1()
            .size_full()
            .bg(ov_bg)
            .overflow_y_scroll()
            .p_6()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_5()
                    .children(self.tabs.iter().enumerate().map(|(idx, entity)| {
                        let tab = entity.read(cx);
                        let tab_id = tab.id;
                        let active = idx == self.active_index;
                        let (card_bg, card_fg) = tab
                            .accent_color()
                            .map(|(b, f)| (b.to_hsla(), f.to_hsla()))
                            .unwrap_or((self.scheme.background.to_hsla(), fg));
                        let running = tab.is_running_highlighted();
                        let preview = tab.preview_lines(8).join("\n");

                        div()
                            .id(("overview-card", tab_id))
                            .w(px(270.0))
                            .h(px(185.0))
                            .rounded_lg()
                            .overflow_hidden()
                            .relative()
                            .cursor_pointer()
                            .bg(card_bg)
                            .border_2()
                            .border_color(if active {
                                self.scheme.remote.to_hsla()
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
                                            .text_xs()
                                            .font_weight(if tab.startup {
                                                gpui::FontWeight::BOLD
                                            } else {
                                                gpui::FontWeight::SEMIBOLD
                                            })
                                            .text_color(card_fg)
                                            .truncate()
                                            .child(tab.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .id(("ov-close", tab_id))
                                            .w(px(20.0))
                                            .h(px(20.0))
                                            .rounded_full()
                                            .bg(card_fg.opacity(0.15))
                                            .hover(|s| s.bg(card_fg.opacity(0.30)))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                svg()
                                                    .path("icons/close.svg")
                                                    .size(px(10.0))
                                                    .text_color(card_fg),
                                            )
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.request_close_tab(idx, window, cx);
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .p_2p5()
                                    .overflow_hidden()
                                    .font(mono.clone())
                                    .text_size(px(10.0))
                                    .text_color(card_fg.opacity(0.85))
                                    .child(preview),
                            )
                    })),
            )
    }

    fn render_custom_tabs_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ov_bg = self.scheme.overview_bg.to_hsla();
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
                    .pb(px(84.0))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(660.0))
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
                                    .child(div().text_xs().text_color(muted).cursor_move().child("⋮⋮"))
                                    .child(div().w(px(4.0)).h(px(30.0)).rounded_sm().bg(
                                        color_bar.unwrap_or(gpui::transparent_black()),
                                    ))
                                    .child(
                                        div()
                                            .id(("custom-check", eid))
                                            .w(px(18.0))
                                            .h(px(18.0))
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
                                                div()
                                                    .text_xs()
                                                    .text_color(muted)
                                                    .child(subtitle),
                                            ),
                                    )
                                    .child(div().text_xs().text_color(muted).child(tr("Startup Tab")))
                                    .child(
                                        div()
                                            .id(("custom-startup", eid))
                                            .w(px(36.0))
                                            .h(px(20.0))
                                            .p(px(2.0))
                                            .rounded_full()
                                            .cursor_pointer()
                                            .bg(if startup {
                                                accent
                                            } else {
                                                fg.opacity(0.20)
                                            })
                                            .flex()
                                            .items_center()
                                            .when(startup, |d| d.justify_end())
                                            .child(
                                                div()
                                                    .w(px(16.0))
                                                    .h(px(16.0))
                                                    .rounded_full()
                                                    .bg(gpui::white()),
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(tab) = this
                                                    .tabs
                                                    .iter()
                                                    .find(|t| t.read(cx).custom_entry_id == Some(eid))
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
                                            .w(px(24.0))
                                            .h(px(24.0))
                                            .rounded_full()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(fg.opacity(0.12)))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                svg()
                                                    .path("icons/close.svg")
                                                    .size(px(11.0))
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
                    .bottom(px(20.0))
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

    fn render_close_confirm(&self, confirm: &CloseConfirm, cx: &mut Context<Self>) -> impl IntoElement {
        let bg = self.scheme.titlebar.to_hsla();
        let fg = self.scheme.titlebar_text.to_hsla();
        let muted = fg.opacity(0.65);
        let border = fg.opacity(0.16);
        let danger = self.scheme.admin.to_hsla();

        let (heading, busy_indices): (&'static str, Vec<usize>) = match confirm {
            CloseConfirm::Tab(idx) => (tr("Close Tab?"), vec![*idx]),
            CloseConfirm::Window => (
                tr("Close Window?"),
                self.tabs
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.read(cx).session_state.kind != SessionKind::Idle)
                    .map(|(i, _)| i)
                    .collect(),
            ),
        };

        div()
            .id("close-confirm-backdrop")
            .absolute()
            .inset_0()
            .bg(gpui::black().opacity(0.45))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(px(380.0))
                    .p_5()
                    .rounded_xl()
                    .bg(bg)
                    .border_1()
                    .border_color(border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_base()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(fg)
                            .child(heading),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(tr("Some processes are still running.")),
                    )
                    .child(
                        div()
                            .rounded_md()
                            .bg(self.scheme.background.to_hsla())
                            .border_1()
                            .border_color(border)
                            .overflow_hidden()
                            .children(busy_indices.iter().enumerate().filter_map(|(pos, &idx)| {
                                let tab = self.tabs.get(idx)?.read(cx);
                                let label = if !tab.session_state.command_line.is_empty() {
                                    tab.session_state.command_line.clone()
                                } else {
                                    tab.title.clone()
                                };
                                let bar_col = tab
                                    .accent_color()
                                    .map(|(c, _)| c.to_hsla())
                                    .unwrap_or(self.scheme.remote.to_hsla());
                                Some(
                                    div()
                                        .px_3()
                                        .py_2()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .when(pos > 0, |d| d.border_t_1().border_color(border))
                                        .child(div().w(px(3.0)).h(px(16.0)).bg(bar_col))
                                        .child(div().text_xs().text_color(fg).truncate().child(label)),
                                )
                            })),
                    )
                    .child(
                        div()
                            .mt_2()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                div()
                                    .id("confirm-cancel")
                                    .px_4()
                                    .py_1p5()
                                    .rounded_md()
                                    .bg(fg.opacity(0.10))
                                    .hover(|s| s.bg(fg.opacity(0.18)))
                                    .cursor_pointer()
                                    .text_xs()
                                    .text_color(fg)
                                    .child(tr("_Cancel"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.close_confirm = None;
                                        this.focus_active_terminal(window, cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div()
                                    .id("confirm-close")
                                    .px_4()
                                    .py_1p5()
                                    .rounded_md()
                                    .bg(danger)
                                    .cursor_pointer()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(gpui::white())
                                    .child(tr("_Close"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        let action = this.close_confirm.take();
                                        match action {
                                            Some(CloseConfirm::Tab(idx)) => {
                                                this.finalize_close_tab(idx, window, cx);
                                            }
                                            Some(CloseConfirm::Window) => {
                                                this.force_close = true;
                                                this.record_all_tabs(cx);
                                                for tab in &this.tabs {
                                                    tab.update(cx, |t, _| {
                                                        t.closing = true;
                                                        t.backend.hangup();
                                                    });
                                                }
                                                window.remove_window();
                                            }
                                            None => {}
                                        }
                                    })),
                            ),
                    ),
            )
    }
}

struct DragTabPreview {
    title: SharedString,
    pos: gpui::Point<gpui::Pixels>,
    _idx: usize,
}

impl Render for DragTabPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .pl(self.pos.x - px(60.0))
            .pt(self.pos.y - px(14.0))
            .child(
                div()
                    .w(px(130.0))
                    .h(px(28.0))
                    .px_2p5()
                    .rounded_md()
                    .bg(gpui::black().opacity(0.75))
                    .text_color(gpui::white())
                    .text_xs()
                    .flex()
                    .items_center()
                    .justify_center()
                    .shadow_md()
                    .child(self.title.clone()),
            )
    }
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
                    .w(px(90.0))
                    .h(px(24.0))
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

impl Focusable for TermWindow {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TermWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_scheme_with_window(window, cx);
        let show_tab_bar = self.view_mode == ViewMode::Terminal && self.tabs.len() > 1;
        let bg = self.scheme.background.to_hsla();
        let client_tiling = match window.window_decorations() {
            Decorations::Client { tiling }
                if !window.is_fullscreen() && !window.is_maximized() =>
            {
                Some(tiling)
            }
            _ => None,
        };
        let border_col = self.scheme.titlebar_text.to_rgba(0.14);

        div()
            .id(("term-window", self.id))
            .size_full()
            .relative()
            .bg(bg)
            .when_some(client_tiling, |d, tiling| {
                d.border_color(border_col)
                    .when(!tiling.top, |d| d.border_t_1())
                    .when(!tiling.bottom, |d| d.border_b_1())
                    .when(!tiling.left, |d| d.border_l_1())
                    .when(!tiling.right, |d| d.border_r_1())
            })
            .flex()
            .flex_col()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| {
                this.new_tab(None, None, None, false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewWindow, _, cx| {
                let cwd = this
                    .current_tab()
                    .map(|t| t.read(cx).current_directory().to_string_lossy().into_owned());
                spawn_new_window(None, cwd, None, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                this.request_close_tab(this.active_index, window, cx);
            }))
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
            .on_action(cx.listener(|this, _: &ToggleMainMenu, _, cx| {
                this.menu_open = !this.menu_open;
                this.customize = None;
                cx.notify();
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
                if let Some(tab) = this.current_tab().cloned() {
                    tab.update(cx, |t, cx| t.copy_selection(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &PasteAction, _, cx| {
                if let Some(tab) = this.current_tab().cloned() {
                    tab.update(cx, |t, cx| t.paste_clipboard(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &SelectAllAction, _, cx| {
                if let Some(tab) = this.current_tab().cloned() {
                    tab.update(cx, |t, cx| t.select_all(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &FindAction, window, cx| {
                if let Some(tab) = this.current_tab().cloned() {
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
                    if this.menu_open || this.customize.is_some() {
                        this.menu_open = false;
                        this.customize = None;
                        this.focus_active_terminal(window, cx);
                        cx.notify();
                    }
                }),
            )
            .child(self.render_headerbar(window, cx))
            .when(show_tab_bar, |d| d.child(self.render_tab_bar(cx)))
            .child(match self.view_mode {
                ViewMode::Terminal => div()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .when_some(self.current_tab().cloned(), |d, tab| d.child(tab))
                    .into_any_element(),
                ViewMode::Overview => self.render_overview(cx).into_any_element(),
                ViewMode::CustomTabs => self.render_custom_tabs_page(cx).into_any_element(),
            })
            .when(self.menu_open, |d| d.child(self.render_main_menu(cx)))
            .when_some(self.customize.as_ref(), |d, cust| {
                d.child(self.render_customize_popover(cust, cx))
            })
            .when_some(self.close_confirm.as_ref(), |d, confirm| {
                d.child(self.render_close_confirm(confirm, cx))
            })
            .when_some(client_tiling, |d, tiling| {
                d.children(self.render_resize_handles(tiling))
            })
    }
}
