use std::path::{Path, PathBuf};
use std::process::Command;

/// The project a directory belongs to: the main worktree root of its git repo (so every linked worktree and
/// symlinked path maps to one project), else the directory itself. Always canonical.
pub fn resolve_project_dir(cwd: &Path) -> PathBuf {
    project_of(cwd).0
}

/// Like [`resolve_project_dir`], also telling whether the directory is inside a git repo (one `git` run).
pub fn project_of(cwd: &Path) -> (PathBuf, bool) {
    let canonical = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    match git_common_root(&canonical) {
        Some(root) => (root, true),
        None => (canonical, false),
    }
}

fn git_common_root(dir: &Path) -> Option<PathBuf> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let common = PathBuf::from(String::from_utf8(out.stdout).ok()?.trim());
    common.parent()?.canonicalize().ok()
}

/// Longest project name, in characters.
pub(crate) const NAME_MAX: usize = 40;

/// A trimmed name cut to [`NAME_MAX`] characters; `None` when empty.
pub(crate) fn clip_name(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    Some(s.chars().take(NAME_MAX).collect::<String>().trim_end().to_string())
}

/// A default name from the project's own files: the first `# ` heading of its README, else the `[package]` name
/// in `Cargo.toml`, else `name` in `package.json`. Cut to 40 characters.
pub fn readme_name(dir: &Path) -> Option<String> {
    readme_heading(dir).or_else(|| cargo_name(dir)).or_else(|| package_json_name(dir))
}

fn readme_heading(dir: &Path) -> Option<String> {
    let text = ["README.md", "README", "readme.md", "Readme.md"].iter().find_map(|f| std::fs::read_to_string(dir.join(f)).ok())?;
    text.lines().find_map(|l| l.strip_prefix("# ")).and_then(clip_name)
}

fn cargo_name(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("Cargo.toml")).ok()?;
    let mut in_package = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        if key.trim() == "name" {
            return clip_name(value.trim().trim_matches(|c| c == '"' || c == '\''));
        }
    }
    None
}

fn package_json_name(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("package.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    clip_name(v.get("name")?.as_str()?)
}
