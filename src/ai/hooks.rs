use std::fs;
use std::io::{self, IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::config::{home_dir, state_dir};

pub const ENV_TAB_ID: &str = "VELOCITTY_TAB_ID";
pub const ENV_STATUS_FILE: &str = "VELOCITTY_STATUS_FILE";
const HOOK_MARKER: &str = "agent-hook";
const MAX_STDIN_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HookActivityState {
    Working,
    Waiting,
    Done,
    Error,
    Idle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookStatusPayload {
    pub state: HookActivityState,
    pub event: String,
    pub updated_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_hint: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookTarget {
    Claude,
    Copilot,
    Agy,
}

impl HookTarget {
    pub const ALL: [Self; 3] = [Self::Claude, Self::Copilot, Self::Agy];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Copilot => "GitHub Copilot CLI",
            Self::Agy => "Agy",
        }
    }

    pub fn config_display_path(self) -> &'static str {
        match self {
            Self::Claude => "~/.claude/settings.json",
            Self::Copilot => "~/.copilot/hooks/velocitty-status.json",
            Self::Agy => "~/.agents/hooks.json",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookInstallStatus {
    Installed,
    NeedsUpdate,
    NotInstalled,
    InvalidConfig,
}

pub fn status_file_for_tab(tab_id: u64) -> PathBuf {
    state_dir()
        .join("agent_hooks")
        .join(format!("tab-{tab_id}.json"))
}

pub fn read_tab_hook_status(path: &Path) -> Option<HookStatusPayload> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn cleanup_tab_hook_status(path: &Path) {
    if let Err(err) = fs::remove_file(path)
        && err.kind() != io::ErrorKind::NotFound
    {
        eprintln!(
            "velocitty: failed to remove hook status {}: {err}",
            path.display()
        );
    }
}

pub fn map_event_to_state(event_name: &str, payload: Option<&Value>) -> Option<HookActivityState> {
    let normalized = event_name.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "userpromptsubmit"
        | "userpromptsubmitted"
        | "pretooluse"
        | "posttooluse"
        | "preinvocation" => Some(HookActivityState::Working),
        "permissionrequest" => Some(HookActivityState::Waiting),
        "notification" => {
            let kind = payload
                .and_then(|v| {
                    v.get("notification_type")
                        .or_else(|| v.get("notificationType"))
                        .and_then(Value::as_str)
                })
                .unwrap_or_default()
                .to_ascii_lowercase();
            if kind == "idle_prompt" {
                Some(HookActivityState::Done)
            } else {
                Some(HookActivityState::Waiting)
            }
        }
        "stop" | "agentstop" | "subagentstop" | "postinvocation" => Some(HookActivityState::Done),
        "stopfailure" | "erroroccurred" | "error" => Some(HookActivityState::Error),
        "sessionstart" | "sessionend" => Some(HookActivityState::Idle),
        _ => None,
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn atomic_write_json_pid<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = PathBuf::from(format!("{}.tmp.{}", path.display(), std::process::id()));
    let data = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    fs::write(&tmp, data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

fn read_stdin_json() -> Option<Value> {
    let stdin = io::stdin();
    if stdin.is_terminal() {
        return None;
    }
    let mut raw = String::new();
    if stdin
        .lock()
        .take(MAX_STDIN_BYTES)
        .read_to_string(&mut raw)
        .is_err()
    {
        return None;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    serde_json::from_str(trimmed).ok()
}

fn extract_event_name<'a>(parsed: Option<&'a Value>, cli_arg: Option<&'a str>) -> &'a str {
    parsed
        .and_then(|v| {
            v.get("hook_event_name")
                .or_else(|| v.get("hookEventName"))
                .or_else(|| v.get("event"))
                .or_else(|| v.get("eventName"))
                .and_then(Value::as_str)
        })
        .or(cli_arg)
        .unwrap_or("")
        .trim()
}

fn extract_prompt_text(payload: &Value) -> Option<&str> {
    payload
        .get("prompt")
        .or_else(|| payload.get("userPrompt"))
        .or_else(|| payload.get("user_prompt"))
        .or_else(|| payload.get("message"))
        .or_else(|| payload.get("input"))
        .and_then(Value::as_str)
}

pub fn extract_session_id(payload: &Value) -> Option<String> {
    let raw = payload
        .get("session_id")
        .or_else(|| payload.get("sessionId"))
        .or_else(|| payload.get("conversation_id"))
        .or_else(|| payload.get("conversationId"))
        .and_then(Value::as_str)?;
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > 128
        || trimmed.chars().any(|c| c.is_control())
    {
        return None;
    }
    Some(trimmed.to_string())
}

pub fn infer_agent_hint(event_name: &str, payload: Option<&Value>) -> Option<String> {
    if let Some(p) = payload
        && let Some(tp) = p
            .get("transcript_path")
            .or_else(|| p.get("transcriptPath"))
            .and_then(Value::as_str)
    {
        let lower_tp = tp.to_ascii_lowercase();
        if lower_tp.contains(".claude") {
            return Some("claude".to_string());
        }
        if lower_tp.contains(".agents") {
            return Some("agy".to_string());
        }
        if lower_tp.contains(".copilot") {
            return Some("copilot".to_string());
        }
    }
    match event_name.trim().to_ascii_lowercase().as_str() {
        "preinvocation" | "postinvocation" => Some("agy".to_string()),
        "userpromptsubmitted" | "agentstop" | "sessionend" => Some("copilot".to_string()),
        "userpromptsubmit" | "permissionrequest" | "stopfailure" => Some("claude".to_string()),
        _ => None,
    }
}

pub fn summarize_prompt_title(raw: &str) -> Option<String> {
    let collapsed: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = collapsed.to_ascii_lowercase();
    let stripped = if lower.starts_with("use the skill ") {
        collapsed["use the skill ".len()..].trim_start()
    } else {
        collapsed.as_str()
    };
    let trimmed = stripped.trim();
    if trimmed.chars().count() < 3 {
        return None;
    }
    const MAX_CHARS: usize = 48;
    if trimmed.chars().count() <= MAX_CHARS {
        return Some(trimmed.to_string());
    }
    let mut prefix: String = trimmed.chars().take(MAX_CHARS - 1).collect();
    if let Some(last_space) = prefix.rfind(' ')
        && last_space >= MAX_CHARS / 2
    {
        prefix.truncate(last_space);
    }
    Some(format!("{}…", prefix.trim_end()))
}

pub fn run_agent_hook_cli(args: &[String]) -> i32 {
    let Ok(status_file) = std::env::var(ENV_STATUS_FILE) else {
        println!("{{}}");
        return 0;
    };
    let status_file = status_file.trim();
    if status_file.is_empty() {
        println!("{{}}");
        return 0;
    }

    let status_path = Path::new(status_file);
    let parsed = read_stdin_json();
    let event_name = extract_event_name(parsed.as_ref(), args.get(2).map(String::as_str));
    if let Some(state) = map_event_to_state(event_name, parsed.as_ref()) {
        let prev = read_tab_hook_status(status_path);
        let existing_title = prev.as_ref().and_then(|p| p.prompt_title.clone());
        let existing_session_id = prev.as_ref().and_then(|p| p.session_id.clone());
        let existing_agent_hint = prev.as_ref().and_then(|p| p.agent_hint.clone());
        let lower_event = event_name.trim().to_ascii_lowercase();
        let prompt_title = if lower_event == "sessionstart" {
            None
        } else if existing_title.is_some() {
            existing_title
        } else if matches!(
            lower_event.as_str(),
            "userpromptsubmit" | "userpromptsubmitted" | "preinvocation"
        ) {
            parsed
                .as_ref()
                .and_then(extract_prompt_text)
                .and_then(summarize_prompt_title)
        } else {
            None
        };
        let session_id = parsed
            .as_ref()
            .and_then(extract_session_id)
            .or(existing_session_id);
        let agent_hint = infer_agent_hint(event_name, parsed.as_ref()).or(existing_agent_hint);
        let payload = HookStatusPayload {
            state,
            event: event_name.to_string(),
            updated_at_ms: now_ms(),
            prompt_title,
            session_id,
            agent_hint,
        };
        let _ = atomic_write_json_pid(status_path, &payload);
    }

    println!("{{}}");
    0
}

fn is_velocitty_hook_cmd(cmd: &str) -> bool {
    cmd.to_ascii_lowercase().contains("velocitty") && cmd.contains(HOOK_MARKER)
}

fn cmd_matches_bin(cmd: &str, bin_path: Option<&str>) -> bool {
    if !is_velocitty_hook_cmd(cmd) {
        return false;
    }
    match bin_path {
        Some(bin) if !bin.is_empty() => cmd.contains(&format!("\"{bin}\"")),
        _ => true,
    }
}

fn entry_has_velocitty_cmd(entry: &Value) -> bool {
    if let Some(cmd) = entry.get("command").and_then(Value::as_str)
        && is_velocitty_hook_cmd(cmd)
    {
        return true;
    }
    entry
        .get("hooks")
        .and_then(Value::as_array)
        .is_some_and(|arr| {
            arr.iter().any(|item| {
                item.get("command")
                    .and_then(Value::as_str)
                    .is_some_and(is_velocitty_hook_cmd)
            })
        })
}

fn load_json_object_or_empty(path: &Path) -> io::Result<Map<String, Value>> {
    match fs::read_to_string(path) {
        Ok(raw) => {
            if raw.trim().is_empty() {
                return Ok(Map::new());
            }
            let val: Value = serde_json::from_str(&raw).map_err(|e| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid JSON in {}: {e}", path.display()),
                )
            })?;
            match val {
                Value::Object(map) => Ok(map),
                _ => Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("expected JSON object in {}", path.display()),
                )),
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(e),
    }
}

const CLAUDE_EVENTS: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PermissionRequest",
    "Notification",
    "Stop",
    "StopFailure",
    "SubagentStop",
    "SessionEnd",
];

pub fn install_claude_hooks_in(settings_path: &Path, bin_path: &str) -> io::Result<()> {
    let mut root = load_json_object_or_empty(settings_path)?;
    let hooks_val = root
        .entry("hooks".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if !hooks_val.is_object() {
        *hooks_val = Value::Object(Map::new());
    }
    let hooks_obj = hooks_val.as_object_mut().expect("hooks is object");

    for event in CLAUDE_EVENTS {
        let arr_val = hooks_obj
            .entry((*event).to_string())
            .or_insert_with(|| Value::Array(Vec::new()));
        if !arr_val.is_array() {
            *arr_val = Value::Array(Vec::new());
        }
        let arr = arr_val.as_array_mut().expect("event hooks is array");
        arr.retain(|entry| !entry_has_velocitty_cmd(entry));
        arr.push(json!({
            "hooks": [{
                "type": "command",
                "command": format!("\"{bin_path}\" {HOOK_MARKER} {event}"),
                "timeout": 5
            }]
        }));
    }

    atomic_write_json_pid(settings_path, &Value::Object(root))
}

pub fn remove_claude_hooks_in(settings_path: &Path) -> io::Result<()> {
    if !settings_path.exists() {
        return Ok(());
    }
    let mut root = load_json_object_or_empty(settings_path)?;
    let Some(hooks_obj) = root.get_mut("hooks").and_then(Value::as_object_mut) else {
        return Ok(());
    };
    let keys: Vec<String> = hooks_obj.keys().cloned().collect();
    for key in keys {
        if let Some(arr) = hooks_obj.get_mut(&key).and_then(Value::as_array_mut) {
            arr.retain(|entry| !entry_has_velocitty_cmd(entry));
            if arr.is_empty() {
                hooks_obj.remove(&key);
            }
        }
    }
    if hooks_obj.is_empty() {
        root.remove("hooks");
    }
    atomic_write_json_pid(settings_path, &Value::Object(root))
}

pub fn install_agy_hooks_in(hooks_path: &Path, bin_path: &str) -> io::Result<()> {
    let mut root = load_json_object_or_empty(hooks_path)?;

    let flat_hook = |event: &str| {
        json!([{
            "type": "command",
            "command": format!("\"{bin_path}\" {HOOK_MARKER} {event}"),
            "timeout": 5
        }])
    };
    let matcher_hook = |event: &str| {
        json!([{
            "matcher": "*",
            "hooks": [{
                "type": "command",
                "command": format!("\"{bin_path}\" {HOOK_MARKER} {event}"),
                "timeout": 5
            }]
        }])
    };

    root.insert(
        "velocitty-status".to_string(),
        json!({
            "SessionStart": flat_hook("SessionStart"),
            "PreInvocation": flat_hook("PreInvocation"),
            "PostInvocation": flat_hook("PostInvocation"),
            "Stop": flat_hook("Stop"),
            "PreToolUse": matcher_hook("PreToolUse"),
            "PostToolUse": matcher_hook("PostToolUse"),
        }),
    );

    atomic_write_json_pid(hooks_path, &Value::Object(root))
}

pub fn remove_agy_hooks_in(hooks_path: &Path) -> io::Result<()> {
    if !hooks_path.exists() {
        return Ok(());
    }
    let mut root = load_json_object_or_empty(hooks_path)?;
    if root.remove("velocitty-status").is_some() {
        atomic_write_json_pid(hooks_path, &Value::Object(root))?;
    }
    Ok(())
}

pub fn install_copilot_hooks_in(hooks_dir: &Path, bin_path: &str) -> io::Result<()> {
    let hook_entry = |event: &str| {
        json!([{
            "type": "command",
            "command": format!("\"{bin_path}\" {HOOK_MARKER} {event}"),
            "timeoutSec": 5
        }])
    };

    let payload = json!({
        "version": 1,
        "hooks": {
            "sessionStart": hook_entry("sessionStart"),
            "userPromptSubmitted": hook_entry("userPromptSubmitted"),
            "preToolUse": hook_entry("preToolUse"),
            "postToolUse": hook_entry("postToolUse"),
            "agentStop": hook_entry("agentStop"),
            "sessionEnd": hook_entry("sessionEnd"),
        }
    });

    atomic_write_json_pid(&hooks_dir.join("velocitty-status.json"), &payload)
}

pub fn remove_copilot_hooks_in(hooks_dir: &Path) -> io::Result<()> {
    match fs::remove_file(hooks_dir.join("velocitty-status.json")) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn collect_commands_recursive(val: &Value, out: &mut Vec<String>) {
    match val {
        Value::Object(map) => {
            if let Some(cmd) = map.get("command").and_then(Value::as_str) {
                out.push(cmd.to_string());
            }
            for child in map.values() {
                collect_commands_recursive(child, out);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_commands_recursive(item, out);
            }
        }
        _ => {}
    }
}

pub fn inspect_hook_status_in(
    target: HookTarget,
    home: &Path,
    current_exe: Option<&str>,
) -> HookInstallStatus {
    match target {
        HookTarget::Claude => {
            let path = home.join(".claude").join("settings.json");
            if !path.exists() {
                return HookInstallStatus::NotInstalled;
            }
            let Ok(root) = load_json_object_or_empty(&path) else {
                return HookInstallStatus::InvalidConfig;
            };
            let Some(hooks_obj) = root.get("hooks").and_then(Value::as_object) else {
                return HookInstallStatus::NotInstalled;
            };
            let mut found_any = false;
            let mut all_events_current = true;
            for event in CLAUDE_EVENTS {
                let Some(arr) = hooks_obj.get(*event).and_then(Value::as_array) else {
                    all_events_current = false;
                    continue;
                };
                let mut cmds = Vec::new();
                for entry in arr {
                    collect_commands_recursive(entry, &mut cmds);
                }
                let has_any = cmds.iter().any(|c| is_velocitty_hook_cmd(c));
                let has_current = cmds.iter().any(|c| cmd_matches_bin(c, current_exe));
                if has_any {
                    found_any = true;
                }
                if !has_current {
                    all_events_current = false;
                }
            }
            if all_events_current {
                HookInstallStatus::Installed
            } else if found_any {
                HookInstallStatus::NeedsUpdate
            } else {
                HookInstallStatus::NotInstalled
            }
        }
        HookTarget::Copilot => {
            let path = home
                .join(".copilot")
                .join("hooks")
                .join("velocitty-status.json");
            if !path.exists() {
                return HookInstallStatus::NotInstalled;
            }
            let Ok(root) = load_json_object_or_empty(&path) else {
                return HookInstallStatus::InvalidConfig;
            };
            let mut cmds = Vec::new();
            collect_commands_recursive(&Value::Object(root), &mut cmds);
            if cmds.iter().any(|c| cmd_matches_bin(c, current_exe)) {
                HookInstallStatus::Installed
            } else if cmds.iter().any(|c| is_velocitty_hook_cmd(c)) {
                HookInstallStatus::NeedsUpdate
            } else {
                HookInstallStatus::NotInstalled
            }
        }
        HookTarget::Agy => {
            let path = home.join(".agents").join("hooks.json");
            if !path.exists() {
                return HookInstallStatus::NotInstalled;
            }
            let Ok(root) = load_json_object_or_empty(&path) else {
                return HookInstallStatus::InvalidConfig;
            };
            let Some(vs) = root.get("velocitty-status") else {
                return HookInstallStatus::NotInstalled;
            };
            let mut cmds = Vec::new();
            collect_commands_recursive(vs, &mut cmds);
            if cmds.iter().any(|c| cmd_matches_bin(c, current_exe)) {
                HookInstallStatus::Installed
            } else if cmds.iter().any(|c| is_velocitty_hook_cmd(c)) {
                HookInstallStatus::NeedsUpdate
            } else {
                HookInstallStatus::NotInstalled
            }
        }
    }
}

pub fn current_exe_path_string() -> Option<String> {
    std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}

pub fn inspect_hook_status(target: HookTarget) -> HookInstallStatus {
    let exe = current_exe_path_string();
    inspect_hook_status_in(target, &home_dir(), exe.as_deref())
}

pub fn install_hook_target(target: HookTarget) -> io::Result<()> {
    let exe = current_exe_path_string()
        .ok_or_else(|| io::Error::other("Could not determine velocitty executable path"))?;
    let home = home_dir();
    match target {
        HookTarget::Claude => {
            install_claude_hooks_in(&home.join(".claude").join("settings.json"), &exe)
        }
        HookTarget::Copilot => install_copilot_hooks_in(&home.join(".copilot").join("hooks"), &exe),
        HookTarget::Agy => install_agy_hooks_in(&home.join(".agents").join("hooks.json"), &exe),
    }
}

pub fn remove_hook_target(target: HookTarget) -> io::Result<()> {
    let home = home_dir();
    match target {
        HookTarget::Claude => remove_claude_hooks_in(&home.join(".claude").join("settings.json")),
        HookTarget::Copilot => remove_copilot_hooks_in(&home.join(".copilot").join("hooks")),
        HookTarget::Agy => remove_agy_hooks_in(&home.join(".agents").join("hooks.json")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

    fn make_temp_dir(label: &str) -> PathBuf {
        let id = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "velocitty-hooks-{label}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn maps_claude_agy_and_copilot_events() {
        assert_eq!(
            map_event_to_state("UserPromptSubmit", None),
            Some(HookActivityState::Working)
        );
        assert_eq!(
            map_event_to_state("userPromptSubmitted", None),
            Some(HookActivityState::Working)
        );
        assert_eq!(
            map_event_to_state("PreInvocation", None),
            Some(HookActivityState::Working)
        );
        assert_eq!(
            map_event_to_state("PreToolUse", None),
            Some(HookActivityState::Working)
        );
        assert_eq!(
            map_event_to_state("PostToolUse", None),
            Some(HookActivityState::Working)
        );
        assert_eq!(
            map_event_to_state("PermissionRequest", None),
            Some(HookActivityState::Waiting)
        );
        assert_eq!(
            map_event_to_state(
                "Notification",
                Some(&json!({"notification_type": "permission_prompt"}))
            ),
            Some(HookActivityState::Waiting)
        );
        assert_eq!(
            map_event_to_state(
                "Notification",
                Some(&json!({"notification_type": "idle_prompt"}))
            ),
            Some(HookActivityState::Done)
        );
        assert_eq!(
            map_event_to_state("Stop", None),
            Some(HookActivityState::Done)
        );
        assert_eq!(
            map_event_to_state("agentStop", None),
            Some(HookActivityState::Done)
        );
        assert_eq!(
            map_event_to_state("PostInvocation", None),
            Some(HookActivityState::Done)
        );
        assert_eq!(
            map_event_to_state("StopFailure", None),
            Some(HookActivityState::Error)
        );
        assert_eq!(
            map_event_to_state("errorOccurred", None),
            Some(HookActivityState::Error)
        );
        assert_eq!(
            map_event_to_state("SessionStart", None),
            Some(HookActivityState::Idle)
        );
        assert_eq!(
            map_event_to_state("sessionEnd", None),
            Some(HookActivityState::Idle)
        );
        assert_eq!(map_event_to_state("UnknownEvent", None), None);
    }

    #[test]
    fn install_inspect_and_remove_claude_hooks_preserves_other_hooks() {
        let dir = make_temp_dir("claude");
        let path = dir.join(".claude").join("settings.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let initial = json!({
            "apiKeyHelper": "/usr/local/bin/helper",
            "model": "opus",
            "hooks": {
                "Stop": [{
                    "hooks": [{
                        "type": "command",
                        "command": "\"/Users/me/.config/iterm2/it2\" handle-agent-hook"
                    }]
                }]
            }
        });
        fs::write(&path, serde_json::to_string_pretty(&initial).unwrap()).unwrap();

        assert_eq!(
            inspect_hook_status_in(HookTarget::Claude, &dir, Some("/opt/velocitty")),
            HookInstallStatus::NotInstalled
        );

        install_claude_hooks_in(&path, "/opt/velocitty").expect("first install");
        install_claude_hooks_in(&path, "/opt/velocitty").expect("second install");

        assert_eq!(
            inspect_hook_status_in(HookTarget::Claude, &dir, Some("/opt/velocitty")),
            HookInstallStatus::Installed
        );
        assert_eq!(
            inspect_hook_status_in(HookTarget::Claude, &dir, Some("/usr/local/bin/velocitty")),
            HookInstallStatus::NeedsUpdate
        );

        remove_claude_hooks_in(&path).expect("remove hooks");
        assert_eq!(
            inspect_hook_status_in(HookTarget::Claude, &dir, Some("/opt/velocitty")),
            HookInstallStatus::NotInstalled
        );
        let updated: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(updated["apiKeyHelper"], "/usr/local/bin/helper");
        let stop_hooks = updated["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop_hooks.len(), 1);
        assert!(
            stop_hooks[0]["hooks"][0]["command"]
                .as_str()
                .unwrap()
                .contains("handle-agent-hook")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_inspect_and_remove_agy_and_copilot_hooks() {
        let dir = make_temp_dir("agy-copilot");
        let agy_path = dir.join(".agents").join("hooks.json");
        fs::create_dir_all(agy_path.parent().unwrap()).unwrap();
        fs::write(
            &agy_path,
            serde_json::to_string_pretty(&json!({
                "custom-audit": {
                    "Stop": [{ "type": "command", "command": "echo audit" }]
                }
            }))
            .unwrap(),
        )
        .unwrap();

        install_agy_hooks_in(&agy_path, "/opt/velocitty").expect("install agy hooks");
        assert_eq!(
            inspect_hook_status_in(HookTarget::Agy, &dir, Some("/opt/velocitty")),
            HookInstallStatus::Installed
        );
        remove_agy_hooks_in(&agy_path).expect("remove agy hooks");
        assert_eq!(
            inspect_hook_status_in(HookTarget::Agy, &dir, Some("/opt/velocitty")),
            HookInstallStatus::NotInstalled
        );
        let parsed: Value = serde_json::from_str(&fs::read_to_string(&agy_path).unwrap()).unwrap();
        assert!(parsed.get("custom-audit").is_some());

        let copilot_dir = dir.join(".copilot").join("hooks");
        install_copilot_hooks_in(&copilot_dir, "/opt/velocitty").expect("install copilot hooks");
        assert_eq!(
            inspect_hook_status_in(HookTarget::Copilot, &dir, Some("/opt/velocitty")),
            HookInstallStatus::Installed
        );
        remove_copilot_hooks_in(&copilot_dir).expect("remove copilot hooks");
        assert_eq!(
            inspect_hook_status_in(HookTarget::Copilot, &dir, Some("/opt/velocitty")),
            HookInstallStatus::NotInstalled
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn status_payload_roundtrip_and_cleanup() {
        let dir = make_temp_dir("status");
        let path = dir.join("tab-42.json");
        let payload = HookStatusPayload {
            state: HookActivityState::Done,
            event: "Stop".to_string(),
            updated_at_ms: 123_456,
            prompt_title: Some("Container SSH host para Podman".to_string()),
            session_id: Some("sess-xyz-123".to_string()),
            agent_hint: Some("claude".to_string()),
        };
        atomic_write_json_pid(&path, &payload).expect("write status");
        assert_eq!(read_tab_hook_status(&path), Some(payload));
        cleanup_tab_hook_status(&path);
        assert!(!path.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn summarize_prompt_title_cleans_and_truncates() {
        assert_eq!(
            summarize_prompt_title("  Use the skill log-inspector:   check HTTP 500 errors  "),
            Some("log-inspector: check HTTP 500 errors".to_string())
        );
        assert_eq!(summarize_prompt_title("ok"), None);
        let long = "Investigate persistent connection issue in production ingress cluster gateway";
        let shortened = summarize_prompt_title(long).unwrap();
        assert!(shortened.ends_with('…'));
        assert!(shortened.chars().count() <= 48);
    }
}
