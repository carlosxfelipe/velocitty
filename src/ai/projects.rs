use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::config::home_dir;
use crate::palette::CustomColor;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContextFilePresence {
    pub agents_md: bool,
    pub claude_md: bool,
    pub context_md: bool,
    pub readme_md: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
pub enum ProjectDocKind {
    AgentsMd,
    ClaudeMd,
    ContextMd,
    ReadmeMd,
}

impl ProjectDocKind {
    pub const ALL: [Self; 4] = [
        Self::AgentsMd,
        Self::ClaudeMd,
        Self::ContextMd,
        Self::ReadmeMd,
    ];

    pub fn filename(self) -> &'static str {
        match self {
            Self::AgentsMd => "AGENTS.md",
            Self::ClaudeMd => "CLAUDE.md",
            Self::ContextMd => "CONTEXT.md",
            Self::ReadmeMd => "README.md",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::AgentsMd => "AGENTS",
            Self::ClaudeMd => "CLAUDE",
            Self::ContextMd => "CONTEXT",
            Self::ReadmeMd => "README",
        }
    }

    pub fn is_present(self, files: &ContextFilePresence) -> bool {
        match self {
            Self::AgentsMd => files.agents_md,
            Self::ClaudeMd => files.claude_md,
            Self::ContextMd => files.context_md,
            Self::ReadmeMd => files.readme_md,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubRepository {
    pub name: String,
    pub group: Option<String>,
    pub path: PathBuf,
    pub git_branch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredProject {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub root_path: PathBuf,
    pub git_branch: Option<String>,
    pub has_ai_docs: bool,
    pub context_files: ContextFilePresence,
    pub sub_repos: Vec<SubRepository>,
    pub color: CustomColor,
    pub hidden: bool,
}

pub fn expand_tilde(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        return home_dir();
    }
    if let Some(rest) = trimmed.strip_prefix("~/") {
        return home_dir().join(rest);
    }
    PathBuf::from(trimmed)
}

pub fn default_workspace_roots(home: &Path) -> Vec<String> {
    let mut roots = Vec::new();
    for rel in [
        "Projects/Workspace",
        "Projects/Personal",
        "Projects",
        "Developer",
    ] {
        let candidate = home.join(rel);
        if candidate.is_dir() {
            let parent_already_added = roots
                .iter()
                .any(|existing: &String| candidate.starts_with(Path::new(existing)));
            let child_already_added = roots
                .iter()
                .any(|existing: &String| Path::new(existing).starts_with(&candidate));
            if !parent_already_added && !child_already_added {
                roots.push(candidate.to_string_lossy().into_owned());
            }
        }
    }
    roots
}

fn is_excluded_dir_name(name: &str) -> bool {
    name.starts_with('.')
        || name.starts_with('_')
        || matches!(name, "Deprecated" | "node_modules" | "target")
}

fn detect_context_files(dir: &Path) -> ContextFilePresence {
    ContextFilePresence {
        agents_md: dir.join("AGENTS.md").is_file(),
        claude_md: dir.join("CLAUDE.md").is_file(),
        context_md: dir.join("CONTEXT.md").is_file(),
        readme_md: dir.join("README.md").is_file(),
    }
}

pub fn read_git_branch(dir: &Path) -> Option<String> {
    let git_entry = dir.join(".git");
    let head_path = if git_entry.is_dir() {
        git_entry.join("HEAD")
    } else if git_entry.is_file() {
        let raw = fs::read_to_string(&git_entry).ok()?;
        let rel = raw.strip_prefix("gitdir:")?.trim();
        let target = PathBuf::from(rel);
        let resolved = if target.is_absolute() {
            target
        } else {
            dir.join(target)
        };
        resolved.join("HEAD")
    } else {
        return None;
    };
    let head = fs::read_to_string(head_path).ok()?;
    let trimmed = head.trim();
    if let Some(branch) = trimmed.strip_prefix("ref: refs/heads/") {
        Some(branch.to_string())
    } else if let Some(other) = trimmed.strip_prefix("ref: ") {
        Some(other.to_string())
    } else if trimmed.len() >= 7 {
        Some(trimmed[..7].to_string())
    } else {
        None
    }
}

fn sorted_child_dirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut children: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let ft = entry.file_type().ok()?;
            if !ft.is_dir() {
                return None;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_excluded_dir_name(&name) {
                return None;
            }
            Some((name, entry.path()))
        })
        .collect();
    children.sort_by_key(|(name, _)| name.to_ascii_lowercase());
    children
}

fn discover_sub_repos(project_dir: &Path) -> Vec<SubRepository> {
    let mut repos = Vec::new();

    let harness = project_dir.join("harness");
    if harness.is_dir() {
        repos.push(SubRepository {
            name: "harness".to_string(),
            group: None,
            git_branch: read_git_branch(&harness),
            path: harness,
        });
    }

    let repos_dir = project_dir.join("repos");
    if repos_dir.is_dir() {
        for (name, path) in sorted_child_dirs(&repos_dir) {
            if path.join(".git").exists() {
                repos.push(SubRepository {
                    name,
                    group: None,
                    git_branch: read_git_branch(&path),
                    path,
                });
                continue;
            }
            let nested = sorted_child_dirs(&path);
            if nested.is_empty() {
                repos.push(SubRepository {
                    name,
                    group: None,
                    git_branch: None,
                    path,
                });
            } else {
                for (child_name, child_path) in nested {
                    repos.push(SubRepository {
                        name: child_name,
                        group: Some(name.clone()),
                        git_branch: read_git_branch(&child_path),
                        path: child_path,
                    });
                }
            }
        }
    }

    repos
}

fn deterministic_color(name: &str) -> CustomColor {
    let mut hash: usize = 5381;
    for b in name.as_bytes() {
        hash = hash.wrapping_mul(33).wrapping_add(*b as usize);
    }
    CustomColor::ALL[hash % CustomColor::ALL.len()]
}

pub fn discover_projects(roots: &[String], only_ai_contexts: bool) -> Vec<DiscoveredProject> {
    let mut projects = Vec::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();

    for raw_root in roots {
        let root_path = expand_tilde(raw_root);
        if !root_path.is_dir() {
            continue;
        }
        for (name, path) in sorted_child_dirs(&root_path) {
            let canonical = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if !seen_paths.insert(canonical) {
                continue;
            }
            let context_files = detect_context_files(&path);
            let has_ai_docs =
                context_files.agents_md || context_files.claude_md || context_files.context_md;
            let is_hub_named = name.ends_with("-Hub");
            if only_ai_contexts && !has_ai_docs && !is_hub_named {
                continue;
            }
            let git_branch = read_git_branch(&path);
            let sub_repos = discover_sub_repos(&path);
            projects.push(DiscoveredProject {
                id: path.to_string_lossy().into_owned(),
                color: deterministic_color(&name),
                name,
                path,
                root_path: root_path.clone(),
                git_branch,
                has_ai_docs,
                context_files,
                sub_repos,
                hidden: false,
            });
        }
    }

    projects
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectOrderOp {
    Up,
    Down,
}

pub fn apply_project_preferences(
    projects: &mut [DiscoveredProject],
    order: &[String],
    colors: &HashMap<String, String>,
    hidden: &[String],
) {
    let hidden_set: HashSet<&str> = hidden.iter().map(String::as_str).collect();
    for proj in projects.iter_mut() {
        proj.hidden = hidden_set.contains(proj.id.as_str());
        proj.color = colors
            .get(&proj.id)
            .and_then(|c| CustomColor::from_name(c))
            .unwrap_or_else(|| deterministic_color(&proj.name));
    }
    if !order.is_empty() {
        let rank: BTreeMap<&str, usize> = order
            .iter()
            .enumerate()
            .map(|(i, id)| (id.as_str(), i))
            .collect();
        projects.sort_by_key(|p| rank.get(p.id.as_str()).copied().unwrap_or(usize::MAX));
    }
}

pub fn reorder_project_ids(
    current_ids: &[String],
    target_id: &str,
    op: ProjectOrderOp,
) -> Vec<String> {
    let mut order: Vec<String> = Vec::with_capacity(current_ids.len());
    let mut seen: HashSet<String> = HashSet::new();
    for id in current_ids {
        if seen.insert(id.clone()) {
            order.push(id.clone());
        }
    }
    let Some(pos) = order.iter().position(|id| id == target_id) else {
        return order;
    };
    match op {
        ProjectOrderOp::Up => {
            if pos > 0 {
                order.swap(pos, pos - 1);
            }
        }
        ProjectOrderOp::Down => {
            if pos + 1 < order.len() {
                order.swap(pos, pos + 1);
            }
        }
    }
    order
}

pub fn resolve_cli_project<'a>(
    projects: &'a [DiscoveredProject],
    query: &str,
) -> Option<&'a DiscoveredProject> {
    let q = query.trim();
    if q.is_empty() {
        return None;
    }
    let q_lower = q.to_ascii_lowercase();
    projects
        .iter()
        .find(|p| p.id == q || p.name.eq_ignore_ascii_case(q))
        .or_else(|| {
            projects
                .iter()
                .find(|p| p.name.to_ascii_lowercase().contains(&q_lower))
        })
}

