pub mod hooks;
pub mod projects;
pub mod sessions;
pub mod skills;

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentProfile {
    #[default]
    Claude,
    Copilot,
    Agy,
    OpenCode,
    Kli,
}

impl AgentProfile {
    pub const ALL: [Self; 5] = [
        Self::Claude,
        Self::Copilot,
        Self::Agy,
        Self::OpenCode,
        Self::Kli,
    ];

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "claude" => Some(Self::Claude),
            "copilot" => Some(Self::Copilot),
            "agy" => Some(Self::Agy),
            "opencode" => Some(Self::OpenCode),
            "kli" => Some(Self::Kli),
            _ => None,
        }
    }

    /// The agent a foreground process belongs to, from its command line.
    pub fn from_command_line(command_line: &str) -> Option<Self> {
        let program = command_line.split_whitespace().next()?;
        Self::parse(program.rsplit('/').next()?)
    }

    pub fn command_name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Copilot => "copilot",
            Self::Agy => "agy",
            Self::OpenCode => "opencode",
            Self::Kli => "kli",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Claude => Self::Copilot,
            Self::Copilot => Self::Agy,
            Self::Agy => Self::OpenCode,
            Self::OpenCode => Self::Kli,
            Self::Kli => Self::Claude,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Copilot => "Copilot",
            Self::Agy => "Agy",
            Self::OpenCode => "OpenCode",
            Self::Kli => "Kli",
        }
    }

    /// Whether the CLI can open an interactive session with a first prompt.
    /// `kli "prompt"` answers and exits, so its prompts are always staged.
    pub fn accepts_initial_prompt(self) -> bool {
        !matches!(self, Self::Kli)
    }

    /// Whether the TUI draws in the main screen instead of the alternate one.
    pub fn draws_inline(self) -> bool {
        matches!(self, Self::Kli)
    }

    /// Whether the TUI keeps redrawing now and then while it waits for a prompt.
    pub fn animates_idle(self) -> bool {
        matches!(self, Self::Kli)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkillLaunchMode {
    #[default]
    Draft,
    Immediate,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AvailableAgents {
    pub claude: bool,
    pub copilot: bool,
    pub agy: bool,
    pub opencode: bool,
    pub kli: bool,
}

impl AvailableAgents {
    pub fn is_available(&self, agent: AgentProfile) -> bool {
        match agent {
            AgentProfile::Claude => self.claude,
            AgentProfile::Copilot => self.copilot,
            AgentProfile::Agy => self.agy,
            AgentProfile::OpenCode => self.opencode,
            AgentProfile::Kli => self.kli,
        }
    }
}

fn command_exists(bin_name: &str, search_dirs: &[PathBuf]) -> bool {
    search_dirs.iter().any(|dir| {
        let candidate = dir.join(bin_name);
        if !candidate.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::metadata(&candidate)
                .map(|m| m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
        }
        #[cfg(not(unix))]
        {
            true
        }
    })
}

pub fn detect_available_agents(home: &Path, path_env: Option<&str>) -> AvailableAgents {
    let mut dirs = vec![
        home.join(".local/bin"),
        home.join(".opencode/bin"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
    ];
    if let Some(raw_path) = path_env {
        dirs.extend(std::env::split_paths(raw_path));
    }
    AvailableAgents {
        claude: command_exists("claude", &dirs),
        copilot: command_exists("copilot", &dirs),
        agy: command_exists("agy", &dirs),
        opencode: command_exists("opencode", &dirs),
        kli: command_exists("kli", &dirs),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    #[test]
    fn agent_profile_parses_all_variants() {
        assert_eq!(AgentProfile::parse("Claude"), Some(AgentProfile::Claude));
        assert_eq!(AgentProfile::parse("copilot"), Some(AgentProfile::Copilot));
        assert_eq!(AgentProfile::parse("AGY"), Some(AgentProfile::Agy));
        assert_eq!(
            AgentProfile::parse("opencode"),
            Some(AgentProfile::OpenCode)
        );
        assert_eq!(AgentProfile::parse("kli"), Some(AgentProfile::Kli));
        assert_eq!(AgentProfile::parse("unknown"), None);
    }

    #[test]
    fn next_cycles_through_every_agent() {
        let mut agent = AgentProfile::ALL[0];
        for expected in AgentProfile::ALL.into_iter().cycle().skip(1).take(5) {
            agent = agent.next();
            assert_eq!(agent, expected);
        }
    }

    #[test]
    fn from_command_line_reads_the_program_name() {
        assert_eq!(
            AgentProfile::from_command_line("/Users/me/.local/bin/kli --stack review"),
            Some(AgentProfile::Kli)
        );
        assert_eq!(AgentProfile::from_command_line("vim kli"), None);
        assert_eq!(AgentProfile::from_command_line(""), None);
    }

    #[test]
    fn detect_available_agents_finds_executables_in_local_bin() {
        let dir = std::env::temp_dir().join(format!(
            "velocitty-ai-bins-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let bin_dir = dir.join(".local/bin");
        fs::create_dir_all(&bin_dir).unwrap();
        for name in ["claude", "copilot", "kli"] {
            let p = bin_dir.join(name);
            fs::write(&p, "#!/bin/sh\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }

        let avail = detect_available_agents(&dir, Some(""));
        assert!(avail.is_available(AgentProfile::Claude));
        assert!(avail.is_available(AgentProfile::Copilot));
        assert!(avail.is_available(AgentProfile::Kli));
        assert!(!avail.is_available(AgentProfile::Agy));
        assert!(!avail.is_available(AgentProfile::OpenCode));

        let _ = fs::remove_dir_all(&dir);
    }
}
