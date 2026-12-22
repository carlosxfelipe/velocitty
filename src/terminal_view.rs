use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Boundary, Column, Line, Point as TermPoint, Side};
use alacritty_terminal::selection::SelectionType;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{TermMode, point_to_viewport, viewport_to_point};
use alacritty_terminal::vte::ansi::{
    Color as AnsiColor, CursorShape as AnsiCursorShape, NamedColor,
};
use gpui::{
    Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, Entity, EntityInputHandler,
    EventEmitter, ExternalPaths, FocusHandle, Focusable, Font, FontStyle, FontWeight, Hsla,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    PromptButton, PromptLevel, ScrollDelta, ScrollEvent, SharedString, StrikethroughStyle,
    TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, canvas, div, fill, outline,
    prelude::*, px, svg,
};
use regex::Regex;

use crate::ai::AgentProfile;
use crate::ai::hooks::{
    ENV_STATUS_FILE, ENV_TAB_ID, HookActivityState, cleanup_tab_hook_status, read_tab_hook_status,
    status_file_for_tab,
};
use crate::ai::sessions::supports_fork;
use crate::app_state::{sp, ui_scale};
use crate::config::{CursorBlink, CursorShape, ScrollbarVisibility, Settings, home_dir};
use crate::custom_tabs::{CustomTabEntry, CustomTabSnapshot};
use crate::i18n::tr;
use crate::native_menu::MenuSpecItem;
#[cfg(target_os = "macos")]
use crate::native_menu::show_native_menu;
#[cfg(not(target_os = "macos"))]
use crate::native_menu::{
    FallbackMenuState, MenuTheme, dismiss_active_native_menu, render_fallback_menu, show_popup_menu,
};
use crate::palette::{CustomColor, PaletteScheme, RgbColor};
use crate::shell::{
    SessionKind, SessionState, classify_pty, existing_directory, format_with_tilde,
    quote_shell_path, shorten_path, strip_local_host, untrim_path,
};
use crate::terminal_backend::{BackendEvent, TerminalBackend};
use crate::text_input::TextInput;

const TERMINAL_MARGIN: f32 = 6.0;
const SETTLE_MS: u64 = 700;
const PROMPT_SETTLE_MS: u64 = 150;
const FIRST_PROMPT_WAIT_MS: u64 = 2000;
const AGENT_DRAFT_MIN_READY_MS: u64 = 650;
const AGENT_DRAFT_QUIET_MS: u64 = 350;
const AGENT_DRAFT_MAX_READY_MS: u64 = 1500;
const AGENT_DRAFT_TIMEOUT_MS: u64 = 12_000;
const AGENT_DRAFT_POLL_MS: u64 = 150;
const ACTIVITY_WORKING_WINDOW_MS: u64 = 3_000;
const ACTIVITY_RUN_GAP_MS: u64 = 1_000;
const ACTIVITY_RUN_MIN_MS: u64 = 500;
const ACTIVITY_JUST_SUBMITTED_MS: u64 = 1_500;
const ACTIVITY_STARTUP_GRACE_MS: u64 = 900;
const MAX_LAST_OUTPUT_ROWS: i32 = 10_000;
const MAX_LINK_TEXT_CELLS: usize = 2_048;
const LINK_PATTERN: &str =
    r#"(?i)(?:(?:https?|ftp)://|www\.|mailto:)[^\s<>"'`{}|\\^\[\]]+[^\s<>"'`{}|\\^\[\].,;:!?)]"#;

#[derive(Debug, Clone, PartialEq, Eq)]
struct TermLink {
    uri: String,
    /// The visible text shows a web address on another host.
    misleading: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentActivity {
    Working,
    Waiting,
    Done,
    Error,
    Idle,
}

impl AgentActivity {
    pub fn label_key(self) -> Option<&'static str> {
        match self {
            Self::Working => Some("Working"),
            Self::Waiting => Some("Waiting"),
            Self::Done => Some("Done"),
            Self::Error => Some("Error"),
            Self::Idle => None,
        }
    }
}

impl From<HookActivityState> for AgentActivity {
    fn from(state: HookActivityState) -> Self {
        match state {
            HookActivityState::Working => Self::Working,
            HookActivityState::Waiting => Self::Waiting,
            HookActivityState::Done => Self::Done,
            HookActivityState::Error => Self::Error,
            HookActivityState::Idle => Self::Idle,
        }
    }
}

