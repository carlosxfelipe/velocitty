use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::ai::{AgentProfile, SkillLaunchMode};
use crate::shell::quote_shell_path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SkillScope {
    Project,
    Shared,
    Global,
}

impl SkillScope {
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Project => "Project",
            Self::Shared => "Shared",
            Self::Global => "Global",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredSkill {
    pub name: String,
    pub description: String,
    pub scope: SkillScope,
    pub skill_md_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillLaunchSpec {
    pub cwd: PathBuf,
    pub title: String,
    pub command: String,
    pub draft: Option<String>,
}

pub fn default_global_skill_roots(home: &Path) -> Vec<PathBuf> {
    vec![
        home.join(".agents").join("skills"),
        home.join(".claude").join("skills"),
        home.join(".copilot").join("skills"),
    ]
}

fn is_excluded_dir_name(name: &str) -> bool {
    name.starts_with('.')
        || name.starts_with('_')
        || matches!(name, "Deprecated" | "node_modules" | "target")
}

fn sorted_child_dirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_excluded_dir_name(&name) {
            continue;
        }
        items.push((name, entry.path()));
    }
    items.sort_by_key(|a| a.0.to_ascii_lowercase());
    items
}

pub fn parse_skill_frontmatter(raw: &str, fallback_name: &str) -> (String, String) {
    let mut lines = raw.lines();
    let first = lines.next().map(str::trim).unwrap_or("");
    if first != "---" {
        return (fallback_name.to_string(), String::new());
    }

    let mut name: Option<String> = None;
    let mut desc_lines: Vec<String> = Vec::new();
    let mut in_description_block = false;

    for line in lines {
        let trimmed = line.trim();
        if trimmed == "---" {
            break;
        }
        if in_description_block {
            if line.starts_with(' ') || line.starts_with('\t') {
                if !trimmed.is_empty() {
                    desc_lines.push(trimmed.to_string());
                }
                continue;
            }
            in_description_block = false;
        }

        if let Some(rest) = trimmed.strip_prefix("name:") {
            let v = unquote_yaml(rest.trim());
            if !v.is_empty() {
                name = Some(v);
            }
        } else if let Some(rest) = trimmed.strip_prefix("description:") {
            let val = rest.trim();
            if val == ">" || val == ">-" || val == "|" || val == "|-" {
                in_description_block = true;
            } else {
                let v = unquote_yaml(val);
                if !v.is_empty() {
                    desc_lines.push(v);
                }
            }
        }
    }

    (
        name.unwrap_or_else(|| fallback_name.to_string()),
        desc_lines.join(" "),
    )
}

fn unquote_yaml(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s[1..s.len() - 1].trim().to_string()
    } else {
        s.to_string()
    }
}

fn collect_skills_in_dir(
    skills_dir: &Path,
    scope: SkillScope,
    seen: &mut BTreeMap<String, DiscoveredSkill>,
) {
    for (folder_name, skill_dir) in sorted_child_dirs(skills_dir) {
        let skill_md = skill_dir.join("SKILL.md");
        if !skill_md.is_file() {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&skill_md) else {
            continue;
        };
        let (name, description) = parse_skill_frontmatter(&raw, &folder_name);
        // Both end up typed into the shell, where a raw Ctrl-C or Enter would
        // escape any quoting.
        if name.contains(char::is_control) || skill_md.to_string_lossy().contains(char::is_control)
        {
            continue;
        }
        let key = name.to_ascii_lowercase();
        seen.entry(key).or_insert(DiscoveredSkill {
            name,
            description,
            scope,
            skill_md_path: skill_md,
        });
    }
}

fn find_project_root(cwd: &Path) -> PathBuf {
    for ancestor in cwd.ancestors() {
        if ancestor.join(".git").exists()
            || ancestor.join("AGENTS.md").is_file()
            || ancestor.join("CLAUDE.md").is_file()
            || ancestor.join("CONTEXT.md").is_file()
        {
            return ancestor.to_path_buf();
        }
        // Stop walking upward above $HOME or filesystem root if no marker found
        if ancestor.parent().is_none() {
            break;
        }
    }
    cwd.to_path_buf()
}

