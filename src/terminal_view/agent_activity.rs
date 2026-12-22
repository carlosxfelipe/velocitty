use std::path::Path;
use std::time::{Duration, Instant};

use alacritty_terminal::index::Line;
use alacritty_terminal::term::TermMode;
use gpui::Context;

use crate::ai::AgentProfile;
use crate::ai::hooks::{HookActivityState, cleanup_tab_hook_status, read_tab_hook_status};
use crate::palette::CustomColor;
use crate::shell::{SessionKind, classify_pty};

use super::{TermTab, TermTabEvent};

const AGENT_DRAFT_MIN_READY_MS: u64 = 650;
const AGENT_DRAFT_QUIET_MS: u64 = 350;
const AGENT_DRAFT_MAX_READY_MS: u64 = 1500;
const AGENT_DRAFT_TIMEOUT_MS: u64 = 12_000;
const AGENT_DRAFT_POLL_MS: u64 = 150;
const ACTIVITY_WORKING_WINDOW_MS: u64 = 3_000;
const ACTIVITY_JUST_SUBMITTED_MS: u64 = 1_500;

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
            | "node"
            | "python"
            | "python3"
            | "velocitty"
    ) {
        return None;
    }

    Some(stripped)
}

impl TermTab {
    pub(super) fn clear_pending_draft(&mut self) {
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
        let mode = self.backend.mode();
        if mode.contains(TermMode::ALT_SCREEN | TermMode::BRACKETED_PASTE) {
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

    pub(super) fn flush_pending_command(&mut self, force: bool, cx: &mut Context<Self>) {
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

    pub(super) fn clear_terminal_hook_done(&mut self) {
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
        let recent_output = self
            .last_pty_output_at
            .is_some_and(|t| t.elapsed() < Duration::from_millis(ACTIVITY_WORKING_WINDOW_MS));
        let just_submitted = self
            .last_user_input_at
            .is_some_and(|t| t.elapsed() < Duration::from_millis(ACTIVITY_JUST_SUBMITTED_MS));
        let used_with_output = self.used && self.last_pty_output_at.is_some();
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(extract_ai_osc_title("~/app", "/home/dev/app"), None);
        assert_eq!(extract_ai_osc_title("app", "/home/dev/app"), None);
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
}
