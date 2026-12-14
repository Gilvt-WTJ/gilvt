use std::path::{Path, PathBuf};
use std::process::Command;

/// The project a directory belongs to: the main worktree root of its git repo (so every linked worktree and
/// symlinked path maps to one project), else the directory itself. Always canonical.
pub fn resolve_project_dir(cwd: &Path) -> PathBuf {
    let canonical = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    git_common_root(&canonical).unwrap_or(canonical)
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