/// Discovers `SKILL.md` skills for `cwd` with scope precedence:
/// Project > Shared (optional sibling `Shared-Hub/skills` or parent `.agents`/`.claude`) > Global.
pub fn discover_skills_for_cwd(
    cwd: Option<&Path>,
    global_skill_roots: &[PathBuf],
) -> Vec<DiscoveredSkill> {
    let mut seen: BTreeMap<String, DiscoveredSkill> = BTreeMap::new();

    if let Some(dir) = cwd.filter(|p| p.is_dir()) {
        let project_root = find_project_root(dir);
        for candidate_root in [dir, project_root.as_path()] {
            for rel in [
                ".agents/skills",
                ".claude/skills",
                "skills",
                "harness/.claude/skills",
            ] {
                collect_skills_in_dir(&candidate_root.join(rel), SkillScope::Project, &mut seen);
            }
        }

        if let Some(parent) = project_root.parent() {
            for rel in ["Shared-Hub/skills", ".agents/skills", ".claude/skills"] {
                collect_skills_in_dir(&parent.join(rel), SkillScope::Shared, &mut seen);
            }
            let shared_skills_dir = parent.join("Shared-Hub/skills");
            if let Ok(entries) = fs::read_dir(&shared_skills_dir) {
                let mut nested_dirs: Vec<PathBuf> = entries
                    .filter_map(|e| e.ok())
                    .map(|e| e.path().join("skills"))
                    .filter(|p| p.is_dir())
                    .collect();
                nested_dirs.sort();
                for nested in nested_dirs {
                    collect_skills_in_dir(&nested, SkillScope::Shared, &mut seen);
                }
            }
        }
    }

    for global_dir in global_skill_roots {
        collect_skills_in_dir(global_dir, SkillScope::Global, &mut seen);
    }

    let mut out: Vec<DiscoveredSkill> = seen.into_values().collect();
    out.sort_by(|a, b| {
        a.scope.cmp(&b.scope).then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });
    out
}

pub fn filter_skills<'a>(skills: &'a [DiscoveredSkill], query: &str) -> Vec<&'a DiscoveredSkill> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return skills.iter().collect();
    }
    skills
        .iter()
        .filter(|s| {
            s.name.to_ascii_lowercase().contains(&q)
                || s.description.to_ascii_lowercase().contains(&q)
        })
        .collect()
}

