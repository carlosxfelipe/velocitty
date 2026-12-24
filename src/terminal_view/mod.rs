mod agent_activity;
mod context_menu;
mod ime;
mod input;
mod links;
mod render;
mod search;

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::Line;
use alacritty_terminal::term::TermMode;
use gpui::{
    Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, Entity, EventEmitter,
    FocusHandle, Focusable, MouseButton, Pixels, Point, Window, canvas, div, prelude::*, px,
};
use regex::Regex;

use crate::ai::AgentProfile;
use crate::ai::hooks::{ENV_STATUS_FILE, ENV_TAB_ID, cleanup_tab_hook_status, status_file_for_tab};
use crate::app_state::sp;
use crate::config::{CursorBlink, Settings};
use crate::custom_tabs::{CustomTabEntry, CustomTabSnapshot};
use crate::i18n::tr;
#[cfg(not(target_os = "macos"))]
use crate::native_menu::FallbackMenuState;
use crate::palette::{CustomColor, PaletteScheme, RgbColor};
use crate::shell::{
    SessionKind, SessionState, classify_pty, existing_directory, format_with_tilde, shorten_path,
    strip_local_host, untrim_path,
};
use crate::terminal_backend::{BackendEvent, TerminalBackend};
use crate::text_input::TextInput;

pub use agent_activity::{AgentActivity, AiTabLaunch};
use links::{LINK_PATTERN, TermLink};
use render::paint_terminal_frame;

const TERMINAL_MARGIN: f32 = 6.0;
const SETTLE_MS: u64 = 700;
const PROMPT_SETTLE_MS: u64 = 150;
const FIRST_PROMPT_WAIT_MS: u64 = 2000;
const ACTIVITY_STARTUP_GRACE_MS: u64 = 900;
const MAX_LAST_OUTPUT_ROWS: i32 = 10_000;

#[derive(Debug, Clone)]
pub enum TermTabEvent {
    TitleChanged,
    StateChanged,
    Bell,
    ProgramCopied,
    Closed,
    NewTab,
    NewWindow,
    ForkSession,
    ZoomStep(i32),
}

pub struct TermTab {
    pub id: u64,
    pub backend: TerminalBackend,
    pub focus_handle: FocusHandle,
    pub custom_entry_id: Option<u64>,
    pub ai_session_record_id: Option<String>,
    pub agent_profile: Option<AgentProfile>,
    pub agent_session_id: Option<String>,
    pub pinned: bool,
    pub subtopic: Option<String>,
    pub ai_launch_title: Option<String>,
    pub ai_osc_title: Option<String>,
    pub hook_prompt_title: Option<String>,
    pub custom_title: Option<String>,
    pub custom_color: Option<CustomColor>,
    pub run_command: Option<String>,
    pub startup: bool,
    pub last_cwd: String,
    pub auto_title: String,
    pub title: String,
    pub window_title: String,
    pub osc_title: Option<String>,
    pub session_state: SessionState,
    pub activity: AgentActivity,
    hook_status_path: PathBuf,
    hook_status_mtime: Option<SystemTime>,
    hook_activity: Option<AgentActivity>,
    pub needs_attention: bool,
    pub used: bool,
    pub shell_exited: bool,
    pub closing: bool,
    pub last_output: Option<String>,
    command_started_line: Option<i32>,
    last_pty_output_at: Option<Instant>,
    last_user_input_at: Option<Instant>,
    pending_command: Option<String>,
    pending_wakeup_gen: u64,
    pending_draft: Option<String>,
    draft_armed_at: Option<Instant>,
    draft_tui_ready_at: Option<Instant>,
    last_draft_wakeup_at: Option<Instant>,
    settings: Settings,
    scheme: PaletteScheme,
    created_at: Instant,
    last_size: (u16, u16),
    pub(crate) hud_text: Option<String>,
    hud_generation: u64,
    cursor_blink_on: bool,
    is_selecting: bool,
    selection_drag_pos: Option<Point<Pixels>>,
    selection_scroll_active: bool,
    selection_scroll_gen: u64,
    mouse_pressed_button: Option<u8>,
    last_mouse_cell: Option<(usize, usize)>,
    last_reported_focus: Option<bool>,
    last_bounds: Option<Bounds<Pixels>>,
    last_cell_size: (Pixels, Pixels),
    search_open: bool,
    search_input: Entity<TextInput>,
    search_error: bool,
    last_searched: String,
    hovered_link: Option<TermLink>,
    link_regex: Regex,
    #[cfg(not(target_os = "macos"))]
    fallback_context_menu: Option<FallbackMenuState<Self>>,
    ime_marked_text: Option<String>,
}

