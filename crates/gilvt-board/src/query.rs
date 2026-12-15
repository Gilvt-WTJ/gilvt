use crate::{Board, BoardError, CardId, Kind, NameSource, ProjectId, SessionRef, Status};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LinkView {
    pub session: SessionRef,
    pub role: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CardView {
    pub id: CardId,
    pub kind: Kind,
    pub title: String,
    /// `None` for a task whose state is summarised from its changes (see [`task_status`]).
    pub status: Option<Status>,
    pub notes: String,
    pub sessions: Vec<LinkView>,
    pub updated_at: i64,
    /// Became done and the user has not looked at it yet.
    pub unread: bool,
    /// Time of its newest event (0 when it has none).
    pub last_event_at: i64,
    /// Text of its last non-empty `done` event.
    pub conclusion: Option<String>,
    /// Time of its last transition into doing (`started` event).
    pub doing_since: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TaskView {
    pub card: CardView,
    pub changes: Vec<CardView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectView {
    pub id: ProjectId,
    pub name: String,
    pub name_source: NameSource,
    pub path: PathBuf,
    pub color: Option<String>,
    /// The directory no longer exists.
    pub missing: bool,
    pub tasks: Vec<TaskView>,
    /// Changes not under any task (the 未分组 line).
    pub loose: Vec<CardView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    pub projects: Vec<ProjectView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectRef {
    pub id: ProjectId,
    pub name: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EventView {
    pub at: i64,
    pub kind: String,
    pub text: String,
    pub session: Option<SessionRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardDetail {
    pub card: CardView,
    pub project: ProjectRef,
    /// The task a change belongs to.
    pub task: Option<(CardId, String)>,
    /// 1-based place among its siblings (a change among its task's changes, a task among the project's tasks)
    /// and the sibling count.
    pub position: (usize, usize),
    pub events: Vec<EventView>,
    pub conclusion: Option<String>,
    /// Every card on its line in order (itself included, at `position.0 - 1`) with its status (a task's
    /// summarised from its changes).
    pub siblings: Vec<(CardId, Status)>,
    /// The project's directory no longer exists.
    pub missing: bool,
}

/// A task's own status, else summarised from its changes: all dropped = dropped, all the rest done = done,
/// anything started = doing, otherwise todo.
pub fn task_status(t: &TaskView) -> Status {
    if let Some(s) = t.card.status {
        return s;
    }
    let live: Vec<_> = t.changes.iter().filter(|c| c.status != Some(Status::Dropped)).collect();
    if live.is_empty() {
        return if t.changes.is_empty() { Status::Todo } else { Status::Dropped };
    }
    if live.iter().all(|c| c.status == Some(Status::Done)) {
        Status::Done
    } else if live.iter().any(|c| matches!(c.status, Some(Status::Doing | Status::Done))) {
        Status::Doing
    } else {
        Status::Todo
    }
}

fn bad(what: &str, v: &str) -> BoardError {
    BoardError::Sql(format!("无法识别的{what}：{v}"))
}

impl Board {
    /// The whole board, read in one transaction so it is consistent.
    pub fn snapshot(&self) -> Result<Snapshot, BoardError> {
        let tx = self.conn.unchecked_transaction()?;
        read_snapshot(&tx)
    }

    /// The snapshot plus every card's events, read in one transaction (for export).
    pub(crate) fn snapshot_with_events(&self) -> Result<(Snapshot, HashMap<CardId, Vec<EventView>>), BoardError> {
        let tx = self.conn.unchecked_transaction()?;
        let snap = read_snapshot(&tx)?;
        let mut events: HashMap<CardId, Vec<EventView>> = HashMap::new();
        let mut stmt = tx.prepare("SELECT card_id, at, kind, text, agent, session_id FROM events ORDER BY at, id")?;
        let rows = stmt.query_map([], |r| {
            let agent: Option<String> = r.get(4)?;
            let session_id: Option<String> = r.get(5)?;
            Ok((
                r.get::<_, i64>(0)?,
                EventView {
                    at: r.get(1)?,
                    kind: r.get(2)?,
                    text: r.get(3)?,
                    session: agent.zip(session_id).map(|(agent, session_id)| SessionRef { agent, session_id }),
                },
            ))
        })?;
        for row in rows {
            let (card, e) = row?;
            events.entry(card).or_default().push(e);
        }
        Ok((snap, events))
    }

}

fn read_snapshot(tx: &rusqlite::Connection) -> Result<Snapshot, BoardError> {
    {
        let mut links: HashMap<CardId, Vec<LinkView>> = HashMap::new();
        {
            let mut stmt = tx.prepare("SELECT card_id, agent, session_id, role, at FROM card_sessions ORDER BY at, rowid")?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    LinkView {
                        session: SessionRef { agent: r.get(1)?, session_id: r.get(2)? },
                        role: r.get(3)?,
                        at: r.get(4)?,
                    },
                ))
            })?;
            for row in rows {
                let (card, link) = row?;
                links.entry(card).or_default().push(link);
            }
        }
        let mut last_event: HashMap<CardId, i64> = HashMap::new();
        {
            let mut stmt = tx.prepare("SELECT card_id, MAX(at) FROM events GROUP BY card_id")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
            for row in rows {
                let (card, at) = row?;
                last_event.insert(card, at);
            }
        }
        let mut conclusion: HashMap<CardId, String> = HashMap::new();
        let mut doing_since: HashMap<CardId, i64> = HashMap::new();
        {
            let mut stmt = tx.prepare("SELECT card_id, at, kind, text FROM events WHERE kind IN ('done', 'started') ORDER BY at, id")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?;
            for row in rows {
                let (card, at, kind, text) = row?;
                if kind == "started" {
                    doing_since.insert(card, at);
                } else if !text.is_empty() {
                    conclusion.insert(card, text);
                }
            }
        }
        // (project, parent, view) in display order.
        let mut cards: Vec<(ProjectId, Option<CardId>, CardView)> = Vec::new();
        {
            let mut stmt = tx.prepare(
                "SELECT id, project_id, parent_id, kind, title, status, notes, updated_at, unread FROM cards ORDER BY \"order\", id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<String>>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, bool>(8)?,
                ))
            })?;
            for row in rows {
                let (id, project, parent, kind, title, status, notes, updated_at, unread) = row?;
                let kind = Kind::parse(&kind).ok_or_else(|| bad("类型", &kind))?;
                let status = match status {
                    Some(s) => Some(Status::parse(&s).ok_or_else(|| bad("状态", &s))?),
                    None => None,
                };
                let sessions = links.remove(&id).unwrap_or_default();
                cards.push((project, parent, CardView {
                    id,
                    kind,
                    title,
                    status,
                    notes,
                    sessions,
                    updated_at,
                    unread,
                    last_event_at: last_event.get(&id).copied().unwrap_or(0),
                    conclusion: conclusion.remove(&id),
                    doing_since: doing_since.get(&id).copied(),
                }));
            }
        }
        let mut projects = Vec::new();
        let mut stmt = tx.prepare("SELECT id, path, name, color, name_source FROM projects ORDER BY \"order\", id")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        for row in rows {
            let (id, path, name, color, source) = row?;
            let name_source = NameSource::parse(&source).ok_or_else(|| bad("名称来源", &source))?;
            let mut tasks: Vec<TaskView> = Vec::new();
            let mut loose = Vec::new();
            for (_, _, c) in cards.iter().filter(|(p, parent, c)| *p == id && parent.is_none() && c.kind == Kind::Task) {
                tasks.push(TaskView { card: c.clone(), changes: Vec::new() });
            }
            for (_, parent, c) in cards.iter().filter(|(p, _, c)| *p == id && c.kind == Kind::Change) {
                match parent.and_then(|pid| tasks.iter_mut().find(|t| t.card.id == pid)) {
                    Some(t) => t.changes.push(c.clone()),
                    None => loose.push(c.clone()),
                }
            }
            let missing = !Path::new(&path).exists();
            projects.push(ProjectView { id, name, name_source, path: PathBuf::from(path), color, missing, tasks, loose });
        }
        Ok(Snapshot { projects })
    }
}

