use std::cmp::Reverse;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::ai::AgentProfile;
use crate::config::{atomic_write_json, state_dir};
use crate::i18n::tr;
use crate::palette::CustomColor;
use crate::shell::quote_shell_path;

static SESSION_ID_SEQ: AtomicU64 = AtomicU64::new(1);
const MAX_UNPINNED_SESSIONS: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiSessionRecord {
    pub id: String,
    pub cwd: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtopic: Option<String>,
    pub agent_profile: AgentProfile,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_session_id: Option<String>,
    #[serde(default)]
    pub created_at_ms: u64,
    #[serde(default)]
    pub last_active_at_ms: u64,
}

impl AiSessionRecord {
    pub fn display_title(&self) -> &str {
        self.custom_title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.title)
    }

    pub fn parsed_color(&self) -> Option<CustomColor> {
        self.color.as_deref().and_then(CustomColor::from_name)
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Formats a session's last-active timestamp as a compact relative age label.
pub fn format_session_age(last_active_ms: u64, now: u64) -> String {
    if last_active_ms == 0 || now <= last_active_ms {
        return tr("Just now").to_string();
    }
    let secs = (now - last_active_ms) / 1000;
    if secs < 60 {
        return tr("Just now").to_string();
    }
    let mins = secs / 60;
    if mins < 60 {
        return format!("{mins}m");
    }
    let hours = mins / 60;
    if hours < 24 {
        return format!("{hours}h");
    }
    let days = hours / 24;
    format!("{days}d")
}

pub fn normalize_subtopic(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

pub fn supports_fork(agent: AgentProfile) -> bool {
    matches!(agent, AgentProfile::Claude)
}

pub fn build_resume_command(
    agent: AgentProfile,
    agent_session_id: Option<&str>,
    fork: bool,
) -> String {
    let trimmed_id = agent_session_id
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.chars().any(|c| c.is_control()));

    match (agent, trimmed_id) {
        (AgentProfile::Claude, Some(id)) => {
            let quoted = quote_shell_path(Path::new(id));
            if fork {
                format!("claude --resume {quoted} --fork-session")
            } else {
                format!("claude --resume {quoted}")
            }
        }
        (AgentProfile::Claude, None) => {
            if fork {
                "claude --continue --fork-session".to_string()
            } else {
                "claude --continue".to_string()
            }
        }
        (AgentProfile::Agy, Some(id)) => {
            let quoted = quote_shell_path(Path::new(id));
            format!("agy --resume {quoted}")
        }
        (AgentProfile::Agy, None) => "agy --continue".to_string(),
        (AgentProfile::Copilot, Some(id)) => {
            let quoted = quote_shell_path(Path::new(id));
            format!("copilot --resume {quoted}")
        }
        (AgentProfile::Copilot, None) => "copilot --continue".to_string(),
        (AgentProfile::OpenCode, _) => "opencode --continue".to_string(),
    }
}

#[derive(Debug, Default)]
pub struct AiSessionsStore {
    path: Option<PathBuf>,
    pub sessions: Vec<AiSessionRecord>,
}

impl AiSessionsStore {
    pub fn generate_id() -> String {
        let seq = SESSION_ID_SEQ.fetch_add(1, Ordering::Relaxed);
        format!("ais-{}-{seq}", now_ms())
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self::default()
    }

    #[cfg(not(test))]
    pub fn load() -> Self {
        Self::load_from(state_dir().join("ai_sessions.json"))
    }

    #[cfg(test)]
    pub fn load() -> Self {
        let _ = state_dir();
        Self::in_memory()
    }

    pub fn load_from(path: PathBuf) -> Self {
        let mut sessions: Vec<AiSessionRecord> = match fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        sort_and_trim(&mut sessions);
        Self {
            path: Some(path),
            sessions,
        }
    }

    pub fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let _ = atomic_write_json(path, &self.sessions);
    }

    pub fn get(&self, id: &str) -> Option<&AiSessionRecord> {
        self.sessions.iter().find(|s| s.id == id)
    }

    pub fn upsert(&mut self, mut rec: AiSessionRecord) {
        if let Some(existing) = self.sessions.iter_mut().find(|s| s.id == rec.id) {
            if rec.created_at_ms == 0 {
                rec.created_at_ms = existing.created_at_ms;
            }
            if rec.agent_session_id.is_none() {
                rec.agent_session_id = existing.agent_session_id.clone();
            }
            *existing = rec;
        } else {
            if rec.created_at_ms == 0 {
                rec.created_at_ms = now_ms();
            }
            if rec.last_active_at_ms == 0 {
                rec.last_active_at_ms = rec.created_at_ms;
            }
            self.sessions.push(rec);
        }
        sort_and_trim(&mut self.sessions);
        self.save();
    }

    pub fn toggle_pin(&mut self, id: &str) -> Option<bool> {
        let idx = self.sessions.iter().position(|s| s.id == id)?;
        let pinned = !self.sessions[idx].pinned;
        self.sessions[idx].pinned = pinned;
        sort_and_trim(&mut self.sessions);
        self.save();
        Some(pinned)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let prev = self.sessions.len();
        self.sessions.retain(|s| s.id != id);
        if self.sessions.len() != prev {
            self.save();
            true
        } else {
            false
        }
    }

    fn retain_and_save(&mut self, keep: impl FnMut(&AiSessionRecord) -> bool) -> usize {
        let prev = self.sessions.len();
        self.sessions.retain(keep);
        let removed = prev.saturating_sub(self.sessions.len());
        if removed > 0 {
            self.save();
        }
        removed
    }

    pub fn clear_dormant(&mut self, live_ids: &std::collections::HashSet<String>) -> usize {
        self.retain_and_save(|s| s.pinned || live_ids.contains(&s.id))
    }

    pub fn clear_unpinned(&mut self) -> usize {
        self.retain_and_save(|s| s.pinned)
    }
}