impl EventEmitter<TermTabEvent> for TermTab {}

impl TermTab {
    pub fn new(
        id: u64,
        settings: Settings,
        scheme: PaletteScheme,
        command: Option<&[String]>,
        cwd: Option<&str>,
        restore: Option<&CustomTabEntry>,
        ai_launch: Option<AiTabLaunch>,
        cx: &mut Context<Self>,
    ) -> Result<Self, String> {
        let started_with_command = command.is_some();
        let runs_startup = !started_with_command && restore.is_none() && ai_launch.is_none();
        let effective_cwd = restore
            .map(|r| r.cwd.as_str())
            .or(cwd)
            .map(|p| existing_directory(Some(p)));
        let cwd_str = effective_cwd
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| existing_directory(None).to_string_lossy().into_owned());

        let hook_status_path = status_file_for_tab(id);
        cleanup_tab_hook_status(&hook_status_path);
        let tab_id_str = id.to_string();
        let status_path_str = hook_status_path.to_string_lossy().into_owned();
        let extra_env: Vec<(&str, &str)> = if settings.ai_enabled {
            vec![
                (ENV_TAB_ID, tab_id_str.as_str()),
                (ENV_STATUS_FILE, status_path_str.as_str()),
            ]
        } else {
            Vec::new()
        };

        let backend =
            TerminalBackend::spawn(&settings, &scheme, command, Some(&cwd_str), &extra_env)?;

        let mut custom_title = restore.and_then(|r| r.title.clone());
        let mut custom_color = restore.and_then(|r| r.custom_color());
        let run_command = restore.and_then(|r| r.run.clone());
        let startup = restore.is_some_and(|r| r.startup);
        let custom_entry_id = restore.map(|r| r.id);

        let agent_profile = ai_launch.as_ref().map(|a| a.agent);
        let ai_session_record_id = ai_launch.as_ref().and_then(|a| a.session_record_id.clone());
        let agent_session_id = ai_launch.as_ref().and_then(|a| a.agent_session_id.clone());
        let pinned = ai_launch.as_ref().is_some_and(|a| a.pinned);
        let subtopic = ai_launch.as_ref().and_then(|a| a.subtopic.clone());
        let ai_launch_title = ai_launch.as_ref().and_then(|a| a.title.clone());
        if let Some(launch) = &ai_launch {
            if custom_title.is_none() {
                custom_title = launch.custom_title.clone();
            }
            if custom_color.is_none() {
                custom_color = launch.custom_color;
            }
        }
        let pending_draft = ai_launch
            .as_ref()
            .and_then(|a| a.draft.clone())
            .filter(|s| !s.is_empty());

        let pending_command = if let Some(launch) = ai_launch {
            Some(launch.command)
        } else if let Some(run) = run_command.as_deref().filter(|s| !s.is_empty()) {
            Some(run.to_string())
        } else if runs_startup && !settings.startup_command.trim().is_empty() {
            Some(settings.startup_command.trim().to_string())
        } else {
            None
        };