impl Board {
    pub fn card_detail(&self, id: CardId) -> Result<CardDetail, BoardError> {
        let snap = self.snapshot()?;
        for p in &snap.projects {
            let changes = |cs: &[CardView]| cs.iter().map(|c| (c.id, c.status.unwrap_or(Status::Todo))).collect::<Vec<_>>();
            let found = p.tasks.iter().enumerate().find_map(|(ti, t)| {
                if t.card.id == id {
                    let siblings = p.tasks.iter().map(|t| (t.card.id, task_status(t))).collect();
                    return Some((t.card.clone(), None, (ti + 1, p.tasks.len()), siblings));
                }
                let ci = t.changes.iter().position(|c| c.id == id)?;
                Some((t.changes[ci].clone(), Some((t.card.id, t.card.title.clone())), (ci + 1, t.changes.len()), changes(&t.changes)))
            });
            let found = found.or_else(|| {
                let li = p.loose.iter().position(|c| c.id == id)?;
                Some((p.loose[li].clone(), None, (li + 1, p.loose.len()), changes(&p.loose)))
            });
            let Some((card, task, position, siblings)) = found else { continue };
            let events = self.events(id)?;
            let conclusion = events
                .iter()
                .rev()
                .find(|e| e.kind == "done" && !e.text.is_empty())
                .map(|e| e.text.clone())
                .or_else(|| (!card.notes.is_empty()).then(|| card.notes.clone()));
            let project = ProjectRef { id: p.id, name: p.name.clone(), path: p.path.clone() };
            return Ok(CardDetail { card, project, task, position, events, conclusion, siblings, missing: p.missing });
        }
        Err(BoardError::NotFound(id))
    }

