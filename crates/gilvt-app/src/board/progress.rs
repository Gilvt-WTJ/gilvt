//! Board progress shown outside the board tab (spec §7.3): a project's 「done / total」 for the sidebar group
//! header, and the card a session is working on for the inspector row. Pure over a `Snapshot` (no database).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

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

/// The project root of `cwd` ([`gilvt_board::resolve_project_dir`], which runs `git`), remembered per directory
/// for the life of the process: the sidebar asks every frame, a directory's repository root rarely changes.
pub fn cached_project_dir(cwd: &str) -> PathBuf {
    static DIRS: OnceLock<Mutex<HashMap<String, PathBuf>>> = OnceLock::new();
    let dirs = DIRS.get_or_init(Default::default);
    if let Some(d) = dirs.lock().ok().and_then(|m| m.get(cwd).cloned()) {
        return d;
    }
    let dir = gilvt_board::resolve_project_dir(Path::new(cwd));
    if let Ok(mut m) = dirs.lock() {
        m.insert(cwd.to_string(), dir.clone());
    }
    dir
}
