//! Board progress shown outside the board tab (spec §7.3): a project's 「done / total」 for the sidebar group
//! header, and the card a session is working on for the inspector row. Pure over a `Snapshot` (no database).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use gpui::App;
use gilvt_board::{CardView, Kind, ProjectView, SessionRef, Snapshot, Status};

/// Done / non-dropped changes of a project (tasks are not counted); None when it has no live change.
pub fn project_progress(p: &ProjectView) -> Option<(usize, usize)> {
    let changes = p.tasks.iter().flat_map(|t| t.changes.iter()).chain(p.loose.iter()).filter(|c| c.kind == Kind::Change);
    let (mut done, mut total) = (0, 0);
    for c in changes.filter(|c| c.status != Some(Status::Dropped)) {
        total += 1;
        done += usize::from(c.status == Some(Status::Done));
    }
    (total > 0).then_some((done, total))
}

/// The board project whose directory is `dir` (already resolved to the project root).
pub fn project_at<'a>(snapshot: &'a Snapshot, dir: &Path) -> Option<&'a ProjectView> {
    snapshot.projects.iter().find(|p| p.path == dir)
}

/// The doing change a session works on: of its linked doing changes, the one linked most recently.
/// Returns the project, the card and (for a change under a task) that task with its own progress.
pub struct Working<'a> {
    pub project: &'a ProjectView,
    pub card: &'a CardView,
    pub task: Option<(&'a CardView, usize, usize)>,
}

pub fn working_card<'a>(snapshot: &'a Snapshot, session: &SessionRef) -> Option<Working<'a>> {
    let linked = |c: &CardView| c.sessions.iter().filter(|l| &l.session == session).map(|l| l.at).max();
    let mut best: Option<(i64, Working<'a>)> = None;
    for project in &snapshot.projects {
        let under = project.tasks.iter().flat_map(|t| t.changes.iter().map(move |c| (c, Some(t)))).chain(project.loose.iter().map(|c| (c, None)));
        for (card, task) in under.filter(|(c, _)| c.kind == Kind::Change && c.status == Some(Status::Doing)) {
            let Some(at) = linked(card) else { continue };
            if best.as_ref().is_some_and(|(b, _)| *b >= at) {
                continue;
            }
            let task = task.map(|t| {
                let live: Vec<_> = t.changes.iter().filter(|c| c.status != Some(Status::Dropped)).collect();
                (&t.card, live.iter().filter(|c| c.status == Some(Status::Done)).count(), live.len())
            });
            best = Some((at, Working { project, card, task }));
        }
    }
    best.map(|(_, w)| w)
}

/// `看板 #5 title · 任务 #3 2/5` (no task part for a loose change).
pub fn row_text(w: &Working) -> String {
    let head = format!("{} #{} {}", crate::i18n::text("看板", "Board"), w.card.id, w.card.title);
    match w.task {
        Some((t, done, total)) => format!("{head} · {} #{} {done}/{total}", crate::i18n::text("任务", "Task"), t.id),
        None => head,
    }
}

/// `看板 4/9` / `Board 4/9`.
pub fn progress_text(done: usize, total: usize) -> String {
    format!("{} {done}/{total}", crate::i18n::text("看板", "Board"))
}

/// The board project that contains `cwd` (equal to or under its path): no syscalls, so safe every frame. Covers
/// linked worktrees kept under the project directory; others go through [`ProjectDirCache`].
pub fn fast_path<'a>(snapshot: &'a Snapshot, cwd: &str) -> Option<&'a ProjectView> {
    let cwd = Path::new(cwd);
    snapshot.projects.iter().filter(|p| cwd.starts_with(&p.path)).max_by_key(|p| p.path.components().count())
}

/// Project roots resolved off the main thread (`git` is slow): the sidebar only reads this, a miss is "unknown".
#[derive(Default)]
pub struct ProjectDirCache {
    /// cwd -> (project root, it is just the directory itself: no git repository seen).
    dirs: HashMap<String, (PathBuf, bool)>,
    inflight: HashSet<String>,
    version: u64,
}