pub(crate) fn text_looks_like_approval_prompt(screen_tail: &str) -> bool {
    let lower = screen_tail.to_ascii_lowercase();
    [
        "[y/n]",
        "(y/n)",
        "allow ",
        "approve",
        "permission",
        "do you want to",
        "proceed?",
        "continue?",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// When the program last wrote to the terminal, and since when without a pause.
#[derive(Debug, Clone, Copy, Default)]
struct OutputActivity {
    run_started_at: Option<Instant>,
    last_at: Option<Instant>,
}

impl OutputActivity {
    fn record(&mut self, now: Instant) {
        if !self.within(now, ACTIVITY_RUN_GAP_MS) {
            self.run_started_at = Some(now);
        }
        self.last_at = Some(now);
    }

    fn within(&self, now: Instant, window_ms: u64) -> bool {
        self.last_at
            .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(window_ms))
    }

    /// `animates_idle`: the program also redraws in short blinks while it waits, so
    /// only output that keeps coming counts as work.
    fn is_working(&self, now: Instant, animates_idle: bool) -> bool {
        if !animates_idle {
            return self.within(now, ACTIVITY_WORKING_WINDOW_MS);
        }
        self.within(now, ACTIVITY_RUN_GAP_MS)
            && self
                .run_started_at
                .zip(self.last_at)
                .is_some_and(|(start, last)| {
                    last.saturating_duration_since(start)
                        >= Duration::from_millis(ACTIVITY_RUN_MIN_MS)
                })
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn classify_agent_activity(
    hook_activity: Option<AgentActivity>,
    session_kind: SessionKind,
    recent_output: bool,
    has_pending_draft: bool,
    needs_attention: bool,
    used_with_output: bool,
    approval_prompt: bool,
    just_submitted: bool,
) -> AgentActivity {
    if let Some(hook) = hook_activity {
        // Keep persistent Done/Error across Idle shell transitions; only fall back if a
        // foreground agent exits back to Idle while stuck in Working/Waiting.
        if !(session_kind == SessionKind::Idle
            && matches!(hook, AgentActivity::Working | AgentActivity::Waiting))
        {
            return hook;
        }
    }
    match session_kind {
        SessionKind::Idle => {
            if needs_attention {
                AgentActivity::Done
            } else {
                AgentActivity::Idle
            }
        }
        SessionKind::Active | SessionKind::Remote | SessionKind::Admin => {
            if recent_output || has_pending_draft {
                AgentActivity::Working
            } else if approval_prompt {
                AgentActivity::Waiting
            } else if needs_attention || (used_with_output && !just_submitted) {
                AgentActivity::Done
            } else {
                AgentActivity::Idle
            }
        }
    }
}

pub(crate) fn extract_ai_osc_title(raw: &str, cwd: &str) -> Option<String> {
    let stripped: String = raw
        .trim()
        .trim_start_matches(|c: char| {
            ('\u{2800}'..='\u{28FF}').contains(&c)
                || matches!(
                    c,
                    '✳' | '✦' | '✧' | '●' | '○' | '◆' | '▸' | '▶' | '⚡' | ' '
                )
        })
        .trim()
        .to_string();

    if stripped.chars().count() < 2 {
        return None;
    }
    if stripped.starts_with('~')
        || stripped.starts_with('/')
        || stripped.starts_with("./")
        || stripped.starts_with("../")
        || stripped.contains(":~")
        || stripped.contains(":/")
    {
        return None;
    }
    if let Some(base) = Path::new(cwd).file_name().and_then(|n| n.to_str())
        && stripped.eq_ignore_ascii_case(base)
    {
        return None;
    }

    let lower = stripped.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "zsh"
            | "-zsh"
            | "bash"
            | "-bash"
            | "sh"
            | "-sh"
            | "fish"
            | "claude"
            | "claude code"
            | "agy"
            | "antigravity"
            | "copilot"
            | "github copilot"
            | "opencode"
            | "kli"
            | "node"
            | "python"
            | "python3"
            | "velocitty"
    ) {
        return None;
    }

    Some(stripped)
}

#[derive(Debug, Clone)]
pub enum TermTabEvent {
    TitleChanged,
    StateChanged,
    Bell,
    Closed,
    NewTab,
    NewWindow,
    ForkSession,
    ZoomStep(i32),
}

#[derive(Clone)]
struct CellSpan {
    col_start: usize,
    col_end: usize,
    text: String,
    fg: Hsla,
    bold: bool,
    italic: bool,
    underline: bool,
    strikeout: bool,
}

#[derive(Clone)]
struct BgQuad {
    col_start: usize,
    col_end: usize,
    color: Hsla,
}

#[derive(Clone)]
struct RowRenderData {
    row_idx: usize,
    bg_quads: Vec<BgQuad>,
    spans: Vec<CellSpan>,
}

struct RenderFrame {
    rows: usize,
    cell_width: Pixels,
    line_height: Pixels,
    font_size: Pixels,
    font_family: SharedString,
    disable_ligatures: bool,
    window_blur: bool,
    bg_color: Hsla,
    fg_color: Hsla,
    rows_data: Vec<RowRenderData>,
    cursor: Option<(usize, usize, CursorShape, bool)>,
    display_offset: usize,
    history_size: usize,
    scrollbars: ScrollbarVisibility,
    ime_marked_text: Option<String>,
}

pub struct AiTabLaunch {
    pub agent: AgentProfile,
    pub command: String,
    pub draft: Option<String>,
    pub title: Option<String>,
    pub session_record_id: Option<String>,
    pub agent_session_id: Option<String>,
    pub custom_title: Option<String>,
    pub custom_color: Option<CustomColor>,
    pub pinned: bool,
    pub subtopic: Option<String>,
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
    pty_output: OutputActivity,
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
    hud_text: Option<String>,
    hud_generation: u64,
    cursor_blink_on: bool,
    is_selecting: bool,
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
            pty_output: OutputActivity::default(),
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

    fn clear_pending_draft(&mut self) {
        self.pending_draft = None;
        self.draft_armed_at = None;
        self.draft_tui_ready_at = None;
        self.last_draft_wakeup_at = None;
    }

    fn arm_pending_draft(&mut self, cx: &mut Context<Self>) {
        if self.pending_draft.is_none() || self.closing || self.shell_exited {
            return;
        }
        self.draft_armed_at = Some(Instant::now());
        self.draft_tui_ready_at = None;
        self.last_draft_wakeup_at = None;
        cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(AGENT_DRAFT_POLL_MS))
                    .await;
                let keep_waiting = weak.update(cx, |this, cx| this.poll_pending_draft(cx));
                if !matches!(keep_waiting, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Whether the launched agent is on screen and can take a pasted draft.
    fn agent_tui_ready(&self) -> bool {
        let mode = self.backend.mode();
        if !mode.contains(TermMode::BRACKETED_PASTE) {
            return false;
        }
        if mode.contains(TermMode::ALT_SCREEN) {
            return true;
        }
        // Shells turn on bracketed paste too, so an inline TUI also has to be the
        // foreground process, or the draft would land on the shell prompt.
        self.agent_profile.is_some_and(|agent| {
            agent.draws_inline()
                && AgentProfile::from_command_line(
                    &classify_pty(self.backend.pty_fd, self.backend.shell_pid).command_line,
                ) == Some(agent)
        })
    }

    fn poll_pending_draft(&mut self, cx: &mut Context<Self>) -> bool {
        if self.pending_draft.is_none() || self.closing || self.shell_exited {
            self.clear_pending_draft();
            return false;
        }
        if self.pending_command.is_some() {
            return true;
        }
        if self
            .draft_armed_at
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(AGENT_DRAFT_TIMEOUT_MS))
        {
            self.clear_pending_draft();
            return false;
        }
        if self.agent_tui_ready() {
            let now = Instant::now();
            let ready_at = *self.draft_tui_ready_at.get_or_insert(now);
            let ready_elapsed = now.saturating_duration_since(ready_at);
            let quiet_elapsed = self
                .last_draft_wakeup_at
                .map_or(ready_elapsed, |t| now.saturating_duration_since(t));
            let settled = ready_elapsed >= Duration::from_millis(AGENT_DRAFT_MIN_READY_MS)
                && quiet_elapsed >= Duration::from_millis(AGENT_DRAFT_QUIET_MS);
            let timed_max = ready_elapsed >= Duration::from_millis(AGENT_DRAFT_MAX_READY_MS);
            if (settled || timed_max)
                && let Some(draft) = self.pending_draft.take()
            {
                self.draft_armed_at = None;
                self.draft_tui_ready_at = None;
                self.last_draft_wakeup_at = None;
                self.paste_text(&draft);
                self.cursor_blink_on = true;
                cx.notify();
                return false;
            }
        }
        true
    }

    fn flush_pending_command(&mut self, force: bool, cx: &mut Context<Self>) {
        if self.pending_command.is_none() || self.closing || self.shell_exited {
            self.pending_command = None;
            self.clear_pending_draft();
            return;
        }
        if !force
            && classify_pty(self.backend.pty_fd, self.backend.shell_pid).kind != SessionKind::Idle
        {
            return;
        }
        if let Some(cmd) = self.pending_command.take() {
            self.used = true;
            self.last_user_input_at = Some(Instant::now());
            self.clear_terminal_hook_done();
            let line = format!("{cmd}\r");
            self.backend.write_bytes(line.as_bytes());
            self.refresh_activity(cx);
            if self.pending_draft.is_some() {
                self.arm_pending_draft(cx);
            }
        }
    }

    pub fn can_reuse_for_ai_launch(&self, target_cwd: &Path) -> bool {
        if self.shell_exited
            || self.closing
            || self.pending_command.is_some()
            || self.pending_draft.is_some()
            || !self.prompt_looks_empty()
        {
            return false;
        }
        if classify_pty(self.backend.pty_fd, self.backend.shell_pid).kind != SessionKind::Idle {
            return false;
        }
        self.current_directory() == target_cwd
    }

    pub fn inject_ai_launch(&mut self, launch: AiTabLaunch, cx: &mut Context<Self>) {
        if self.closing || self.shell_exited {
            return;
        }
        self.agent_profile = Some(launch.agent);
        if let Some(rec_id) = launch.session_record_id {
            self.ai_session_record_id = Some(rec_id);
        }
        if let Some(sid) = launch.agent_session_id {
            self.agent_session_id = Some(sid);
        }
        if let Some(title) = launch.custom_title {
            self.custom_title = Some(title);
        }
        if let Some(color) = launch.custom_color {
            self.custom_color = Some(color);
        }
        if launch.pinned {
            self.pinned = true;
        }
        if let Some(topic) = launch.subtopic {
            self.subtopic = Some(topic);
        }
        self.ai_launch_title = launch.title;
        self.ai_osc_title = None;
        self.hook_prompt_title = None;
        self.pending_command = None;
        self.pending_draft = launch.draft.filter(|s| !s.is_empty());
        self.used = true;
        self.last_user_input_at = Some(Instant::now());
        self.clear_terminal_hook_done();
        let line = format!("{}\r", launch.command);
        self.backend.write_bytes(line.as_bytes());
        self.recompute_titles(cx);
        self.refresh_activity(cx);
        if self.pending_draft.is_some() {
            self.arm_pending_draft(cx);
        } else {
            self.clear_pending_draft();
        }
        self.cursor_blink_on = true;
        cx.notify();
    }

    fn screen_looks_waiting_for_approval(&self) -> bool {
        let end = self.backend.cursor_grid_point().line.0;
        let start = (end - 7).max(0);
        let tail = self.backend.rows_text(Line(start), Line(end.max(start)));
        text_looks_like_approval_prompt(&tail)
    }

    fn clear_terminal_hook_done(&mut self) {
        if matches!(
            self.hook_activity,
            Some(AgentActivity::Done | AgentActivity::Error)
        ) {
            self.hook_activity = None;
        }
    }

    fn poll_hook_status(&mut self) -> (bool, bool) {
        if !self.settings.ai_enabled {
            return (false, false);
        }
        let Ok(meta) = std::fs::metadata(&self.hook_status_path) else {
            return (false, false);
        };
        let modified = meta.modified().ok();
        if self.hook_status_mtime.is_some() && modified == self.hook_status_mtime {
            return (false, false);
        }
        let mut title_changed = false;
        let mut metadata_changed = false;
        if let Some(payload) = read_tab_hook_status(&self.hook_status_path) {
            self.hook_status_mtime = modified;
            self.hook_activity = Some(payload.state.into());
            if let Some(sid) = payload.session_id
                && self.agent_session_id.as_deref() != Some(sid.as_str())
            {
                self.agent_session_id = Some(sid);
                metadata_changed = true;
            }
            if self.agent_profile.is_none()
                && let Some(hint) = payload.agent_hint.as_deref()
                && let Some(parsed) = AgentProfile::parse(hint)
            {
                self.agent_profile = Some(parsed);
                metadata_changed = true;
            }
            if payload.event.eq_ignore_ascii_case("sessionstart") {
                if self.ai_osc_title.take().is_some() || self.hook_prompt_title.take().is_some() {
                    title_changed = true;
                }
            } else if payload.prompt_title != self.hook_prompt_title {
                self.hook_prompt_title = payload.prompt_title;
                title_changed = true;
            }
        }
        (title_changed, metadata_changed)
    }

    pub fn displayed_activity(&self) -> AgentActivity {
        if self.settings.ai_enabled && self.settings.ai_show_activity {
            self.activity
        } else {
            AgentActivity::Idle
        }
    }

    pub fn refresh_activity(&mut self, cx: &mut Context<Self>) {
        if !self.settings.ai_enabled {
            if self.activity != AgentActivity::Idle {
                self.activity = AgentActivity::Idle;
                cx.emit(TermTabEvent::StateChanged);
                cx.notify();
            }
            return;
        }
        let (title_changed, metadata_changed) = self.poll_hook_status();
        if title_changed {
            self.recompute_titles(cx);
        }
        if metadata_changed {
            cx.emit(TermTabEvent::StateChanged);
        }
        let animates_idle = AgentProfile::from_command_line(&self.session_state.command_line)
            .is_some_and(AgentProfile::animates_idle);
        let recent_output = self.pty_output.is_working(Instant::now(), animates_idle);
        let just_submitted = self
            .last_user_input_at
            .is_some_and(|t| t.elapsed() < Duration::from_millis(ACTIVITY_JUST_SUBMITTED_MS));
        let used_with_output = self.used && self.pty_output.last_at.is_some();
        let approval_prompt = self.session_state.kind != SessionKind::Idle
            && self.screen_looks_waiting_for_approval();
        let next = classify_agent_activity(
            self.hook_activity,
            self.session_state.kind,
            recent_output,
            self.pending_draft.is_some(),
            self.needs_attention,
            used_with_output,
            approval_prompt,
            just_submitted,
        );
        if next != self.activity {
            self.activity = next;
            cx.emit(TermTabEvent::StateChanged);
            cx.notify();
        }
    }

    pub fn cleanup_hook_status(&self) {
        cleanup_tab_hook_status(&self.hook_status_path);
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
                        && let Some(inferred) = extract_ai_osc_title(raw, &self.last_cwd)
                    {
                        self.ai_osc_title = Some(inferred);
                    }
                    self.osc_title = title;
                    title_changed = true;
                }
                BackendEvent::ClipboardStore(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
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
                if self.draft_tui_ready_at.is_none() && self.agent_tui_ready() {
                    self.draft_tui_ready_at = Some(now);
                }
            }
            if self.created_at.elapsed() >= Duration::from_millis(ACTIVITY_STARTUP_GRACE_MS)
                || self.used
                || self.session_state.kind != SessionKind::Idle
            {
                self.pty_output.record(Instant::now());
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
            if let Some(profile) = AgentProfile::from_command_line(&next_state.command_line) {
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
        self.hud_text = Some(text.into());
        self.hud_generation += 1;
        let generation = self.hud_generation;
        cx.notify();
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1000))
                .await;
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
        self.backend.write_bytes(&paste_payload(text, bracketed));
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.backend.select_all();
        cx.notify();
    }

    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(sel) = self.backend.selection_text() {
            let trimmed = sel.trim();
            if !trimmed.is_empty() && !trimmed.contains('\n') {
                let text = trimmed.to_string();
                self.search_input.update(cx, |input, cx| {
                    input.set_text(text, cx);
                });
            }
        }
        self.search_open = true;
        self.search_error = false;
        self.last_searched.clear();
        let focus = self.search_input.read(cx).focus_handle.clone();
        focus.focus(window, cx);
        self.search_input.update(cx, |input, cx| {
            input.error = false;
            input.select_all(cx);
        });
        cx.notify();
    }

    pub fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = false;
        self.search_error = false;
        self.last_searched.clear();
        self.backend.clear_selection();
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn sync_search_input_error(&self, cx: &mut Context<Self>) {
        let search_input = self.search_input.clone();
        let error = self.search_error;
        // Defer so on_change/on_submit callbacks from TextInput don't re-entrantly borrow search_input.
        cx.defer(move |cx| {
            let _ = search_input.update(cx, |input, cx| {
                if input.error != error {
                    input.error = error;
                    cx.notify();
                }
            });
        });
    }

    pub fn perform_search(&mut self, query: &str, backwards: bool, cx: &mut Context<Self>) {
        if query.is_empty() {
            return;
        }
        let mut pattern = if self.settings.search_regex {
            query.to_string()
        } else {
            regex::escape(query)
        };
        if self.settings.search_whole_words {
            pattern = format!(r"\b(?:{pattern})\b");
        }
        if !self.settings.search_match_case {
            pattern = format!("(?i){pattern}");
        }

        let step_from_selection = self.last_searched == query;
        self.last_searched = query.to_string();

        let found = self.backend.search(
            &pattern,
            backwards,
            self.settings.search_wrap,
            step_from_selection,
        );
        if found.is_none() && !step_from_selection {
            self.backend.clear_selection();
        }
        self.search_error = found.is_none();
        self.sync_search_input_error(cx);
        cx.notify();
    }

    fn grid_point_from_mouse(&self, pos: Point<Pixels>) -> Option<(TermPoint, Side, usize, usize)> {
        let bounds = self.last_bounds?;
        let (cell_w, line_h) = self.last_cell_size;
        if cell_w <= px(0.0) || line_h <= px(0.0) {
            return None;
        }
        let rel_x = (pos.x - bounds.left()).max(px(0.0));
        let rel_y = (pos.y - bounds.top()).max(px(0.0));
        let col =
            ((rel_x / cell_w).floor() as usize).min(self.backend.cols.saturating_sub(1) as usize);
        let row =
            ((rel_y / line_h).floor() as usize).min(self.backend.rows.saturating_sub(1) as usize);
        let side = if (rel_x - cell_w * col as f32) < cell_w * 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        let display_offset = self.backend.term.lock().grid().display_offset();
        let term_point = viewport_to_point(display_offset, TermPoint::new(row, Column(col)));
        Some((term_point, side, col, row))
    }

    fn link_at_point(&self, term_point: TermPoint) -> Option<TermLink> {
        let term = self.backend.term.lock();
        let grid = term.grid();
        if term_point.line < term.topmost_line() || term_point.line > term.bottommost_line() {
            return None;
        }
        let line = &grid[term_point.line];
        if let Some(link) = line[term_point.column].hyperlink() {
            let uri = link.uri().to_string();
            if is_allowed_uri(&uri) {
                // Collect the whole visible text of the link, across wrapped rows.
                let step = |mut point: TermPoint, forward: bool| {
                    let mut text = Vec::new();
                    while text.len() < MAX_LINK_TEXT_CELLS {
                        let next = if forward {
                            point.add(&*term, Boundary::Grid, 1)
                        } else {
                            point.sub(&*term, Boundary::Grid, 1)
                        };
                        if next == point || grid[next].hyperlink().as_ref() != Some(&link) {
                            break;
                        }
                        text.push(grid[next].c);
                        point = next;
                    }
                    text
                };
                let mut text: String = step(term_point, false).into_iter().rev().collect();
                text.push(line[term_point.column].c);
                text.extend(step(term_point, true));
                let misleading = is_misleading_link(&text, &uri, &self.link_regex);
                return Some(TermLink { uri, misleading });
            }
        }
        let cols = term.columns();
        let mut row_str = String::with_capacity(cols);
        let mut byte_offsets = Vec::with_capacity(cols);
        for c in 0..cols {
            let ch = line[Column(c)].c;
            byte_offsets.push(row_str.len());
            row_str.push(ch);
        }
        let target_byte = byte_offsets.get(term_point.column.0).copied()?;
        drop(term);
        for mat in self.link_regex.find_iter(&row_str) {
            if target_byte >= mat.start() && target_byte < mat.end() {
                let raw = mat.as_str();
                let uri = if raw.to_ascii_lowercase().starts_with("www.") {
                    format!("http://{raw}")
                } else {
                    raw.to_string()
                };
                if is_allowed_uri(&uri) {
                    return Some(TermLink {
                        uri,
                        misleading: false,
                    });
                }
            }
        }
        extract_local_file_link(&row_str, target_byte, &self.current_directory()).map(|uri| {
            TermLink {
                uri,
                misleading: false,
            }
        })
    }

    fn open_link(&self, link: &TermLink, window: &mut Window, cx: &mut Context<Self>) {
        let (target, message) = if let Some(path) = local_link_path(&link.uri) {
            // Resolve symlinks so the check, the dialog and the open agree.
            let Ok(path) = path.canonicalize() else {
                return;
            };
            let message = (!opens_without_running(&path))
                .then(|| tr("This item may run programs on your computer. Open it anyway?"));
            (path.into_os_string(), message)
        } else if !is_file_uri(&link.uri) && is_allowed_uri(&link.uri) {
            (link.uri.clone().into(), None)
        } else {
            return;
        };
        let message = message.or_else(|| {
            link.misleading.then(|| {
                tr("This link leads to a different address than it shows. Open it anyway?")
            })
        });
        let Some(message) = message else {
            let _ = open::that_detached(target);
            return;
        };

        let answer = window.prompt(
            PromptLevel::Warning,
            &message,
            Some(&printable_target(&target.to_string_lossy())),
            &[
                PromptButton::ok(tr("Open")),
                PromptButton::cancel(tr("Cancel")),
            ],
            cx,
        );
        cx.spawn(async move |_, _| {
            if answer.await == Ok(0) {
                let _ = open::that_detached(target);
            }
        })
        .detach();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(not(target_os = "macos"))]
        if self.fallback_context_menu.is_some() {
            if event.keystroke.key == "escape" {
                self.fallback_context_menu = None;
                cx.notify();
            }
            return;
        }

        let ks = &event.keystroke;
        // Platform command shortcuts on macOS (Cmd+*) are handled by GPUI actions,
        // except Natural Text Editing line shortcuts (Cmd+Left/Right/Backspace/Delete).
        let is_mac_line_edit = cfg!(target_os = "macos")
            && ks.modifiers.platform
            && !ks.modifiers.alt
            && !ks.modifiers.control
            && !ks.modifiers.shift
            && matches!(ks.key.as_str(), "left" | "right" | "backspace" | "delete");
        if cfg!(target_os = "macos") && ks.modifiers.platform && !is_mac_line_edit {
            return;
        }

        let mode = self.backend.mode();
        if let Some(bytes) = encode_keystroke(ks, mode) {
            self.pending_command = None;
            if ks.key == "enter" {
                self.used = true;
                self.last_user_input_at = Some(Instant::now());
                self.clear_terminal_hook_done();
                let line_num = self.backend.cursor_grid_point().line.0;
                self.command_started_line = Some(line_num);
                self.refresh_activity(cx);
            }
            if self.settings.scroll_on_keystroke {
                self.backend.scroll_to_bottom();
            }
            self.cursor_blink_on = true;
            self.backend.write_bytes(&bytes);
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn on_mouse_down_left(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(not(target_os = "macos"))]
        {
            self.fallback_context_menu = None;
            dismiss_active_native_menu(cx);
        }
        self.focus_handle.focus(window, cx);
        let Some((term_point, side, col, row)) = self.grid_point_from_mouse(event.position) else {
            return;
        };

        let link_mod = if cfg!(target_os = "macos") {
            event.modifiers.platform
        } else {
            event.modifiers.control
        };
        if link_mod && let Some(link) = self.link_at_point(term_point) {
            self.open_link(&link, window, cx);
            return;
        }

        let mode = self.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !event.modifiers.shift {
            self.mouse_pressed_button = Some(0);
            self.last_mouse_cell = Some((col, row));
            self.send_mouse_report(0, col, row, true, event.modifiers, mode);
            return;
        }

        if event.modifiers.alt && !mode.contains(TermMode::ALT_SCREEN) {
            let vp_cursor = {
                let term = self.backend.term.lock();
                let content = term.renderable_content();
                point_to_viewport(content.display_offset, content.cursor.point)
                    .map(|vp| (vp.column.0, vp.line))
            };
            if let Some((cursor_col, cursor_row)) = vp_cursor
                && row == cursor_row
                && col != cursor_col
            {
                let app_cursor = mode.contains(TermMode::APP_CURSOR);
                let seq: &[u8] = if col > cursor_col {
                    if app_cursor { b"\x1bOC" } else { b"\x1b[C" }
                } else if app_cursor {
                    b"\x1bOD"
                } else {
                    b"\x1b[D"
                };
                let steps = cursor_col.abs_diff(col).min(256);
                let mut payload = Vec::with_capacity(steps * seq.len());
                for _ in 0..steps {
                    payload.extend_from_slice(seq);
                }
                self.backend.write_bytes(&payload);
                return;
            }
        }

        let sel_ty = match event.click_count {
            2 => SelectionType::Semantic,
            3 => SelectionType::Lines,
            _ => SelectionType::Simple,
        };
        self.is_selecting = true;
        self.backend.start_selection(term_point, side, sel_ty);
        cx.notify();
    }

    fn on_mouse_down_right(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        let mode = self.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE)
            && !event.modifiers.shift
            && let Some((_, _, col, row)) = self.grid_point_from_mouse(event.position)
        {
            #[cfg(not(target_os = "macos"))]
            {
                self.fallback_context_menu = None;
                dismiss_active_native_menu(cx);
            }
            self.mouse_pressed_button = Some(2);
            self.last_mouse_cell = Some((col, row));
            self.send_mouse_report(2, col, row, true, event.modifiers, mode);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let link = self
            .grid_point_from_mouse(event.position)
            .and_then(|(pt, _, _, _)| self.link_at_point(pt));
        let has_selection = self.backend.selection_text().is_some_and(|s| !s.is_empty());
        #[cfg(target_os = "macos")]
        {
            cx.stop_propagation();
            self.open_native_context_menu(event.position, link, has_selection, window, cx);
        }
        #[cfg(not(target_os = "macos"))]
        {
            cx.stop_propagation();
            self.fallback_context_menu = None;
            let theme = MenuTheme::from_scheme(&self.scheme);
            let items = self.build_context_menu_items(link, has_selection);
            show_popup_menu(
                "context-menu",
                event.position,
                false,
                theme,
                items,
                |this, state, cx| {
                    this.fallback_context_menu = Some(state);
                    cx.notify();
                },
                window,
                cx,
            );
        }
    }

    fn on_mouse_up_right(
        &mut self,
        event: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        if self.mouse_pressed_button != Some(2) {
            return;
        }
        self.mouse_pressed_button = None;
        self.last_mouse_cell = None;
        let mode = self.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE)
            && let Some((_, _, col, row)) = self.grid_point_from_mouse(event.position)
        {
            self.send_mouse_report(2, col, row, false, event.modifiers, mode);
        }
    }

    fn on_mouse_down_middle(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(not(target_os = "macos"))]
        {
            self.fallback_context_menu = None;
            dismiss_active_native_menu(cx);
        }
        self.focus_handle.focus(window, cx);
        let mode = self.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE)
            && !event.modifiers.shift
            && let Some((_, _, col, row)) = self.grid_point_from_mouse(event.position)
        {
            self.mouse_pressed_button = Some(1);
            self.last_mouse_cell = Some((col, row));
            self.send_mouse_report(1, col, row, true, event.modifiers, mode);
            return;
        }
        self.paste_clipboard(cx);
        cx.notify();
    }

    fn on_mouse_up_middle(
        &mut self,
        event: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        if self.mouse_pressed_button != Some(1) {
            return;
        }
        self.mouse_pressed_button = None;
        self.last_mouse_cell = None;
        let mode = self.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE)
            && let Some((_, _, col, row)) = self.grid_point_from_mouse(event.position)
        {
            self.send_mouse_report(1, col, row, false, event.modifiers, mode);
        }
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((term_point, side, col, row)) = self.grid_point_from_mouse(event.position) else {
            return;
        };
        if self.is_selecting {
            self.backend.update_selection(term_point, side);
            cx.notify();
            return;
        }

        let mode = self.backend.mode();
        if !event.modifiers.shift {
            if mode.contains(TermMode::MOUSE_DRAG)
                && let Some(btn) = self.mouse_pressed_button
            {
                if self.last_mouse_cell != Some((col, row)) {
                    self.last_mouse_cell = Some((col, row));
                    self.send_mouse_report(btn + 32, col, row, true, event.modifiers, mode);
                }
            } else if mode.contains(TermMode::MOUSE_MOTION)
                && self.last_mouse_cell != Some((col, row))
            {
                self.last_mouse_cell = Some((col, row));
                let btn = self.mouse_pressed_button.map_or(35, |b| b + 32);
                self.send_mouse_report(btn, col, row, true, event.modifiers, mode);
            }
        }

        let link_mod = if cfg!(target_os = "macos") {
            event.modifiers.platform
        } else {
            event.modifiers.control
        };
        let next_link = if link_mod {
            self.link_at_point(term_point)
        } else {
            None
        };
        if next_link != self.hovered_link {
            self.hovered_link = next_link;
            cx.notify();
        }
    }

    fn on_mouse_up_left(
        &mut self,
        event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            self.is_selecting = false;
            if self.settings.copy_on_select {
                self.copy_selection(cx);
            }
            return;
        }
        let was_pressed = self.mouse_pressed_button.take();
        self.last_mouse_cell = None;
        let mode = self.backend.mode();
        if was_pressed == Some(0)
            && mode.intersects(TermMode::MOUSE_MODE)
            && !event.modifiers.shift
            && let Some((_, _, col, row)) = self.grid_point_from_mouse(event.position)
        {
            self.send_mouse_report(0, col, row, false, event.modifiers, mode);
        }
    }

    fn on_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dy = match event.delta {
            ScrollDelta::Lines(delta) => delta.y,
            ScrollDelta::Pixels(delta) => {
                let lh = f32::from(self.last_cell_size.1).max(16.0);
                f32::from(delta.y) / lh
            }
        };
        if dy.abs() < 0.01 {
            return;
        }
        let zoom_mod = if cfg!(target_os = "macos") {
            event.modifiers.platform
        } else {
            event.modifiers.control
        };
        if zoom_mod {
            cx.emit(TermTabEvent::ZoomStep(if dy > 0.0 { 1 } else { -1 }));
            return;
        }

        let mode = self.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE)
            && let Some((_, _, col, row)) = self.grid_point_from_mouse(event.position)
        {
            let btn = if dy > 0.0 { 64 } else { 65 };
            let ticks = dy.abs().round().clamp(1.0, 5.0) as usize;
            for _ in 0..ticks {
                self.send_mouse_report(btn, col, row, true, event.modifiers, mode);
            }
            return;
        }
        if mode.contains(TermMode::ALT_SCREEN) && mode.contains(TermMode::ALTERNATE_SCROLL) {
            let lines = dy.abs().round().max(1.0) as usize;
            let seq = if dy > 0.0 {
                if mode.contains(TermMode::APP_CURSOR) {
                    b"\x1bOA"
                } else {
                    b"\x1b[A"
                }
            } else if mode.contains(TermMode::APP_CURSOR) {
                b"\x1bOB"
            } else {
                b"\x1b[B"
            };
            for _ in 0..lines {
                self.backend.write_bytes(seq);
            }
            return;
        }

        let lines = (dy * 3.0).round() as i32;
        if lines != 0 {
            self.backend.scroll_display(lines);
            cx.notify();
        }
    }

    fn send_mouse_report(
        &self,
        button: u8,
        col: usize,
        row: usize,
        pressed: bool,
        mods: gpui::Modifiers,
        mode: TermMode,
    ) {
        if let Some(seq) = encode_mouse_report(button, col, row, pressed, mods, mode) {
            self.backend.write_bytes(&seq);
        }
    }

    fn on_drop_paths(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.0.is_empty() {
            return;
        }
        let quoted: Vec<String> = paths.0.iter().map(|p| quote_shell_path(p)).collect();
        let mut text = quoted.join(" ");
        if paths.0.len() == 1 && paths.0[0].is_dir() && self.prompt_looks_empty() {
            text = format!("cd {text}");
        }
        self.paste_text(&text);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    fn prompt_looks_empty(&self) -> bool {
        if self.session_state.kind != SessionKind::Idle {
            return false;
        }
        let term = self.backend.term.lock();
        let cursor = term.grid().cursor.point;
        let line = &term.grid()[cursor.line];
        for col in cursor.column.0..term.columns() {
            if line[Column(col)].c != ' ' {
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
                    TermPoint::new(Line(r as i32), Column(0)),
                    TermPoint::new(Line(r as i32), last_col),
                )
                .trim_end()
                .to_string();
            if !line.is_empty() || !out.is_empty() {
                out.push(line);
            }
        }
        out
    }

    fn snapshot_frame(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> RenderFrame {
        let scale = ui_scale(window);
        let font_family: SharedString = self.settings.effective_font_family().to_string().into();
        let mut font_size = px(self.settings.effective_font_size() * scale);
        let regular_font =
            crate::fonts::terminal_font(font_family.as_ref(), self.settings.disable_ligatures);
        let text_system = window.text_system().clone();
        let font_id = text_system.resolve_font(&regular_font);

        let raw_width = text_system
            .advance(font_id, font_size, 'M')
            .map(|s| s.width)
            .unwrap_or_else(|_| font_size * 0.6);
        let mut cell_width = raw_width * self.settings.column_spacing;
        if cfg!(target_os = "linux") {
            let (cell, size) = crate::fonts::snap_cell(
                f32::from(raw_width),
                f32::from(font_size),
                self.settings.column_spacing,
                window.scale_factor(),
            );
            cell_width = px(cell);
            font_size = px(size);
        }
        let cell_width = cell_width.max(px(4.0 * scale));
        let line_height = (font_size * 1.35 * self.settings.line_spacing)
            .ceil()
            .max(px(10.0 * scale));

        let cols = ((bounds.size.width / cell_width).floor() as i32).clamp(2, 400) as u16;
        let rows = ((bounds.size.height / line_height).floor() as i32).clamp(1, 200) as u16;

        self.last_bounds = Some(bounds);
        self.last_cell_size = (cell_width, line_height);

        if (cols, rows) != self.last_size {
            self.last_size = (cols, rows);
            self.backend.resize(
                cols,
                rows,
                f32::from(cell_width).round() as u16,
                f32::from(line_height).round() as u16,
            );
            if self.created_at.elapsed() >= Duration::from_millis(SETTLE_MS) {
                self.show_hud(format!("{cols} × {rows}"), cx);
            }
        }

        let term = self.backend.term.lock();
        let content = term.renderable_content();
        let display_offset = content.display_offset;
        let history_size = term.history_size();
        let screen_lines = term.screen_lines();
        let num_cols = term.columns();

        let mut rows_cells: Vec<Vec<(AnsiColor, AnsiColor, Flags, char, bool)>> =
            vec![Vec::with_capacity(num_cols); screen_lines];

        for indexed in content.display_iter {
            let Some(vp) = point_to_viewport(display_offset, indexed.point) else {
                continue;
            };
            if vp.line >= screen_lines || vp.column.0 >= num_cols {
                continue;
            }
            let selected = content.selection.is_some_and(|sel| {
                sel.contains_cell(&indexed, content.cursor.point, content.cursor.shape)
            });
            let cell = indexed.cell;
            if rows_cells[vp.line].len() <= vp.column.0 {
                rows_cells[vp.line].resize(
                    vp.column.0 + 1,
                    (
                        AnsiColor::Named(NamedColor::Foreground),
                        AnsiColor::Named(NamedColor::Background),
                        Flags::empty(),
                        ' ',
                        false,
                    ),
                );
            }
            rows_cells[vp.line][vp.column.0] = (cell.fg, cell.bg, cell.flags, cell.c, selected);
        }

        let cursor_vp = if content.cursor.shape != AnsiCursorShape::Hidden {
            point_to_viewport(display_offset, content.cursor.point).and_then(|vp| {
                if vp.line < screen_lines && vp.column.0 < num_cols {
                    Some((
                        vp.column.0,
                        vp.line,
                        self.settings.cursor_shape,
                        self.cursor_blink_on || !window.is_window_active(),
                    ))
                } else {
                    None
                }
            })
        } else {
            None
        };
        drop(term);

        let default_bg = self.scheme.background.to_hsla();
        let default_fg = self.scheme.foreground.to_hsla();
        let sel_bg = self.scheme.remote.to_rgba(0.35);
        let bold_is_bright = self.settings.bold_is_bright;

        let mut rows_data = Vec::with_capacity(screen_lines);
        for (row_idx, row_cells) in rows_cells.into_iter().enumerate() {
            let mut bg_quads: Vec<BgQuad> = Vec::new();
            let mut spans: Vec<CellSpan> = Vec::new();

            for (col_idx, (raw_fg, raw_bg, flags, ch, selected)) in
                row_cells.into_iter().enumerate()
            {
                if flags.contains(Flags::WIDE_CHAR_SPACER)
                    || flags.contains(Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                let bold = flags.contains(Flags::BOLD);
                let italic = flags.contains(Flags::ITALIC);
                let underline = flags.intersects(Flags::UNDERLINE | Flags::DOUBLE_UNDERLINE);
                let strikeout = flags.contains(Flags::STRIKEOUT);

                let mut fg = resolve_ansi_color(raw_fg, &self.scheme, bold && bold_is_bright);
                let mut bg = resolve_ansi_color(raw_bg, &self.scheme, false);

                if flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if flags.contains(Flags::DIM) {
                    fg = fg.opacity(0.66);
                }
                if flags.contains(Flags::HIDDEN) {
                    fg = bg;
                }
                if selected {
                    bg = sel_bg;
                }

                if bg != default_bg {
                    if let Some(last) = bg_quads.last_mut()
                        && last.color == bg
                        && last.col_end == col_idx
                    {
                        last.col_end = col_idx + 1;
                    } else {
                        bg_quads.push(BgQuad {
                            col_start: col_idx,
                            col_end: col_idx + 1,
                            color: bg,
                        });
                    }
                }

                let display_ch = if ch == '\0' { ' ' } else { ch };
                let is_space = display_ch == ' ' && !underline && !strikeout;
                if is_space {
                    continue;
                }

                if let Some(last) = spans.last_mut()
                    && last.col_end == col_idx
                    && last.fg == fg
                    && last.bold == bold
                    && last.italic == italic
                    && last.underline == underline
                    && last.strikeout == strikeout
                {
                    last.text.push(display_ch);
                    last.col_end = col_idx + 1;
                } else {
                    let mut text = String::with_capacity(8);
                    text.push(display_ch);
                    spans.push(CellSpan {
                        col_start: col_idx,
                        col_end: col_idx + 1,
                        text,
                        fg,
                        bold,
                        italic,
                        underline,
                        strikeout,
                    });
                }
            }

            rows_data.push(RowRenderData {
                row_idx,
                bg_quads,
                spans,
            });
        }

        RenderFrame {
            rows: screen_lines,
            cell_width,
            line_height,
            font_size,
            font_family,
            disable_ligatures: self.settings.disable_ligatures,
            window_blur: self.settings.window_blur,
            bg_color: self
                .scheme
                .background
                .to_rgba(self.settings.effective_window_opacity()),
            fg_color: default_fg,
            rows_data,
            cursor: cursor_vp,
            display_offset,
            history_size,
            scrollbars: self.settings.scrollbars,
            ime_marked_text: self.ime_marked_text.clone(),
        }
    }

    fn render_search_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tb = self
            .scheme
            .titlebar
            .to_rgba(self.settings.effective_window_opacity());
        let tf = self.scheme.titlebar_text.to_hsla();
        let border = self.scheme.titlebar_text.to_rgba(0.14);
        let active_bg = self.scheme.remote.to_rgba(0.28);
        let idle_bg = self.scheme.titlebar_text.to_rgba(0.08);

        let toggle_chip = |id: &'static str, label: &'static str, active: bool| {
            div()
                .id(id)
                .px_2()
                .py_1()
                .rounded_sm()
                .text_xs()
                .cursor_pointer()
                .bg(if active { active_bg } else { idle_bg })
                .text_color(if active { tf } else { tf.opacity(0.7) })
                .child(label)
        };

        div()
            .w_full()
            .px_2p5()
            .py_1p5()
            .bg(tb)
            .border_t_1()
            .border_color(border)
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().child(self.search_input.clone()))
            .child(
                div()
                    .id("search-prev")
                    .w(sp(26.0))
                    .h(sp(26.0))
                    .rounded_sm()
                    .bg(idle_bg)
                    .hover(|s| s.bg(active_bg))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg().path("icons/up.svg").size(sp(13.0)).text_color(tf))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let q = this.search_input.read(cx).text.clone();
                        this.perform_search(&q, true, cx);
                    })),
            )
            .child(
                div()
                    .id("search-next")
                    .w(sp(26.0))
                    .h(sp(26.0))
                    .rounded_sm()
                    .bg(idle_bg)
                    .hover(|s| s.bg(active_bg))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg().path("icons/down.svg").size(sp(13.0)).text_color(tf))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let q = this.search_input.read(cx).text.clone();
                        this.perform_search(&q, false, cx);
                    })),
            )
            .child(
                toggle_chip("search-case", "Aa", self.settings.search_match_case).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.settings.search_match_case = !this.settings.search_match_case;
                        this.settings.save();
                        this.last_searched.clear();
                        let q = this.search_input.read(cx).text.clone();
                        if !q.is_empty() {
                            this.perform_search(&q, true, cx);
                        } else {
                            cx.notify();
                        }
                    }),
                ),
            )
            .child(
                toggle_chip("search-word", "\\b", self.settings.search_whole_words).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.settings.search_whole_words = !this.settings.search_whole_words;
                        this.settings.save();
                        this.last_searched.clear();
                        let q = this.search_input.read(cx).text.clone();
                        if !q.is_empty() {
                            this.perform_search(&q, true, cx);
                        } else {
                            cx.notify();
                        }
                    }),
                ),
            )
            .child(
                toggle_chip("search-regex", ".*", self.settings.search_regex).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.settings.search_regex = !this.settings.search_regex;
                        this.settings.save();
                        this.last_searched.clear();
                        let q = this.search_input.read(cx).text.clone();
                        if !q.is_empty() {
                            this.perform_search(&q, true, cx);
                        } else {
                            cx.notify();
                        }
                    }),
                ),
            )
            .child(
                toggle_chip("search-wrap", "↻", self.settings.search_wrap).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.settings.search_wrap = !this.settings.search_wrap;
                        this.settings.save();
                        cx.notify();
                    },
                )),
            )
            .child(
                div()
                    .id("search-close")
                    .w(sp(24.0))
                    .h(sp(24.0))
                    .rounded_full()
                    .hover(|s| s.bg(idle_bg))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg().path("icons/close.svg").size(sp(12.0)).text_color(tf))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_search(window, cx);
                    })),
            )
    }

    fn build_context_menu_items(
        &self,
        link: Option<TermLink>,
        has_selection: bool,
    ) -> Vec<MenuSpecItem<Self>> {
        let has_last = self.last_output.is_some();
        let mut items: Vec<MenuSpecItem<Self>> = Vec::new();

        if let Some(link) = link {
            items.push(MenuSpecItem::action(
                tr("Open Link"),
                Some("arrow.up.right.square"),
                "",
                false,
                false,
                true,
                move |this: &mut Self, window, cx| {
                    this.open_link(&link, window, cx);
                },
            ));
            items.push(MenuSpecItem::Divider);
        }

        items.extend([
            MenuSpecItem::action(
                tr("New Tab"),
                Some("plus.square.on.square"),
                "t",
                true,
                false,
                true,
                |_, _, cx| {
                    cx.emit(TermTabEvent::NewTab);
                },
            ),
            MenuSpecItem::action(
                tr("New Window"),
                Some("macwindow.badge.plus"),
                "n",
                true,
                false,
                true,
                |_, _, cx| {
                    cx.emit(TermTabEvent::NewWindow);
                },
            ),
            MenuSpecItem::Divider,
            MenuSpecItem::action(
                tr("Copy"),
                Some("doc.on.doc"),
                "c",
                true,
                false,
                has_selection,
                |this: &mut Self, window, cx| {
                    this.copy_selection(cx);
                    this.focus_handle.focus(window, cx);
                },
            ),
            MenuSpecItem::action(
                tr("Copy Last Output"),
                Some("text.quote"),
                "",
                false,
                false,
                has_last,
                |this: &mut Self, window, cx| {
                    this.copy_last_output(cx);
                    this.focus_handle.focus(window, cx);
                },
            ),
            MenuSpecItem::action(
                tr("Paste"),
                Some("doc.on.clipboard"),
                "v",
                true,
                false,
                true,
                |this: &mut Self, window, cx| {
                    this.paste_clipboard(cx);
                    this.focus_handle.focus(window, cx);
                },
            ),
            MenuSpecItem::Divider,
            MenuSpecItem::action(
                tr("Select All"),
                Some("checkmark.square"),
                "a",
                true,
                false,
                true,
                |this: &mut Self, window, cx| {
                    this.select_all(cx);
                    this.focus_handle.focus(window, cx);
                },
            ),
            MenuSpecItem::action(
                tr("Find…"),
                Some("magnifyingglass"),
                "f",
                true,
                false,
                true,
                |this: &mut Self, window, cx| {
                    this.open_search(window, cx);
                },
            ),
        ]);

        if self.settings.ai_enabled
            && self.settings.ai_save_sessions
            && self.agent_profile.is_some_and(supports_fork)
        {
            items.push(MenuSpecItem::Divider);
            items.push(MenuSpecItem::action(
                tr("Fork AI Session"),
                Some("sparkles"),
                "",
                false,
                false,
                true,
                |_, _, cx| {
                    cx.emit(TermTabEvent::ForkSession);
                },
            ));
        }

        items
    }

    #[cfg(target_os = "macos")]
    fn open_native_context_menu(
        &mut self,
        position: Point<Pixels>,
        link: Option<TermLink>,
        has_selection: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = self.build_context_menu_items(link, has_selection);
        show_native_menu(position, false, items, window, cx);
    }

    #[cfg(not(target_os = "macos"))]
    fn render_fallback_context_menu(
        &self,
        menu: &FallbackMenuState<Self>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        render_fallback_menu(
            menu,
            |this| &mut this.fallback_context_menu,
            |this, window, cx| {
                this.focus_handle.focus(window, cx);
            },
            cx,
        )
    }
}

