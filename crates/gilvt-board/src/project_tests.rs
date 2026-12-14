use super::resolve_project_dir;
use std::path::Path;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?} failed");
}

#[test]
fn worktrees_and_symlinks_resolve_to_one_project() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let repo = root.join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    let wt = root.join("wt");
    git(&repo, &["worktree", "add", "-q", wt.to_str().unwrap()]);
    let link = root.join("link");
    std::os::unix::fs::symlink(&repo, &link).unwrap();

    let main = resolve_project_dir(&repo);
    assert_eq!(main, repo);
    assert_eq!(resolve_project_dir(&wt), main);
    assert_eq!(resolve_project_dir(&link), main);
    let trailing = format!("{}/", repo.display());
    assert_eq!(resolve_project_dir(Path::new(&trailing)), main);

    let sub = repo.join("a");
    std::fs::create_dir(&sub).unwrap();
    assert_eq!(resolve_project_dir(&sub), main);
}

#[test]
fn non_git_dir_is_its_own_canonical_path() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    assert_eq!(resolve_project_dir(&dir), dir);
}