pub fn filter_projects<'a>(
    projects: &'a [DiscoveredProject],
    query: &str,
) -> Vec<&'a DiscoveredProject> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return projects.iter().collect();
    }
    projects
        .iter()
        .filter(|p| {
            p.name.to_ascii_lowercase().contains(&q)
                || p.git_branch
                    .as_deref()
                    .is_some_and(|b| b.to_ascii_lowercase().contains(&q))
                || p.sub_repos
                    .iter()
                    .any(|r| r.name.to_ascii_lowercase().contains(&q))
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct CreateProjectRequest {
    pub root_path: PathBuf,
    pub name: String,
    pub init_git: bool,
    pub create_agents_md: bool,
    pub create_context_md: bool,
}

pub const MAX_PROJECT_NAME_LEN: usize = 64;

pub fn validate_project_name(root_path: &Path, name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.len() < 2 || trimmed.len() > MAX_PROJECT_NAME_LEN {
        return Err("Name must be between 2 and 64 characters.".to_string());
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") {
        return Err("Name cannot contain path separators or '..'.".to_string());
    }
    if trimmed.starts_with('_') || trimmed.starts_with('.') {
        return Err("Name cannot start with '_' or '.'.".to_string());
    }
    let first = trimmed.chars().next().unwrap_or(' ');
    if !first.is_ascii_alphanumeric() {
        return Err("Name must start with an ASCII letter or digit.".to_string());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err("Use only letters, digits, '.', '_', or '-'.".to_string());
    }
    if matches!(
        trimmed.to_ascii_lowercase().as_str(),
        "deprecated" | "node_modules" | "target"
    ) {
        return Err(format!("'{trimmed}' is a reserved folder name."));
    }
    if let Ok(entries) = fs::read_dir(root_path) {
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(trimmed)
            {
                return Err(format!("A folder named '{trimmed}' already exists."));
            }
        }
    }
    Ok(trimmed.to_string())
}

pub fn default_doc_content(project_name: &str, kind: ProjectDocKind) -> String {
    match kind {
        ProjectDocKind::ClaudeMd => "@AGENTS.md\n".to_string(),
        ProjectDocKind::AgentsMd => format!(
            "# {project_name}\n\n## Context\n- Read [CONTEXT.md](./CONTEXT.md) for canonical domain terms.\n\n## Rules\n- Document repository boundaries, conventions, and verification steps here.\n"
        ),
        ProjectDocKind::ContextMd => format!(
            "# {project_name}\n\nDomain glossary for {project_name}.\n\n## Language\n\n**Term**:\nCanonical definition.\n"
        ),
        ProjectDocKind::ReadmeMd => format!("# {project_name}\n\nProject overview.\n"),
    }
}

pub fn create_project(req: &CreateProjectRequest) -> Result<PathBuf, String> {
    if !req.root_path.is_dir() {
        return Err(format!(
            "Workspace folder does not exist: {}",
            req.root_path.display()
        ));
    }
    let clean_name = validate_project_name(&req.root_path, &req.name)?;
    let target = req.root_path.join(&clean_name);
    fs::create_dir_all(&target).map_err(|e| format!("Failed to create folder: {e}"))?;

    if req.create_agents_md {
        let _ = scaffold_or_read_doc_file(&target, &clean_name, ProjectDocKind::AgentsMd, true)?;
    }
    if req.create_context_md {
        let _ = scaffold_or_read_doc_file(&target, &clean_name, ProjectDocKind::ContextMd, true)?;
    }
    if req.init_git {
        let status = Command::new("git")
            .arg("init")
            .arg("-q")
            .current_dir(&target)
            .status()
            .map_err(|e| format!("Failed to run git init: {e}"))?;
        if !status.success() {
            return Err("git init exited with non-zero status.".to_string());
        }
    }
    Ok(target)
}

pub fn scaffold_or_read_doc_file(
    project_path: &Path,
    project_name: &str,
    kind: ProjectDocKind,
    create_if_missing: bool,
) -> Result<(PathBuf, String), String> {
    let file_path = project_path.join(kind.filename());
    if file_path.is_file() {
        let existing = fs::read_to_string(&file_path)
            .map_err(|e| format!("Failed to read {}: {e}", file_path.display()))?;
        return Ok((file_path, existing));
    }
    let content = default_doc_content(project_name, kind);
    if !create_if_missing {
        return Ok((file_path, String::new()));
    }
    let tmp = project_path.join(format!(".{}.tmp", kind.filename()));
    fs::write(&tmp, content.as_bytes())
        .map_err(|e| format!("Failed to write {}: {e}", file_path.display()))?;
    fs::rename(&tmp, &file_path)
        .map_err(|e| format!("Failed to save {}: {e}", file_path.display()))?;
    Ok((file_path, content))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "velocitty-projects-{label}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn discover_projects_handles_plain_repos_and_ai_context_filter() {
        let dir = temp_dir("scan");
        let root = dir.join("Projects");
        fs::create_dir_all(root.join("alpha-api/.git")).unwrap();
        fs::write(root.join("alpha-api/.git/HEAD"), "ref: refs/heads/main\n").unwrap();

        fs::create_dir_all(root.join("Beta-Hub/harness/.git")).unwrap();
        fs::write(root.join("Beta-Hub/AGENTS.md"), "# Beta\n").unwrap();
        fs::create_dir_all(root.join("Beta-Hub/repos/svc-auth/.git")).unwrap();
        fs::write(
            root.join("Beta-Hub/repos/svc-auth/.git/HEAD"),
            "ref: refs/heads/feat\n",
        )
        .unwrap();

        fs::create_dir_all(root.join("plain-notes")).unwrap();
        fs::create_dir_all(root.join(".hidden")).unwrap();
        fs::create_dir_all(root.join("node_modules")).unwrap();

        let roots = vec![root.to_string_lossy().into_owned()];

        let all = discover_projects(&roots, false);
        let names: Vec<&str> = all.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["alpha-api", "Beta-Hub", "plain-notes"]);
        assert_eq!(all[0].git_branch.as_deref(), Some("main"));
        assert!(!all[0].has_ai_docs);
        assert!(all[1].has_ai_docs);
        assert_eq!(all[1].sub_repos.len(), 2);
        assert_eq!(all[1].sub_repos[1].git_branch.as_deref(), Some("feat"));

        let only_ai = discover_projects(&roots, true);
        let ai_names: Vec<&str> = only_ai.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(ai_names, vec!["Beta-Hub"]);

        assert_eq!(filter_projects(&all, "main").len(), 1);
        assert_eq!(filter_projects(&all, "svc-auth").len(), 1);
        assert_eq!(
            resolve_cli_project(&all, "beta").map(|p| p.name.as_str()),
            Some("Beta-Hub")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn project_creation_validation_order_and_docs() {
        let dir = temp_dir("create");
        let root = dir.join("Workspace");
        fs::create_dir_all(&root).unwrap();

        assert!(validate_project_name(&root, "../bad").is_err());
        assert!(validate_project_name(&root, "a").is_err());
        assert_eq!(validate_project_name(&root, "New-App").unwrap(), "New-App");

        let created = create_project(&CreateProjectRequest {
            root_path: root.clone(),
            name: "New-App".to_string(),
            init_git: false,
            create_agents_md: true,
            create_context_md: false,
        })
        .unwrap();
        assert!(created.join("AGENTS.md").is_file());

        let (_, claude_text) =
            scaffold_or_read_doc_file(&created, "New-App", ProjectDocKind::ClaudeMd, true).unwrap();
        assert_eq!(claude_text, "@AGENTS.md\n");

        let reordered = reorder_project_ids(
            &["a".into(), "b".into(), "c".into()],
            "c",
            ProjectOrderOp::Up,
        );
        assert_eq!(reordered, vec!["a", "c", "b"]);

        let _ = fs::remove_dir_all(&dir);
    }
}
