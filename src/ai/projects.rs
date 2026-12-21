use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::home_dir;
use crate::palette::CustomColor;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredProject {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub root_path: PathBuf,
    pub git_branch: Option<String>,
    pub has_ai_docs: bool,
    pub color: CustomColor,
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

fn has_context_docs(dir: &Path) -> bool {
    dir.join("AGENTS.md").is_file()
        || dir.join("CLAUDE.md").is_file()
        || dir.join("CONTEXT.md").is_file()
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
        let Ok(entries) = fs::read_dir(&root_path) else {
            continue;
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

        for (name, path) in children {
            let canonical = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if !seen_paths.insert(canonical) {
                continue;
            }
            let has_ai_docs = has_context_docs(&path);
            let is_hub_named = name.ends_with("-Hub");
            if only_ai_contexts && !has_ai_docs && !is_hub_named {
                continue;
            }
            let git_branch = read_git_branch(&path);
            projects.push(DiscoveredProject {
                id: path.to_string_lossy().into_owned(),
                color: deterministic_color(&name),
                name,
                path,
                root_path: root_path.clone(),
                git_branch,
                has_ai_docs,
            });
        }
    }

    projects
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
        })
        .collect()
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

        fs::create_dir_all(root.join("Beta-Hub")).unwrap();
        fs::write(root.join("Beta-Hub/AGENTS.md"), "# Beta\n").unwrap();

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

        let only_ai = discover_projects(&roots, true);
        let ai_names: Vec<&str> = only_ai.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(ai_names, vec!["Beta-Hub"]);

        assert_eq!(filter_projects(&all, "main").len(), 1);
        assert_eq!(filter_projects(&all, "beta").len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