impl ProjectDirCache {
    /// The remembered root of `cwd`. A new board `version` first forgets the fallback entries, so a directory that
    /// became a repository (or a new worktree) is looked at again.
    pub fn get(&mut self, cwd: &str, version: u64) -> Option<PathBuf> {
        if self.version != version {
            self.version = version;
            self.dirs.retain(|_, (_, fallback)| !*fallback);
        }
        self.dirs.get(cwd).map(|(d, _)| d.clone())
    }

    /// Marks `cwd` as being resolved; false when it already is (or is known).
    pub fn begin(&mut self, cwd: &str) -> bool {
        !self.dirs.contains_key(cwd) && self.inflight.insert(cwd.to_string())
    }

    pub fn finish(&mut self, cwd: &str, dir: PathBuf, fallback: bool) {
        self.inflight.remove(cwd);
        self.dirs.insert(cwd.to_string(), (dir, fallback));
    }
}

fn cache() -> &'static Mutex<ProjectDirCache> {
    static CACHE: OnceLock<Mutex<ProjectDirCache>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// The project root of `cwd` for the sidebar, never blocking: a board project containing it, else a resolved
/// answer already cached, else None while `git` runs on the background executor (windows redraw when it is done).
pub fn project_dir(cwd: &str, snapshot: &Snapshot, version: u64, cx: &App) -> Option<PathBuf> {
    if let Some(p) = fast_path(snapshot, cwd) {
        return Some(p.path.clone());
    }
    let mut c = cache().lock().ok()?;
    if let Some(d) = c.get(cwd, version) {
        return Some(d);
    }
    if c.begin(cwd) {
        drop(c);
        resolve_in_background(cwd.to_string(), cx);
    }
    None
}

fn resolve_in_background(cwd: String, cx: &App) {
    let bg = cx.background_executor().clone();
    let async_cx = cx.to_async();
    cx.foreground_executor()
        .spawn(async move {
            let c = cwd.clone();
            let (dir, fallback) = bg
                .spawn(async move {
                    let dir = gilvt_board::resolve_project_dir(Path::new(&c));
                    let own = Path::new(&c).canonicalize().unwrap_or_else(|_| PathBuf::from(&c));
                    let fallback = dir == own;
                    (dir, fallback)
                })
                .await;
            if let Ok(mut c) = cache().lock() {
                c.finish(&cwd, dir, fallback);
            }
            let _ = async_cx.update(|cx| {
                for w in crate::workspace::workspaces(cx) {
                    let _ = w.update(cx, |_, _, cx| cx.notify());
                }
            });
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> Snapshot {
        let p = |id, path: &str| ProjectView { id, name: format!("p{id}"), path: path.into(), name_source: gilvt_board::NameSource::Dir, color: None, missing: false, tasks: vec![], loose: vec![] };
        Snapshot { projects: vec![p(1, "/work/gilvt"), p(2, "/work/gilvt/sub")] }
    }

    #[test]
    fn fast_path_matches_equal_or_nested_directories_only() {
        let s = snapshot();
        assert_eq!(fast_path(&s, "/work/gilvt").map(|p| p.id), Some(1));
        assert_eq!(fast_path(&s, "/work/gilvt/.claude/worktrees/x").map(|p| p.id), Some(1));
        assert_eq!(fast_path(&s, "/work/gilvt/sub/a").map(|p| p.id), Some(2), "the deepest project wins");
        assert_eq!(fast_path(&s, "/work/gilvt-wt"), None, "a sibling with the same prefix is not inside");
        assert!(fast_path(&s, "/other").is_none());
    }

    #[test]
    fn cache_miss_is_unknown_and_deduped_and_fallbacks_expire_with_the_board() {
        let mut c = ProjectDirCache::default();
        assert_eq!(c.get("/a", 1), None, "a miss never resolves inline");
        assert!(c.begin("/a"));
        assert!(!c.begin("/a"), "already in flight");
        c.finish("/a", "/a".into(), true);
        c.finish("/b", "/root".into(), false);
        assert_eq!((c.get("/a", 1), c.get("/b", 1)), (Some("/a".into()), Some("/root".into())));
        assert!(!c.begin("/a"), "known");
        // The board changed: the fallback is looked at again, the resolved repository root stays.
        assert_eq!((c.get("/a", 2), c.get("/b", 2)), (None, Some("/root".into())));
        assert!(c.begin("/a"));
    }
}
