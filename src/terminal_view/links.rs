use std::path::{Path, PathBuf};

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Boundary, Column, Point as TermPoint};
use gpui::{Context, PromptButton, PromptLevel, Window};
use regex::Regex;

use crate::config::home_dir;
use crate::i18n::tr;

use super::TermTab;

const MAX_LINK_TEXT_CELLS: usize = 2_048;
pub(super) const LINK_PATTERN: &str =
    r#"(?i)(?:(?:https?|ftp)://|www\.|mailto:)[^\s<>"'`{}|\\^\[\]]+[^\s<>"'`{}|\\^\[\].,;:!?)]"#;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TermLink {
    pub(super) uri: String,
    /// The visible text shows a web address on another host.
    pub(super) misleading: bool,
}

impl TermTab {
    pub(super) fn link_at_point(&self, term_point: TermPoint) -> Option<TermLink> {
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

    pub(super) fn open_link(&self, link: &TermLink, window: &mut Window, cx: &mut Context<Self>) {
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
                | "Justfile"
                | "justfile"
                | "Procfile"
                | "Vagrantfile"
                | "Gemfile"
                | "Rakefile"
                | "Brewfile"
                | ".env"
                | ".bashrc"
                | ".bash_profile"
                | ".zshrc"
                | ".zprofile"
                | ".profile"
                | ".gitignore"
                | ".gitattributes"
                | ".gitconfig"
                | ".gitmodules"
                | ".dockerignore"
                | ".editorconfig"
                | ".npmrc"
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

fn strip_port(host_port: &str) -> &str {
    if host_port.starts_with('[')
        && let Some(end) = host_port.find(']')
    {
        return &host_port[..=end];
    }
    if let Some((host, port)) = host_port.rsplit_once(':')
        && !port.is_empty()
        && port.chars().all(|c| c.is_ascii_digit())
    {
        return host;
    }
    host_port
}

fn link_host(url: &str) -> Option<String> {
    let rest = match url.split_once("://") {
        Some((_, rest)) => rest,
        None if url.get(..4)?.eq_ignore_ascii_case("www.") => url,
        None => return None,
    };
    let authority = rest.split(['/', '\\', '?', '#']).next()?;
    let host_port = authority.rsplit('@').next()?;
    let host = strip_port(host_port).to_ascii_lowercase();
    (!host.is_empty()).then(|| host.strip_prefix("www.").unwrap_or(&host).to_string())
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
    let is_delim = |ch: char| {
        ch.is_whitespace()
            || matches!(
                ch,
                '(' | ')' | '[' | ']' | '<' | '>' | '"' | '\'' | ',' | ';' | '`'
            )
    };
    // Slicing with `..=target_byte` would panic when a multi-byte character starts there.
    let target_ch = row_str.get(target_byte..)?.chars().next()?;
    if is_delim(target_ch) {
        return None;
    }
    let start = row_str[..target_byte]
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use alacritty_terminal::index::{Column, Line, Point as TermPoint};
    use gpui::px;

    use super::*;

    #[test]
    fn extract_local_file_link_accepts_any_column_of_non_ascii_rows() {
        let dir = std::env::temp_dir().join(format!("velocitty-link-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("ação")).unwrap();
        let row = "╭── › ação/ 日本 🚀 ──╮";
        let hits: String = row
            .char_indices()
            .filter(|(byte, _)| extract_local_file_link(row, *byte, &dir).is_some())
            .map(|(_, ch)| ch)
            .collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(hits, "ação/");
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
            (".env", true),
            (".zshrc", true),
            ("Justfile", true),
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
            ("https://good.com:8443", "https://good.com/page", false),
            ("http://[::1]:8080/a", "http://[::1]/b", false),
            ("www.good.com", "https://good.com", false),
            ("open the docs", "https://good.com", false),
            ("src/main.rs", "file:///tmp/src/main.rs", false),
            ("https://good.com", "https://evil.com", true),
            ("https://good.com:8443", "https://evil.com:8443", true),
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
}