    fn events(&self, id: CardId) -> Result<Vec<EventView>, BoardError> {
        let mut stmt =
            self.conn.prepare("SELECT at, kind, text, agent, session_id FROM events WHERE card_id = ?1 ORDER BY at, id")?;
        let rows = stmt.query_map([id], |r| {
            let agent: Option<String> = r.get(3)?;
            let session_id: Option<String> = r.get(4)?;
            Ok(EventView {
                at: r.get(0)?,
                kind: r.get(1)?,
                text: r.get(2)?,
                session: agent.zip(session_id).map(|(agent, session_id)| SessionRef { agent, session_id }),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every card this session touched, by id.
    pub fn cards_for_session(&self, s: &SessionRef) -> Result<Vec<CardId>, BoardError> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT card_id FROM card_sessions WHERE agent = ?1 AND session_id = ?2 ORDER BY card_id")?;
        let rows = stmt.query_map([&s.agent, &s.session_id], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The first `todo` change in task order, then station order, skipping finished and dropped tasks; ungrouped
    /// changes come last. `None` when the project is unknown or nothing is left to start.
    pub fn next(&self, project_dir: &Path) -> Result<Option<CardId>, BoardError> {
        let snap = self.snapshot()?;
        let Some(p) = snap.projects.iter().find(|p| p.path == project_dir) else { return Ok(None) };
        let todo = |c: &&CardView| c.status == Some(Status::Todo);
        for t in &p.tasks {
            if matches!(task_status(t), Status::Done | Status::Dropped) {
                continue;
            }
            if let Some(c) = t.changes.iter().find(todo) {
                return Ok(Some(c.id));
            }
        }
        Ok(p.loose.iter().find(todo).map(|c| c.id))
    }

    /// (done changes, changes not dropped) across the project; `None` when the project is unknown or has none.
    pub fn progress(&self, project_dir: &Path) -> Result<Option<(usize, usize)>, BoardError> {
        let snap = self.snapshot()?;
        let Some(p) = snap.projects.iter().find(|p| p.path == project_dir) else { return Ok(None) };
        let all = p.tasks.iter().flat_map(|t| t.changes.iter()).chain(p.loose.iter());
        let (mut done, mut total) = (0, 0);
        for c in all.filter(|c| c.status != Some(Status::Dropped)) {
            total += 1;
            if c.status == Some(Status::Done) {
                done += 1;
            }
        }
        Ok((total > 0).then_some((done, total)))
    }
}

/// A station whose notes changed since a session last saw them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoteUpdate {
    pub id: CardId,
    pub title: String,
    pub notes: String,
}

/// Stable across gilvt versions (unlike `DefaultHasher`): FNV-1a 64, hex.
pub(crate) fn notes_hash(notes: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in notes.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

impl Board {
    /// The open (todo / doing) cards linked to this session whose notes differ from what it last saw. Cards with
    /// empty notes are left out (a cleared note is not news), as is a card it never saw whose notes are empty.
    pub fn notes_changed_for(&self, agent: &str, session_id: &str) -> Result<Vec<NoteUpdate>, BoardError> {
        let mut stmt = self.conn.prepare(
            "SELECT c.id, c.title, c.notes, s.notes_hash FROM cards c
               LEFT JOIN note_seen s ON s.agent = ?1 AND s.session_id = ?2 AND s.card_id = c.id
              WHERE c.id IN (SELECT card_id FROM card_sessions WHERE agent = ?1 AND session_id = ?2)
                AND c.status IN ('todo', 'doing')
              ORDER BY c.id",
        )?;
        let rows = stmt.query_map([agent, session_id], |r| {
            Ok((r.get::<_, CardId>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, title, notes, seen) = row?;
            if notes.trim().is_empty() || seen.as_deref() == Some(notes_hash(&notes).as_str()) {
                continue;
            }
            out.push(NoteUpdate { id, title, notes });
        }
        Ok(out)
    }
}