fn sort_and_trim(sessions: &mut Vec<AiSessionRecord>) {
    sessions.sort_by_key(|s| (!s.pinned, Reverse(s.last_active_at_ms)));
    let mut unpinned_seen = 0usize;
    sessions.retain(|s| {
        if s.pinned {
            true
        } else {
            unpinned_seen += 1;
            unpinned_seen <= MAX_UNPINNED_SESSIONS
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn temp_store_path(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "velocitty-ai-sessions-{label}-{}-{}",
            std::process::id(),
            SESSION_ID_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("ai_sessions.json")
    }

    fn make_record(id: &str, last_active: u64) -> AiSessionRecord {
        AiSessionRecord {
            id: id.to_string(),
            cwd: "/tmp/my-repo".to_string(),
            title: format!("Session {id}"),
            custom_title: None,
            color: None,
            pinned: false,
            subtopic: None,
            agent_profile: AgentProfile::Claude,
            agent_session_id: Some(format!("uuid-{id}")),
            created_at_ms: 100,
            last_active_at_ms: last_active,
        }
    }

    #[test]
    fn sessions_roundtrip_pin_sorting_and_clear_dormant() {
        let path = temp_store_path("roundtrip");
        let mut store = AiSessionsStore::load_from(path.clone());
        store.upsert(make_record("s1", 1_000));
        store.upsert(make_record("s2", 2_000));
        assert_eq!(store.toggle_pin("s1"), Some(true));

        let reloaded = AiSessionsStore::load_from(path.clone());
        assert_eq!(reloaded.sessions.len(), 2);
        // Pinned s1 ranks before s2 despite lower last_active_at_ms
        assert_eq!(reloaded.sessions[0].id, "s1");

        let mut mutable = reloaded;
        let live: HashSet<String> = HashSet::new();
        let removed = mutable.clear_dormant(&live);
        assert_eq!(removed, 1);
        assert!(mutable.get("s1").is_some());
        assert!(mutable.get("s2").is_none());

        mutable.upsert(make_record("s3", 3_000));
        assert_eq!(mutable.clear_unpinned(), 1);
        assert!(mutable.get("s1").is_some());
        assert!(mutable.get("s3").is_none());

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn build_resume_command_covers_agents_and_fork() {
        assert_eq!(
            build_resume_command(AgentProfile::Claude, Some("abc-123"), false),
            "claude --resume 'abc-123'"
        );
        assert_eq!(
            build_resume_command(AgentProfile::Claude, Some("abc-123"), true),
            "claude --resume 'abc-123' --fork-session"
        );
        assert_eq!(
            build_resume_command(AgentProfile::Claude, None, false),
            "claude --continue"
        );
        assert_eq!(
            build_resume_command(AgentProfile::Agy, Some("conv-9"), false),
            "agy --resume 'conv-9'"
        );
        assert_eq!(
            build_resume_command(AgentProfile::Copilot, Some("ses-7"), false),
            "copilot --resume 'ses-7'"
        );
        assert_eq!(
            build_resume_command(AgentProfile::OpenCode, None, false),
            "opencode --continue"
        );
        assert!(supports_fork(AgentProfile::Claude));
        assert!(!supports_fork(AgentProfile::Copilot));
    }

    #[test]
    fn format_session_age_handles_units() {
        let now = 10 * 86_400_000;
        assert_eq!(format_session_age(0, now), tr("Just now"));
        assert_eq!(format_session_age(now, now), tr("Just now"));
        assert_eq!(format_session_age(now - 30_000, now), tr("Just now"));
        assert_eq!(format_session_age(now - 5 * 60_000, now), "5m");
        assert_eq!(format_session_age(now - 3 * 3_600_000, now), "3h");
        assert_eq!(format_session_age(now - 2 * 86_400_000, now), "2d");
    }
}