impl Focusable for TermTab {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TermTab {
    fn write_ime_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if text.is_empty() {
            return;
        }
        self.pending_command = None;
        if self.settings.scroll_on_keystroke {
            self.backend.scroll_to_bottom();
        }
        self.cursor_blink_on = true;
        self.backend.write_bytes(text.as_bytes());
        cx.notify();
    }

    fn ime_utf16_slice(
        s: &str,
        range_utf16: &std::ops::Range<usize>,
    ) -> (std::ops::Range<usize>, String) {
        let mut utf8_start = 0;
        let mut utf8_end = 0;
        let mut utf16_pos = 0;
        for ch in s.chars() {
            if utf16_pos < range_utf16.start {
                utf8_start += ch.len_utf8();
            }
            if utf16_pos < range_utf16.end {
                utf8_end += ch.len_utf8();
            } else {
                break;
            }
            utf16_pos += ch.len_utf16();
        }
        let clamped_start = range_utf16.start.min(utf16_pos);
        let clamped_end = range_utf16.end.min(utf16_pos).max(clamped_start);
        (
            clamped_start..clamped_end,
            s[utf8_start..utf8_end].to_string(),
        )
    }
}

impl EntityInputHandler for TermTab {
    fn text_for_range(
        &mut self,
        range_utf16: std::ops::Range<usize>,
        actual_range: &mut Option<std::ops::Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let marked = self.ime_marked_text.as_deref()?;
        let (clamped, slice) = Self::ime_utf16_slice(marked, &range_utf16);
        actual_range.replace(clamped);
        Some(slice)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let len = self
            .ime_marked_text
            .as_ref()
            .map_or(0, |s| s.encode_utf16().count());
        Some(UTF16Selection {
            range: len..len,
            reversed: false,
        })
    }