pub fn build_skill_launch_spec(
    cwd: &Path,
    skill: &DiscoveredSkill,
    agent: AgentProfile,
    mode: SkillLaunchMode,
) -> SkillLaunchSpec {
    let mode = if agent.accepts_initial_prompt() {
        mode
    } else {
        SkillLaunchMode::Draft
    };
    let mut prompt = match mode {
        SkillLaunchMode::Draft => format!(
            "Use the skill {} ({}): ",
            skill.name,
            skill.skill_md_path.display()
        ),
        SkillLaunchMode::Immediate => format!(
            "Use the skill {} ({})",
            skill.name,
            skill.skill_md_path.display()
        ),
    };
    prompt.retain(|c| !c.is_control());
    let quoted_prompt = quote_shell_path(Path::new(&prompt));

    let (command, draft) = match mode {
        SkillLaunchMode::Draft => (agent.command_name().to_string(), Some(prompt)),
        SkillLaunchMode::Immediate => {
            let cmd = match agent {
                AgentProfile::Claude => format!("claude {quoted_prompt}"),
                AgentProfile::Copilot => format!("copilot -i {quoted_prompt}"),
                AgentProfile::Agy => format!("agy -i {quoted_prompt}"),
                AgentProfile::OpenCode => format!("opencode --prompt {quoted_prompt}"),
                AgentProfile::Kli => unreachable!("Kli prompts are always staged"),
            };
            (cmd, None)
        }
    };

    let project_label = cwd
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty());
    let title = match project_label {
        Some(name) => format!("{name}: {}", skill.name),
        None => skill.name.clone(),
    };

    SkillLaunchSpec {
        cwd: cwd.to_path_buf(),
        title,
        command,
        draft,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    fn temp_test_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "velocitty-skills-{label}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn skills_discover_with_scope_precedence_and_ancestor_project_root() {
        let dir = temp_test_dir("precedence");
        let workspace = dir.join("Workspace");
        let project = workspace.join("App");
        let nested_src = project.join("src/api");
        let shared = workspace.join("Shared-Hub/skills");
        let global_agents = dir.join("home/.agents/skills");

        fs::create_dir_all(&nested_src).unwrap();
        fs::create_dir_all(project.join(".git")).unwrap();
        fs::create_dir_all(project.join(".claude/skills/deploy")).unwrap();
        fs::write(
            project.join(".claude/skills/deploy/SKILL.md"),
            "---\nname: deploy\ndescription: Project deploy override\n---\n",
        )
        .unwrap();

        fs::create_dir_all(shared.join("deploy")).unwrap();
        fs::write(
            shared.join("deploy/SKILL.md"),
            "---\nname: deploy\ndescription: Shared deploy should lose\n---\n",
        )
        .unwrap();

        fs::create_dir_all(shared.join("log-inspector")).unwrap();
        fs::write(
            shared.join("log-inspector/SKILL.md"),
            "---\nname: log-inspector\ndescription: >\n  Reads cluster logs\n  across workloads.\n---\n",
        )
        .unwrap();

        fs::create_dir_all(global_agents.join("tdd")).unwrap();
        fs::write(
            global_agents.join("tdd/SKILL.md"),
            "---\ndescription: Test driven workflow\n---\n",
        )
        .unwrap();

        let skills = discover_skills_for_cwd(Some(&nested_src), &[global_agents]);
        assert_eq!(skills.len(), 3);

        let deploy = skills.iter().find(|s| s.name == "deploy").unwrap();
        assert_eq!(deploy.scope, SkillScope::Project);
        assert_eq!(deploy.description, "Project deploy override");

        let inspector = skills.iter().find(|s| s.name == "log-inspector").unwrap();
        assert_eq!(inspector.scope, SkillScope::Shared);
        assert!(inspector.description.contains("Reads cluster logs"));

        let tdd = skills.iter().find(|s| s.name == "tdd").unwrap();
        assert_eq!(tdd.scope, SkillScope::Global);
        assert_eq!(tdd.name, "tdd");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_skill_launch_spec_formats_draft_and_immediate() {
        let cwd = Path::new("/tmp/my-app");
        let skill = DiscoveredSkill {
            name: "code-review".into(),
            description: "Review".into(),
            scope: SkillScope::Global,
            skill_md_path: PathBuf::from("/tmp/skills/code-review/SKILL.md"),
        };

        let draft =
            build_skill_launch_spec(cwd, &skill, AgentProfile::Claude, SkillLaunchMode::Draft);
        assert_eq!(draft.command, "claude");
        assert!(draft.draft.as_deref().unwrap().ends_with(": "));
        assert_eq!(draft.title, "my-app: code-review");

        let immediate = build_skill_launch_spec(
            cwd,
            &skill,
            AgentProfile::Copilot,
            SkillLaunchMode::Immediate,
        );
        assert!(immediate.command.starts_with("copilot -i "));
        assert!(immediate.draft.is_none());

        // `kli "prompt"` would answer and exit, so Kli gets a draft in both modes.
        for mode in [SkillLaunchMode::Draft, SkillLaunchMode::Immediate] {
            let kli = build_skill_launch_spec(cwd, &skill, AgentProfile::Kli, mode);
            assert_eq!(kli.command, "kli");
            assert!(kli.draft.as_deref().unwrap().ends_with(": "));
        }
    }

    #[test]
    fn discovery_skips_skills_with_control_characters() {
        let dir = temp_test_dir("control-chars");
        let root = dir.join("skills");
        for (folder, name) in [
            ("good", "good"),
            ("bad-name", "x\x03\rid"),
            ("bad\x03path", "looks-fine"),
        ] {
            fs::create_dir_all(root.join(folder)).unwrap();
            fs::write(
                root.join(folder).join("SKILL.md"),
                format!("---\nname: {name}\n---\n"),
            )
            .unwrap();
        }

        let skills = discover_skills_for_cwd(None, &[root]);
        let names: Vec<&str> = skills.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["good"]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn launch_spec_never_contains_control_characters() {
        let skill = DiscoveredSkill {
            name: "x\x03\rid\r\u{9b}201~".into(),
            description: String::new(),
            scope: SkillScope::Project,
            skill_md_path: PathBuf::from("/tmp/a\x1b[201~/SKILL.md"),
        };
        for mode in [SkillLaunchMode::Draft, SkillLaunchMode::Immediate] {
            let spec =
                build_skill_launch_spec(Path::new("/tmp"), &skill, AgentProfile::Claude, mode);
            assert!(!spec.command.contains(char::is_control));
            assert!(!spec.draft.unwrap_or_default().contains(char::is_control));
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn immediate_launch_passes_prompt_as_one_literal_argument() {
        let skill = DiscoveredSkill {
            name: r#"it's "x" $(id) `id` \'; id; !! \"#.into(),
            description: String::new(),
            scope: SkillScope::Project,
            skill_md_path: PathBuf::from("/tmp/SKILL.md"),
        };
        let spec = build_skill_launch_spec(
            Path::new("/tmp"),
            &skill,
            AgentProfile::Claude,
            SkillLaunchMode::Immediate,
        );
        // Single quotes also keep `!` away from interactive history expansion.
        assert!(spec.command.starts_with("claude '"));
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!(
                "claude() {{ printf '%s|' \"$@\"; }}; {}",
                spec.command
            ))
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            format!("Use the skill {} (/tmp/SKILL.md)|", skill.name)
        );
    }
}