        let weak = cx.weak_entity();
        let search_input = cx.new(|cx| {
            let mut input = TextInput::new(tr("Search"), cx);
            input.apply_colors(
                scheme.titlebar_text.to_hsla(),
                scheme.background.to_hsla(),
                scheme.titlebar_text.to_rgba(0.22),
                scheme.remote.to_hsla(),
            );
            input
                .on_change({
                    let weak = weak.clone();
                    move |text, _, cx| {
                        let text = text.to_string();
                        let _ = weak.update(cx, |this, cx| {
                            if text.is_empty() {
                                this.search_error = false;
                                this.last_searched.clear();
                                this.backend.clear_selection();
                                this.sync_search_input_error(cx);
                                cx.notify();
                            } else {
                                this.perform_search(&text, true, cx);
                            }
                        });
                    }
                })
                .on_submit({
                    let weak = weak.clone();
                    move |text, shift, _, cx| {
                        let text = text.to_string();
                        let _ = weak.update(cx, |this, cx| {
                            this.perform_search(&text, !shift, cx);
                        });
                    }
                })
                .on_escape({
                    let weak = weak.clone();
                    move |window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.close_search(window, cx);
                        });
                    }
                })
        });

        let link_regex = Regex::new(LINK_PATTERN).expect("valid link regex");

        let default_title = format_with_tilde(std::path::Path::new(&cwd_str));
        let mut tab = Self {
            id,
            backend,
            focus_handle: cx.focus_handle(),
            custom_entry_id,
            ai_session_record_id,
            agent_profile,
            agent_session_id,
            pinned,
            subtopic,
            ai_launch_title,
            ai_osc_title: None,
            hook_prompt_title: None,
            custom_title,
            custom_color,
            run_command,
            startup,
            last_cwd: cwd_str,
            auto_title: default_title.clone(),
            title: default_title.clone(),
            window_title: default_title,
            osc_title: None,
            session_state: SessionState::default(),
            activity: AgentActivity::Idle,
            hook_status_path,
            hook_status_mtime: None,
            hook_activity: None,
            needs_attention: false,
            used: false,
            shell_exited: false,
            closing: false,
            last_output: None,
            command_started_line: None,
            last_pty_output_at: None,
            last_user_input_at: None,
            pending_command,
            pending_wakeup_gen: 0,
            pending_draft,
            draft_armed_at: None,
            draft_tui_ready_at: None,
            last_draft_wakeup_at: None,
            last_size: (settings.default_columns, settings.default_rows),
            settings,
            scheme,
            created_at: Instant::now(),
            hud_text: None,
            hud_generation: 0,
            cursor_blink_on: true,
            is_selecting: false,
            selection_drag_pos: None,
            selection_scroll_active: false,
            selection_scroll_gen: 0,
            mouse_pressed_button: None,
            last_mouse_cell: None,
            last_reported_focus: None,
            last_bounds: None,
            last_cell_size: (px(8.0), px(18.0)),
            search_open: false,
            search_input,
            search_error: false,
            last_searched: String::new(),
            hovered_link: None,
            link_regex,
            #[cfg(not(target_os = "macos"))]
            fallback_context_menu: None,
            ime_marked_text: None,
        };
        tab.recompute_titles(cx);
        tab.start_background_tasks(cx);
        Ok(tab)
    }

    fn start_background_tasks(&mut self, cx: &mut Context<Self>) {
        let rx = self.backend.event_rx.clone();
        cx.spawn(async move |weak, cx| {
            while let Ok(first) = rx.recv().await {
                let mut events = vec![first];
                while let Ok(more) = rx.try_recv() {
                    events.push(more);
                }
                let ok = weak.update(cx, |this, cx| {
                    this.handle_backend_events(events, cx);
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();

        // Poll foreground process state (idle / running / remote / admin) & cursor blink
        cx.spawn(async move |weak, cx| {
            let mut tick_count: u64 = 0;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                tick_count += 1;
                let keep_going = weak.update(cx, |this, cx| {
                    if this.closing {
                        return false;
                    }
                    this.poll_process_state(cx);
                    if tick_count % 1 == 0 {
                        this.toggle_cursor_blink(cx);
                    }
                    true
                });
                if !matches!(keep_going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();

        if self.pending_command.is_some() {
            cx.spawn(async move |weak, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(FIRST_PROMPT_WAIT_MS))
                    .await;
                let _ = weak.update(cx, |this, cx| {
                    this.flush_pending_command(true, cx);
                });
            })
            .detach();
        }
    }

    fn toggle_cursor_blink(&mut self, cx: &mut Context<Self>) {
        let should_blink = match self.settings.cursor_blink {
            CursorBlink::Off => false,
            CursorBlink::On | CursorBlink::System => true,
        };
        if should_blink {
            self.cursor_blink_on = !self.cursor_blink_on;
            cx.notify();
        } else if !self.cursor_blink_on {
            self.cursor_blink_on = true;
            cx.notify();
        }
    }

    fn handle_backend_events(&mut self, events: Vec<BackendEvent>, cx: &mut Context<Self>) {
        let mut redraw = false;
        let mut title_changed = false;
        for ev in events {
            match ev {
                BackendEvent::Wakeup => {
                    redraw = true;
                }
                BackendEvent::Bell => {
                    if self.settings.visual_bell {
                        cx.emit(TermTabEvent::Bell);
                    }
                }
                BackendEvent::Title(title) => {
                    if self.settings.ai_enabled
                        && self.settings.ai_adopt_agent_titles
                        && let Some(raw) = title.as_deref()
                        && let Some(inferred) =
                            agent_activity::extract_ai_osc_title(raw, &self.last_cwd)
                    {
                        self.ai_osc_title = Some(inferred);
                    }
                    self.osc_title = title;
                    title_changed = true;
                }
                BackendEvent::ClipboardStore(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    cx.emit(TermTabEvent::ProgramCopied);
                }
                BackendEvent::ChildExited => {
                    self.shell_exited = true;
                    cx.emit(TermTabEvent::Closed);
                    return;
                }
            }
        }
        if title_changed {
            self.recompute_titles(cx);
        }
        if redraw {
            if self.pending_command.is_some() {
                self.pending_wakeup_gen = self.pending_wakeup_gen.wrapping_add(1);
                let wakeup_gen = self.pending_wakeup_gen;
                cx.spawn(async move |weak, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(PROMPT_SETTLE_MS))
                        .await;
                    let _ = weak.update(cx, |this, cx| {
                        if this.pending_wakeup_gen == wakeup_gen {
                            this.flush_pending_command(false, cx);
                        }
                    });
                })
                .detach();
            } else if self.pending_draft.is_some() {
                let now = Instant::now();
                self.last_draft_wakeup_at = Some(now);
                if self.draft_tui_ready_at.is_none()
                    && self
                        .backend
                        .mode()
                        .contains(TermMode::ALT_SCREEN | TermMode::BRACKETED_PASTE)
                {
                    self.draft_tui_ready_at = Some(now);
                }
            }
            if self.created_at.elapsed() >= Duration::from_millis(ACTIVITY_STARTUP_GRACE_MS)
                || self.used
                || self.session_state.kind != SessionKind::Idle
            {
                self.last_pty_output_at = Some(Instant::now());
            }
            if self.settings.scroll_on_output {
                self.backend.scroll_to_bottom();
            }
            self.cursor_blink_on = true;
            self.refresh_activity(cx);
            cx.notify();
        }
    }

    fn poll_process_state(&mut self, cx: &mut Context<Self>) {
        if self.session_state.kind != SessionKind::Remote
            && let Some(cwd) = self.backend.current_cwd()
        {
            let s = cwd.to_string_lossy().into_owned();
            if s != self.last_cwd {
                self.last_cwd = s;
                self.recompute_titles(cx);
            }
        }
        let next_state = classify_pty(self.backend.pty_fd, self.backend.shell_pid);
        if self.settings.ai_enabled
            && self.agent_profile.is_none()
            && next_state.kind == SessionKind::Active
        {
            let cmd_token = next_state
                .command_line
                .split_whitespace()
                .next()
                .and_then(|s| s.rsplit('/').next())
                .unwrap_or_default();
            if let Some(profile) = AgentProfile::parse(cmd_token) {
                self.agent_profile = Some(profile);
            }
        }
        if next_state != self.session_state {
            let prev_kind = self.session_state.kind;
            self.session_state = next_state;
            if prev_kind != SessionKind::Idle && self.session_state.kind == SessionKind::Idle {
                self.capture_last_output();
            }
            self.recompute_titles(cx);
            cx.emit(TermTabEvent::StateChanged);
            cx.notify();
        }
        self.refresh_activity(cx);
    }

    fn capture_last_output(&mut self) {
        let Some(start) = self.command_started_line.take() else {
            return;
        };
        let end = self.backend.cursor_grid_point().line.0 - 1;
        if end >= start {
            let clamped_start = start.max(end - MAX_LAST_OUTPUT_ROWS);
            let text = self.backend.rows_text(Line(clamped_start), Line(end));
            if !text.trim().is_empty() {
                self.last_output = Some(text);
            }
        }
    }

    pub fn apply_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.settings = settings;
        self.backend.apply_settings(&self.settings);
        self.refresh_activity(cx);
        self.recompute_titles(cx);
        cx.notify();
    }

    pub fn apply_scheme(&mut self, scheme: PaletteScheme, cx: &mut Context<Self>) {
        self.scheme = scheme.clone();
        self.backend.set_scheme(scheme);
        self.search_input.update(cx, |input, cx| {
            input.apply_colors(
                self.scheme.titlebar_text.to_hsla(),
                self.scheme.background.to_hsla(),
                self.scheme.titlebar_text.to_rgba(0.22),
                self.scheme.remote.to_hsla(),
            );
            cx.notify();
        });
        cx.notify();
    }

    pub fn recompute_titles(&mut self, cx: &mut Context<Self>) {
        let base = if let Some(osc) = self.osc_title.as_deref().filter(|t| !t.trim().is_empty()) {
            let stripped = strip_local_host(osc);
            if matches!(
                self.session_state.kind,
                SessionKind::Idle | SessionKind::Active
            ) {
                untrim_path(&stripped, self.backend.shell_pid)
            } else {
                stripped
            }
        } else {
            format_with_tilde(std::path::Path::new(&self.last_cwd))
        };

        let suffix = if self.session_state.kind == SessionKind::Active
            && !self.session_state.command_line.is_empty()
        {
            format!(" — {}", self.session_state.command_line)
        } else {
            String::new()
        };

        self.auto_title = format!("{base}{suffix}");
        let inferred_title = (self.settings.ai_enabled && self.settings.ai_adopt_agent_titles)
            .then(|| {
                self.ai_osc_title
                    .as_deref()
                    .or(self.hook_prompt_title.as_deref())
                    .or(self.ai_launch_title.as_deref())
            })
            .flatten()
            .or_else(|| {
                self.settings
                    .ai_enabled
                    .then_some(self.ai_launch_title.as_deref())
                    .flatten()
            });
        let title_override = self.custom_title.as_deref().or(inferred_title);
        self.title = match title_override {
            Some(override_title) => override_title.to_string(),
            None => format!(
                "{}{}",
                shorten_path(&base, self.settings.tab_folders),
                suffix
            ),
        };
        self.window_title = match title_override {
            Some(override_title) => override_title.to_string(),
            None => format!(
                "{}{}",
                shorten_path(&base, self.settings.window_folders),
                suffix
            ),
        };
        cx.emit(TermTabEvent::TitleChanged);
    }

    pub fn accent_color(&self) -> Option<(RgbColor, RgbColor)> {
        if let Some(custom) = self.custom_color {
            return Some(self.scheme.custom_color(custom));
        }
        if self.settings.highlight_sessions {
            match self.session_state.kind {
                SessionKind::Remote => return Some((self.scheme.remote, self.scheme.remote_text)),
                SessionKind::Admin => return Some((self.scheme.admin, self.scheme.admin_text)),
                _ => {}
            }
        }
        None
    }

    pub fn is_running_highlighted(&self) -> bool {
        self.session_state.kind == SessionKind::Active && self.settings.highlight_running
    }

    pub fn current_directory(&self) -> PathBuf {
        if self.session_state.kind != SessionKind::Remote
            && let Some(cwd) = self.backend.current_cwd()
        {
            return cwd;
        }
        PathBuf::from(&self.last_cwd)
    }

    pub fn snapshot(&mut self) -> CustomTabSnapshot {
        let dir = self.current_directory();
        self.last_cwd = dir.to_string_lossy().into_owned();
        CustomTabSnapshot {
            cwd: self.last_cwd.clone(),
            title: self.custom_title.clone(),
            color: self.custom_color.map(|c| c.as_str().to_string()),
            run: self.run_command.clone(),
            startup: self.startup,
        }
    }

    pub fn show_hud(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.show_hud_for(text, Duration::from_millis(1000), cx);
    }

    pub fn show_hud_for(
        &mut self,
        text: impl Into<String>,
        duration: Duration,
        cx: &mut Context<Self>,
    ) {
        self.hud_text = Some(text.into());
        self.hud_generation += 1;
        let generation = self.hud_generation;
        cx.notify();
        cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(duration).await;
            let _ = weak.update(cx, |this, cx| {
                if this.hud_generation == generation {
                    this.hud_text = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn copy_selection(&self, cx: &mut Context<Self>) {
        if let Some(text) = self.backend.selection_text()
            && !text.is_empty()
        {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    pub fn copy_last_output(&self, cx: &mut Context<Self>) {
        if let Some(text) = &self.last_output {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
        }
    }

    pub fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_from_clipboard()
            && let Some(text) = item.text()
        {
            self.paste_text(&text);
            if self.settings.scroll_on_keystroke {
                self.backend.scroll_to_bottom();
            }
            cx.notify();
        }
    }

    pub fn paste_text(&self, text: &str) {
        let bracketed = self.backend.mode().contains(TermMode::BRACKETED_PASTE);
        self.backend
            .write_bytes(&input::paste_payload(text, bracketed));
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.backend.select_all();
        cx.notify();
    }

    pub(super) fn prompt_looks_empty(&self) -> bool {
        if self.session_state.kind != SessionKind::Idle {
            return false;
        }
        let term = self.backend.term.lock();
        let cursor = term.grid().cursor.point;
        let line = &term.grid()[cursor.line];
        for col in cursor.column.0..term.columns() {
            if line[alacritty_terminal::index::Column(col)].c != ' ' {
                return false;
            }
        }
        true
    }

    /// Snapshot first few lines of terminal text for the F4 Tab Overview card.
    pub fn preview_lines(&self, max_lines: usize) -> Vec<String> {
        let term = self.backend.term.lock();
        let rows = term.screen_lines().min(max_lines);
        let last_col = term.last_column();
        let mut out = Vec::with_capacity(rows);
        for r in 0..rows {
            let line = term
                .bounds_to_string(
                    alacritty_terminal::index::Point::new(
                        Line(r as i32),
                        alacritty_terminal::index::Column(0),
                    ),
                    alacritty_terminal::index::Point::new(Line(r as i32), last_col),
                )
                .trim_end()
                .to_string();
            if !line.is_empty() || !out.is_empty() {
                out.push(line);
            }
        }
        out
    }
}

impl Focusable for TermTab {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TermTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity().clone();
        let bg = self
            .scheme
            .background
            .to_rgba(self.settings.effective_window_opacity());
        let fg = self.scheme.foreground.to_hsla();
        let cursor_style = if self.hovered_link.is_some() {
            CursorStyle::PointingHand
        } else {
            CursorStyle::IBeam
        };
        let focused = self.focus_handle.is_focused(window);
        if self.last_reported_focus != Some(focused) {
            self.last_reported_focus = Some(focused);
            if self.backend.mode().contains(TermMode::FOCUS_IN_OUT) {
                self.backend
                    .write_bytes(if focused { b"\x1b[I" } else { b"\x1b[O" });
            }
        }
        let focus_handle = self.focus_handle.clone();
        let paint_entity = entity.clone();

        let root = div()
            .id(("term-tab", self.id))
            .size_full()
            .flex()
            .flex_col()
            .when(!self.settings.window_blur, |d| d.bg(bg))
            .relative()
            .child(
                div()
                    .id("terminal-surface")
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .relative()
                    .p(sp(TERMINAL_MARGIN))
                    .track_focus(&self.focus_handle)
                    .cursor(cursor_style)
                    .on_key_down(cx.listener(Self::on_key_down))
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down_left))
                    .on_mouse_down(MouseButton::Right, cx.listener(Self::on_mouse_down_right))
                    .on_mouse_down(MouseButton::Middle, cx.listener(Self::on_mouse_down_middle))
                    .on_mouse_move(cx.listener(Self::on_mouse_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up_left))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up_left))
                    .on_mouse_up(MouseButton::Right, cx.listener(Self::on_mouse_up_right))
                    .on_mouse_up(MouseButton::Middle, cx.listener(Self::on_mouse_up_middle))
                    .on_scroll(cx.listener(Self::on_scroll_wheel))
                    .on_drop(cx.listener(Self::on_drop_paths))
                    .child(
                        canvas(
                            move |bounds, window, cx| {
                                entity
                                    .update(cx, |this, cx| this.snapshot_frame(bounds, window, cx))
                            },
                            move |bounds, frame, window, cx| {
                                let drag_entity = paint_entity.clone();
                                window.on_mouse_event(
                                    move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                                        if phase != gpui::DispatchPhase::Capture {
                                            return;
                                        }
                                        drag_entity.update(cx, |this, cx| {
                                            if !this.is_selecting {
                                                return;
                                            }
                                            if event.pressed_button != Some(MouseButton::Left) {
                                                this.finish_selection(cx);
                                                return;
                                            }
                                            this.handle_selection_drag(event.position, cx);
                                        });
                                    },
                                );
                                window.handle_input(
                                    &focus_handle,
                                    ElementInputHandler::new(bounds, paint_entity.clone()),
                                    cx,
                                );
                                paint_terminal_frame(bounds, &frame, focused, window, cx);
                            },
                        )
                        .size_full(),
                    )
                    .when_some(self.hud_text.clone(), |d, hud| {
                        d.child(
                            div()
                                .absolute()
                                .right(sp(24.0))
                                .bottom(sp(18.0))
                                .px_2p5()
                                .py_1()
                                .rounded_lg()
                                .bg(self.scheme.background.to_rgba(0.88))
                                .border_1()
                                .border_color(fg.opacity(0.15))
                                .text_xs()
                                .text_color(fg)
                                .child(hud),
                        )
                    }),
            )
            .when(self.search_open, |d| d.child(self.render_search_bar(cx)));

        #[cfg(not(target_os = "macos"))]
        let root = root.when_some(self.fallback_context_menu.as_ref(), |d, menu| {
            d.child(self.render_fallback_context_menu(menu, cx))
        });

        root
    }
}