    fn set_selected_text_range(
        &mut self,
        _range_utf16: std::ops::Range<usize>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(
            self.ime_marked_text
                .as_ref()
                .map_or(0, |s| s.encode_utf16().count()),
        )
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<std::ops::Range<usize>> {
        self.ime_marked_text
            .as_ref()
            .filter(|s| !s.is_empty())
            .map(|s| 0..s.encode_utf16().count())
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ime_marked_text = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _range_utf16: Option<std::ops::Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ime_marked_text = None;
        self.write_ime_text(new_text, cx);
        window.notify_text_input_changed(&self.focus_handle);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range_utf16: Option<std::ops::Range<usize>>,
        new_text: &str,
        _new_selected_range_utf16: Option<std::ops::Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ime_marked_text = if new_text.is_empty() {
            None
        } else {
            Some(new_text.to_string())
        };
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: std::ops::Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let term_bounds = self.last_bounds.unwrap_or(bounds);
        let (cell_w, line_h) = self.last_cell_size;
        let cursor = self.backend.cursor_grid_point();
        let row = (cursor.line.0.max(0)) as f32;
        let col = cursor.column.0 as f32;
        Some(Bounds::new(
            Point::new(
                term_bounds.left() + cell_w * col,
                term_bounds.top() + line_h * row,
            ),
            gpui::size(cell_w, line_h),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: std::ops::Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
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
            .bg(bg)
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

fn paint_terminal_frame(
    bounds: Bounds<Pixels>,
    frame: &RenderFrame,
    focused: bool,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    if !frame.window_blur {
        window.paint_quad(fill(bounds, frame.bg_color));
    }

    for row in &frame.rows_data {
        let y = bounds.top() + frame.line_height * row.row_idx as f32;
        for quad in &row.bg_quads {
            let x = bounds.left() + frame.cell_width * quad.col_start as f32;
            let w = frame.cell_width * (quad.col_end - quad.col_start) as f32;
            window.paint_quad(fill(
                Bounds::new(Point::new(x, y), gpui::size(w, frame.line_height)),
                quad.color,
            ));
        }

        for span in &row.spans {
            let base_font =
                crate::fonts::terminal_font(frame.font_family.as_ref(), frame.disable_ligatures);
            let mut f = Font {
                weight: if span.bold {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                },
                style: if span.italic {
                    FontStyle::Italic
                } else {
                    FontStyle::Normal
                },
                ..base_font
            };
            if span.bold {
                f = f.bold();
            }
            if span.italic {
                f = f.italic();
            }
            let run = TextRun {
                len: span.text.len(),
                font: f,
                color: span.fg,
                background_color: None,
                underline: span.underline.then_some(UnderlineStyle {
                    thickness: px(1.0),
                    color: Some(span.fg),
                    wavy: false,
                }),
                strikethrough: span.strikeout.then_some(StrikethroughStyle {
                    thickness: px(1.0),
                    color: Some(span.fg),
                }),
            };
            let origin = Point::new(bounds.left() + frame.cell_width * span.col_start as f32, y);
            let shaped = window.text_system().shape_line(
                SharedString::from(span.text.clone()),
                frame.font_size,
                &[run],
                Some(frame.cell_width),
            );
            let _ = shaped.paint(origin, frame.line_height, TextAlign::Left, None, window, cx);
        }
    }

    if let Some((col, row, shape, visible)) = frame.cursor
        && visible
    {
        let cx_pos = bounds.left() + frame.cell_width * col as f32;
        let cy_pos = bounds.top() + frame.line_height * row as f32;
        let cursor_rect = Bounds::new(
            Point::new(cx_pos, cy_pos),
            gpui::size(frame.cell_width, frame.line_height),
        );
        match shape {
            CursorShape::Block => {
                if focused {
                    window.paint_quad(fill(cursor_rect, frame.fg_color.opacity(0.65)));
                } else {
                    window.paint_quad(outline(
                        cursor_rect,
                        frame.fg_color.opacity(0.65),
                        Default::default(),
                    ));
                }
            }
            CursorShape::IBeam => {
                let beam = Bounds::new(
                    Point::new(cx_pos, cy_pos),
                    gpui::size(px(2.0), frame.line_height),
                );
                window.paint_quad(fill(beam, frame.fg_color));
            }
            CursorShape::Underline => {
                let bar = Bounds::new(
                    Point::new(cx_pos, cy_pos + frame.line_height - px(2.0)),
                    gpui::size(frame.cell_width, px(2.0)),
                );
                window.paint_quad(fill(bar, frame.fg_color));
            }
        }
    }

    if let Some(marked) = frame.ime_marked_text.as_deref()
        && !marked.is_empty()
        && let Some((col, row, _, _)) = frame.cursor
    {
        let mx = bounds.left() + frame.cell_width * col as f32;
        let my = bounds.top() + frame.line_height * row as f32;
        let run = TextRun {
            len: marked.len(),
            font: crate::fonts::terminal_font(frame.font_family.as_ref(), frame.disable_ligatures),
            color: frame.fg_color,
            background_color: (!frame.window_blur).then_some(frame.bg_color),
            underline: Some(UnderlineStyle {
                thickness: px(1.0),
                color: Some(frame.fg_color),
                wavy: false,
            }),
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(
            SharedString::from(marked.to_string()),
            frame.font_size,
            &[run],
            Some(frame.cell_width),
        );
        let _ = shaped.paint(
            Point::new(mx, my),
            frame.line_height,
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }

    let show_sb = match frame.scrollbars {
        ScrollbarVisibility::Never => false,
        ScrollbarVisibility::Always => frame.history_size > 0,
        ScrollbarVisibility::System => frame.display_offset > 0,
    };
    if show_sb && frame.history_size > 0 {
        let scale = ui_scale(window);
        let total = (frame.history_size + frame.rows) as f32;
        let view_frac = (frame.rows as f32 / total).clamp(0.05, 1.0);
        let top_frac = ((frame.history_size - frame.display_offset) as f32 / total).clamp(0.0, 1.0);
        let track_h = bounds.size.height;
        let thumb_h = (track_h * view_frac).max(px(20.0 * scale));
        let thumb_y = bounds.top() + (track_h - thumb_h) * (top_frac / (1.0 - view_frac).max(0.01));
        let sb_rect = Bounds::new(
            Point::new(bounds.right() - px(6.0 * scale), thumb_y),
            gpui::size(px(4.0 * scale), thumb_h),
        );
        window.paint_quad(fill(sb_rect, frame.fg_color.opacity(0.32)));
    }
}

fn resolve_ansi_color(color: AnsiColor, scheme: &PaletteScheme, bold_bright: bool) -> Hsla {
    match color {
        AnsiColor::Named(named) => {
            let idx = match named {
                NamedColor::Foreground | NamedColor::BrightForeground => {
                    return scheme.foreground.to_hsla();
                }
                NamedColor::DimForeground => return scheme.foreground.to_rgba(0.66),
                NamedColor::Background => return scheme.background.to_hsla(),
                NamedColor::Cursor => return scheme.foreground.to_hsla(),
                NamedColor::Black => 0,
                NamedColor::Red => 1,
                NamedColor::Green => 2,
                NamedColor::Yellow => 3,
                NamedColor::Blue => 4,
                NamedColor::Magenta => 5,
                NamedColor::Cyan => 6,
                NamedColor::White => 7,
                NamedColor::BrightBlack => 8,
                NamedColor::BrightRed => 9,
                NamedColor::BrightGreen => 10,
                NamedColor::BrightYellow => 11,
                NamedColor::BrightBlue => 12,
                NamedColor::BrightMagenta => 13,
                NamedColor::BrightCyan => 14,
                NamedColor::BrightWhite => 15,
                NamedColor::DimBlack => return scheme.ansi[0].to_rgba(0.66),
                NamedColor::DimRed => return scheme.ansi[1].to_rgba(0.66),
                NamedColor::DimGreen => return scheme.ansi[2].to_rgba(0.66),
                NamedColor::DimYellow => return scheme.ansi[3].to_rgba(0.66),
                NamedColor::DimBlue => return scheme.ansi[4].to_rgba(0.66),
                NamedColor::DimMagenta => return scheme.ansi[5].to_rgba(0.66),
                NamedColor::DimCyan => return scheme.ansi[6].to_rgba(0.66),
                NamedColor::DimWhite => return scheme.ansi[7].to_rgba(0.66),
            };
            let adjusted = if bold_bright && idx < 8 { idx + 8 } else { idx };
            scheme.ansi[adjusted].to_hsla()
        }
        AnsiColor::Indexed(idx) => indexed_color(idx, scheme, bold_bright),
        AnsiColor::Spec(rgb) => RgbColor::new(rgb.r, rgb.g, rgb.b).to_hsla(),
    }
}

fn indexed_color(idx: u8, scheme: &PaletteScheme, bold_bright: bool) -> Hsla {
    let adjusted = if bold_bright && idx < 8 { idx + 8 } else { idx };
    scheme.indexed_rgb(adjusted).to_hsla()
}

fn is_allowed_uri(uri: &str) -> bool {
    let lower = uri.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("ftp://")
        || lower.starts_with("mailto:")
        || lower.starts_with("file://")
}

fn is_file_uri(uri: &str) -> bool {
    uri.get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file://"))
}

/// Existing local path a `file://` link points to, without line/column suffixes.
fn local_link_path(uri: &str) -> Option<PathBuf> {
    if !is_file_uri(uri) {
        return None;
    }
    let raw_path = &uri[7..];
    let decoded = raw_path
        .split('#')
        .next()
        .unwrap_or(raw_path)
        .replace("%20", " ");
    let candidate = PathBuf::from(&decoded);
    if candidate.exists() {
        return Some(candidate);
    }
    let stripped = PathBuf::from(strip_line_col_suffix(&decoded)?);
    stripped.exists().then_some(stripped)
}

/// Whether the system opens `path` in a viewer or editor instead of running it.
/// Anything not known to be passive returns `false`, so the user is asked first.
fn opens_without_running(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    let ext = path
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase());
    if meta.is_dir() {
        // macOS bundles (.app, .workflow, ...) are directories too.
        return ext.is_none() && !path.join("Contents").exists();
    }
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 != 0 {
            return false;
        }
    }
    let Some(ext) = ext else {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        return matches!(
            name.as_ref(),
            "README"
                | "LICENSE"
                | "COPYING"
                | "CHANGELOG"
                | "AUTHORS"
                | "Makefile"
                | "Dockerfile"
                | ".gitignore"
                | ".gitattributes"
                | ".editorconfig"
        );
    };
    match ext.as_str() {
        // Text and data
        "txt" | "md" | "markdown" | "rst" | "adoc" | "log" | "csv" | "tsv" | "json" | "jsonc"
        | "jsonl" | "toml" | "yaml" | "yml" | "xml" | "ini" | "cfg" | "conf" | "lock" | "po"
        | "diff" | "patch" | "tex" | "sql" | "graphql" | "proto"
        // Source code
        | "rs" | "c" | "h" | "cc" | "cpp" | "cxx" | "hh" | "hpp" | "m" | "mm" | "go" | "java"
        | "kt" | "kts" | "swift" | "cs" | "scala" | "hs" | "ml" | "ex" | "exs" | "erl" | "zig"
        | "dart" | "ts" | "tsx" | "jsx" | "vue" | "svelte" | "css" | "scss" | "less" | "cmake"
        // Images, documents and media
        | "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "ico" | "heic"
        | "avif" | "pdf" | "mp3" | "wav" | "flac" | "ogg" | "m4a" | "mp4" | "mov" | "webm"
        | "mkv" => true,
        // Windows runs these by default.
        "js" | "mjs" | "cjs" | "rb" | "pl" | "php" | "lua" => !cfg!(windows),
        // Scripts such as .py, .sh and .command may have a runner as their opener.
        _ => false,
    }
}

fn link_host(url: &str) -> Option<String> {
    let rest = match url.split_once("://") {
        Some((_, rest)) => rest,
        None if url.get(..4)?.eq_ignore_ascii_case("www.") => url,
        None => return None,
    };
    let authority = rest.split(['/', '\\', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?.to_ascii_lowercase();
    Some(host.strip_prefix("www.").unwrap_or(&host).to_string())
}

/// Whether the visible text of a link shows a web address on a different host.
fn is_misleading_link(text: &str, uri: &str, link_regex: &Regex) -> bool {
    link_regex
        .find_iter(text)
        .filter_map(|shown| link_host(shown.as_str()))
        .any(|shown| link_host(uri).as_deref() != Some(shown.as_str()))
}

/// Replaces characters that could disguise the target shown in the dialog.
fn printable_target(target: &str) -> String {
    target
        .chars()
        .map(|c| match c {
            '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}'
            | '\u{feff}' => '\u{fffd}',
            c if c.is_control() => '\u{fffd}',
            c => c,
        })
        .collect()
}

pub(crate) fn encode_mouse_report(
    button: u8,
    col: usize,
    row: usize,
    pressed: bool,
    mods: gpui::Modifiers,
    mode: TermMode,
) -> Option<Vec<u8>> {
    let mut cb = button;
    if mods.shift {
        cb |= 4;
    }
    if mods.alt {
        cb |= 8;
    }
    if mods.control {
        cb |= 16;
    }
    let c = col + 1;
    let r = row + 1;

    if mode.contains(TermMode::SGR_MOUSE) {
        let suffix = if pressed { 'M' } else { 'm' };
        return Some(format!("\x1b[<{cb};{c};{r}{suffix}").into_bytes());
    }

    let btn_code = if pressed { cb } else { (cb & !0x03) | 3 };
    if mode.contains(TermMode::UTF8_MOUSE) {
        if c > 2015 || r > 2015 {
            return None;
        }
        let mut out = Vec::with_capacity(12);
        out.extend_from_slice(b"\x1b[M");
        for code in [btn_code as u32 + 32, c as u32 + 32, r as u32 + 32] {
            let ch = char::from_u32(code)?;
            let mut buf = [0u8; 4];
            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
        }
        return Some(out);
    }

    if c < 223 && r < 223 {
        Some(vec![
            27u8,
            b'[',
            b'M',
            btn_code.saturating_add(32),
            (c as u8) + 32,
            (r as u8) + 32,
        ])
    } else {
        None
    }
}

fn strip_line_col_suffix(token: &str) -> Option<&str> {
    let before_frag = token.split('#').next().unwrap_or(token);
    let mut base = before_frag;
    for _ in 0..2 {
        let Some((prefix, tail)) = base.rsplit_once(':') else {
            break;
        };
        if !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()) && !prefix.is_empty() {
            base = prefix;
        } else {
            break;
        }
    }
    (base != token).then_some(base)
}

pub(crate) fn extract_local_file_link(
    row_str: &str,
    target_byte: usize,
    cwd: &Path,
) -> Option<String> {
    if target_byte >= row_str.len() {
        return None;
    }
    let is_delim = |ch: char| {
        ch.is_whitespace()
            || matches!(
                ch,
                '(' | ')' | '[' | ']' | '<' | '>' | '"' | '\'' | ',' | ';' | '`'
            )
    };
    let start = row_str[..=target_byte]
        .char_indices()
        .rev()
        .find(|(_, ch)| is_delim(*ch))
        .map_or(0, |(idx, ch)| idx + ch.len_utf8());
    let end = row_str[target_byte..]
        .char_indices()
        .find(|(_, ch)| is_delim(*ch))
        .map_or(row_str.len(), |(idx, _)| target_byte + idx);
    if start >= end || target_byte < start || target_byte >= end {
        return None;
    }

    let raw_token = row_str[start..end].trim_matches(|ch| matches!(ch, '.' | ':'));
    if raw_token.is_empty() || !(raw_token.contains('/') || raw_token.starts_with("~/")) {
        return None;
    }

    let candidate_raw = strip_line_col_suffix(raw_token)
        .or_else(|| raw_token.split('#').next())
        .unwrap_or(raw_token);
    let resolved = if let Some(rest) = candidate_raw.strip_prefix("~/") {
        home_dir().join(rest)
    } else {
        let p = Path::new(candidate_raw);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            cwd.join(p)
        }
    };
    resolved
        .exists()
        .then(|| format!("file://{}", resolved.display()))
}

fn encode_keystroke(ks: &gpui::Keystroke, mode: TermMode) -> Option<Vec<u8>> {
    encode_keystroke_for_os(ks, mode, cfg!(target_os = "macos"))
}

fn encode_keystroke_for_os(
    ks: &gpui::Keystroke,
    mode: TermMode,
    is_macos: bool,
) -> Option<Vec<u8>> {
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    let mods = &ks.modifiers;
    let mod_param = 1 + (mods.shift as u8) + ((mods.alt as u8) * 2) + ((mods.control as u8) * 4);

    let key = ks.key.as_str();

    if is_macos && mods.platform && !mods.alt && !mods.control && !mods.shift {
        return match key {
            "left" => Some(vec![0x01]),
            "right" => Some(vec![0x05]),
            "backspace" => Some(vec![0x15]),
            "delete" => Some(vec![0x0b]),
            _ => None,
        };
    }

    if mods.control && !mods.platform && key.len() == 1 {
        let b = key.as_bytes()[0];
        let ctrl_byte = match b {
            b'a'..=b'z' => Some(b - b'a' + 1),
            b'A'..=b'Z' => Some(b - b'A' + 1),
            b'@' | b' ' => Some(0),
            b'[' => Some(27),
            b'\\' => Some(28),
            b']' => Some(29),
            b'^' | b'6' => Some(30),
            b'_' | b'-' => Some(31),
            _ => None,
        };
        if let Some(byte) = ctrl_byte {
            return if mods.alt {
                Some(vec![0x1b, byte])
            } else {
                Some(vec![byte])
            };
        }
    }

    let csi_dir = |letter: u8| -> Vec<u8> {
        if mod_param > 1 {
            format!("\x1b[1;{mod_param}{}", letter as char).into_bytes()
        } else if app_cursor {
            vec![0x1b, b'O', letter]
        } else {
            vec![0x1b, b'[', letter]
        }
    };

    let csi_tilde = |code: u8| -> Vec<u8> {
        if mod_param > 1 {
            format!("\x1b[{code};{mod_param}~").into_bytes()
        } else {
            format!("\x1b[{code}~").into_bytes()
        }
    };

    let fkey = |prefix: &str, code: u8| -> Vec<u8> {
        if mod_param > 1 {
            format!("\x1b[{code};{mod_param}~").into_bytes()
        } else {
            prefix.as_bytes().to_vec()
        }
    };

    let seq = match key {
        "enter" => {
            if mods.alt {
                vec![0x1b, b'\r']
            } else {
                vec![b'\r']
            }
        }
        "backspace" => {
            let del = if mods.control { 0x08 } else { 0x7f };
            if mods.alt { vec![0x1b, del] } else { vec![del] }
        }
        "tab" => {
            if mods.shift {
                b"\x1b[Z".to_vec()
            } else {
                vec![b'\t']
            }
        }
        "escape" => vec![0x1b],
        "up" => csi_dir(b'A'),
        "down" => csi_dir(b'B'),
        "right" => csi_dir(b'C'),
        "left" => csi_dir(b'D'),
        "home" => csi_dir(b'H'),
        "end" => csi_dir(b'F'),
        "insert" => csi_tilde(2),
        "delete" => csi_tilde(3),
        "pageup" => csi_tilde(5),
        "pagedown" => csi_tilde(6),
        "f1" => {
            if mod_param > 1 {
                format!("\x1b[1;{mod_param}P").into_bytes()
            } else {
                b"\x1bOP".to_vec()
            }
        }
        "f2" => {
            if mod_param > 1 {
                format!("\x1b[1;{mod_param}Q").into_bytes()
            } else {
                b"\x1bOQ".to_vec()
            }
        }
        "f3" => {
            if mod_param > 1 {
                format!("\x1b[1;{mod_param}R").into_bytes()
            } else {
                b"\x1bOR".to_vec()
            }
        }
        "f4" => {
            if mod_param > 1 {
                format!("\x1b[1;{mod_param}S").into_bytes()
            } else {
                b"\x1bOS".to_vec()
            }
        }
        "f5" => fkey("\x1b[15~", 15),
        "f6" => fkey("\x1b[17~", 17),
        "f7" => fkey("\x1b[18~", 18),
        "f8" => fkey("\x1b[19~", 19),
        "f9" => fkey("\x1b[20~", 20),
        "f10" => fkey("\x1b[21~", 21),
        "f11" => fkey("\x1b[23~", 23),
        "f12" => fkey("\x1b[24~", 24),
        _ => {
            if mods.alt && !cfg!(target_os = "macos") {
                if let Some(ch) = ks.key_char.as_deref()
                    && !ch.is_empty()
                {
                    let mut out = vec![0x1b];
                    out.extend_from_slice(ch.as_bytes());
                    return Some(out);
                }
                if key.len() == 1 {
                    let mut out = vec![0x1b];
                    out.extend_from_slice(key.as_bytes());
                    return Some(out);
                }
            }
            return None;
        }
    };

    Some(seq)
}

/// Bytes to send to the PTY for pasted, dropped or drafted text.
///
/// Control characters other than tab and line breaks are dropped: an embedded
/// `ESC[201~` would end the bracketed paste early, and a raw Ctrl-C would reach
/// the shell as if it had been typed, letting the rest of the text run.
fn paste_payload(text: &str, bracketed: bool) -> Vec<u8> {
    let clean: String = text
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r'))
        .collect();
    if bracketed {
        format!("\x1b[200~{clean}\x1b[201~").into_bytes()
    } else {
        clean.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_payload_cannot_end_bracketed_paste_early() {
        for text in [
            "a\x1b[201~\rid\r",
            "a\x1b[20\x1b[201~1~\rid\r",
            "a\u{9b}201~\rid\r",
        ] {
            let payload = String::from_utf8(paste_payload(text, true)).unwrap();
            let body = payload
                .strip_prefix("\x1b[200~")
                .and_then(|p| p.strip_suffix("\x1b[201~"))
                .unwrap();
            assert!(!body.contains(['\x1b', '\u{9b}']), "{body:?}");
        }
    }

    #[test]
    fn paste_payload_drops_control_characters() {
        assert_eq!(paste_payload("a\x03\x04\x1a\x7f\0b", false), b"ab");
        assert_eq!(paste_payload("a\x03\rb", true), b"\x1b[200~a\rb\x1b[201~");
    }

    #[test]
    fn paste_payload_keeps_regular_text() {
        let text = "ação 日本語 👩‍💻\n\tindented\r\nend";
        assert_eq!(paste_payload(text, false), text.as_bytes());
        assert_eq!(
            paste_payload(text, true),
            format!("\x1b[200~{text}\x1b[201~").into_bytes()
        );
    }

    #[test]
    fn approval_prompt_detection_matches_common_prompts() {
        assert!(text_looks_like_approval_prompt("Proceed? [y/N]"));
        assert!(text_looks_like_approval_prompt("Do you want to run rm?"));
        assert!(text_looks_like_approval_prompt("Permission required"));
        assert!(!text_looks_like_approval_prompt("cargo test --release"));
    }

    #[test]
    fn extract_ai_osc_title_strips_spinners_and_filters_generic_names() {
        assert_eq!(
            extract_ai_osc_title("✳ Fix auth middleware", "/home/dev/app"),
            Some("Fix auth middleware".to_string())
        );
        assert_eq!(
            extract_ai_osc_title("⠋ Refactor parser", "/home/dev/app"),
            Some("Refactor parser".to_string())
        );
        assert_eq!(extract_ai_osc_title("claude", "/home/dev/app"), None);
        assert_eq!(extract_ai_osc_title("kli", "/home/dev/app"), None);
        assert_eq!(extract_ai_osc_title("~/app", "/home/dev/app"), None);
        assert_eq!(extract_ai_osc_title("app", "/home/dev/app"), None);
    }

    #[test]
    fn output_activity_ignores_idle_blinks_of_animated_agents() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);

        // Kli waiting for a prompt: the mascot blinks for 150 ms every 3 s.
        let mut idle = OutputActivity::default();
        for blink in 0..4 {
            for frame in [0, 150] {
                let now = blink * 3_000 + frame;
                idle.record(at(now));
                assert!(!idle.is_working(at(now), true), "blink at {now} ms");
            }
        }
        // Other programs keep the plain window.
        assert!(idle.is_working(at(9_200), false));
        assert!(!idle.is_working(at(12_200), false));

        // Kli answering: frames keep coming, then stop.
        let mut busy = OutputActivity::default();
        for now in (0..=2_000).step_by(100) {
            busy.record(at(now));
            assert_eq!(busy.is_working(at(now), true), now >= 500, "{now} ms");
        }
        assert!(busy.is_working(at(2_900), true));
        assert!(!busy.is_working(at(3_100), true));
    }

    #[test]
    fn classify_agent_activity_prefers_hooks_unless_stuck_on_idle_shell() {
        assert_eq!(
            classify_agent_activity(
                Some(AgentActivity::Done),
                SessionKind::Idle,
                false,
                false,
                false,
                false,
                false,
                false,
            ),
            AgentActivity::Done
        );
        assert_eq!(
            classify_agent_activity(
                Some(AgentActivity::Working),
                SessionKind::Idle,
                false,
                false,
                false,
                false,
                false,
                false,
            ),
            AgentActivity::Idle
        );
        assert_eq!(
            classify_agent_activity(
                None,
                SessionKind::Active,
                false,
                false,
                false,
                true,
                true,
                false,
            ),
            AgentActivity::Waiting
        );
        assert_eq!(
            classify_agent_activity(
                None,
                SessionKind::Active,
                false,
                true,
                false,
                false,
                false,
                false,
            ),
            AgentActivity::Working
        );
    }

    #[test]
    fn encode_mouse_report_supports_sgr_utf8_and_normal() {
        let none = gpui::Modifiers::default();
        assert_eq!(
            encode_mouse_report(
                0,
                4,
                9,
                true,
                none,
                TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE
            ),
            Some(b"\x1b[<0;5;10M".to_vec())
        );
        assert_eq!(
            encode_mouse_report(
                2,
                4,
                9,
                false,
                none,
                TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE
            ),
            Some(b"\x1b[<2;5;10m".to_vec())
        );
        assert_eq!(
            encode_mouse_report(0, 0, 0, false, none, TermMode::MOUSE_REPORT_CLICK),
            Some(vec![27, b'[', b'M', 35, 33, 33])
        );
        assert!(
            encode_mouse_report(
                0,
                300,
                10,
                true,
                none,
                TermMode::MOUSE_REPORT_CLICK | TermMode::UTF8_MOUSE
            )
            .is_some()
        );
    }

    #[test]
    fn extract_local_file_link_resolves_relative_and_line_suffixes() {
        assert!(is_allowed_uri("file:///tmp/example.rs#L10"));
        let dir = std::env::temp_dir().join(format!("velocitty-file-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let file = dir.join("src/main.rs");
        std::fs::write(&file, "fn main() {}\n").unwrap();

        let line = "error in src/main.rs:12:5 while compiling";
        let idx = line.find("main.rs").unwrap();
        assert_eq!(
            extract_local_file_link(line, idx, &dir),
            Some(format!("file://{}", file.display()))
        );
        assert_eq!(extract_local_file_link(line, 0, &dir), None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_passive_files_open_without_confirmation() {
        let dir = std::env::temp_dir().join(format!("velocitty-safe-open-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for folder in ["plain", ".hidden", "Fake.app", "bundle/Contents"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        for (path, safe) in [
            ("main.rs", true),
            ("NOTES.MD", true),
            ("photo.png", true),
            ("doc.pdf", true),
            ("Makefile", true),
            ("run.command", false),
            ("setup.sh", false),
            ("tool.py", false),
            ("page.html", false),
            ("link.webloc", false),
            ("settings.terminal", false),
            ("app.desktop", false),
            ("mystery", false),
        ] {
            std::fs::write(dir.join(path), "").unwrap();
            assert_eq!(opens_without_running(&dir.join(path)), safe, "{path}");
        }
        assert!(opens_without_running(&dir.join("plain")));
        assert!(opens_without_running(&dir.join(".hidden")));
        assert!(!opens_without_running(&dir.join("Fake.app")));
        assert!(!opens_without_running(&dir.join("bundle")));
        assert!(!opens_without_running(&dir.join("missing.rs")));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let tool = dir.join("tool.txt");
            std::fs::write(&tool, "").unwrap();
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(!opens_without_running(&tool));
        }

        let source = format!("file://{}", dir.join("main.rs").display());
        for suffix in ["", ":12:5", "#L10"] {
            assert_eq!(
                local_link_path(&format!("{source}{suffix}")),
                Some(dir.join("main.rs"))
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn misleading_links_are_detected_by_host() {
        let regex = Regex::new(LINK_PATTERN).unwrap();
        for (text, uri, misleading) in [
            ("https://good.com", "https://good.com/page", false),
            ("https://GOOD.com/a", "http://www.good.com/b", false),
            ("www.good.com", "https://good.com", false),
            ("open the docs", "https://good.com", false),
            ("src/main.rs", "file:///tmp/src/main.rs", false),
            ("https://good.com", "https://evil.com", true),
            (
                "see https://good.com now",
                "https://good.com@evil.com",
                true,
            ),
            ("https://good.com", "https://evil.com\\@good.com", true),
            ("www.good.com", "file:///tmp/notes.txt", true),
        ] {
            assert_eq!(
                is_misleading_link(text, uri, &regex),
                misleading,
                "{text} -> {uri}"
            );
        }
        assert_eq!(printable_target("a\u{202e}b\nc é"), "a\u{fffd}b\u{fffd}c é");
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn risky_links_ask_before_opening(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            let mut state = crate::app_state::AppState::new();
            state.settings.shell = "/bin/sh".to_string();
            state.settings.ai_workspace_roots.clear();
            cx.set_global(state);
            crate::fonts::setup(cx);
        });
        let dir = std::env::temp_dir().join(format!("velocitty-ask-open-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let script = dir.join("run.command");
        std::fs::write(&script, "").unwrap();
        std::os::unix::fs::symlink(&script, dir.join("notes.txt")).unwrap();

        // A terminal link that shows one address and leads to another.
        let command = [
            "/bin/sh".to_string(),
            "-c".to_string(),
            r"printf '\033]8;;https://evil.example/\033\\https://good.example\033]8;;\033\\'; sleep 20"
                .to_string(),
        ];
        let handle = cx.open_window(gpui::size(px(900.0), px(600.0)), |_, cx| {
            let state = cx.global::<crate::app_state::AppState>();
            let settings = state.settings.clone();
            let scheme = state.palettes[0].dark.clone();
            TermTab::new(
                u64::MAX,
                settings,
                scheme,
                Some(&command),
                Some("/tmp"),
                None,
                None,
                cx,
            )
            .unwrap()
        });
        let mut printed = None;
        for _ in 0..100 {
            printed = handle
                .update(cx, |tab, _, _| {
                    tab.link_at_point(TermPoint::new(Line(0), Column(10)))
                })
                .unwrap();
            if printed.as_ref().is_some_and(|link| link.misleading) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let printed = printed.expect("link should be printed");
        assert_eq!(printed.uri, "https://evil.example/");
        assert!(printed.misleading);

        // The answer is always Cancel, so the test never opens anything.
        let disguised = TermLink {
            uri: format!("file://{}", dir.join("notes.txt").display()),
            misleading: false,
        };
        for (link, shown) in [
            (disguised, script.display().to_string()),
            (printed, "https://evil.example/".to_string()),
        ] {
            handle
                .update(cx, |tab, window, cx| tab.open_link(&link, window, cx))
                .unwrap();
            assert_eq!(cx.pending_prompt().expect("should ask first").1, shown);
            cx.simulate_prompt_answer(&tr("Cancel"));
            cx.run_until_parked();
            assert!(!cx.has_pending_prompt());
        }

        handle
            .update(cx, |tab, window, _| {
                tab.closing = true;
                tab.cleanup_hook_status();
                tab.backend.hangup();
                window.remove_window();
            })
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn macos_natural_line_editing_shortcuts_encode_control_sequences() {
        let ks = |key: &str| gpui::Keystroke {
            modifiers: gpui::Modifiers {
                platform: true,
                ..Default::default()
            },
            key: key.to_string(),
            key_char: None,
        };
        assert_eq!(
            encode_keystroke_for_os(&ks("left"), TermMode::NONE, true),
            Some(vec![0x01])
        );
        assert_eq!(
            encode_keystroke_for_os(&ks("right"), TermMode::NONE, true),
            Some(vec![0x05])
        );
        assert_eq!(
            encode_keystroke_for_os(&ks("backspace"), TermMode::NONE, true),
            Some(vec![0x15])
        );
        assert_eq!(
            encode_keystroke_for_os(&ks("delete"), TermMode::NONE, true),
            Some(vec![0x0b])
        );
    }
}
