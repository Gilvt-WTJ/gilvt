use crate::{Access, Board, BoardError, CardId, Kind, NameSource, ProjectId, SessionRef, Status};
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One board mutation. Serialised as `{"op": "...", ...}` for IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    Add {
        project_dir: PathBuf,
        title: String,
        parent: Option<CardId>,
        #[serde(default)]
        task: bool,
        #[serde(default)]
        note: Option<String>,
    },
    AddMany {
        project_dir: PathBuf,
        parent: Option<CardId>,
        titles: Vec<String>,
    },
    SetStatus {
        id: CardId,
        status: Status,
        #[serde(default)]
        note: Option<String>,
        /// Sent from the GUI: a station the user marks done there is already read.
        #[serde(default)]
        by_user: bool,
    },
    Note {
        id: CardId,
        text: String,
    },
    SetNotes {
        id: CardId,
        text: String,
    },
    Rename {
        id: CardId,
        title: String,
    },
    Move {
        id: CardId,
        parent: Option<CardId>,
        #[serde(default)]
        before: Option<CardId>,
    },
    Delete {
        id: CardId,
    },
    /// Deletes a task together with its changes (unlike `Delete`, which keeps them as ungrouped).
    DeleteTree {
        id: CardId,
    },
    /// Removes a project and every card in it from the board.
    DeleteProject {
        project: ProjectId,
    },
    Link {
        id: CardId,
    },
    /// A user's rename: it wins over every automatic name from then on.
    RenameProject {
        project: ProjectId,
        name: String,
    },
    /// An agent's name for the project at `project_dir` (created if new); ignored when the user named it.
    NameProject {
        project_dir: PathBuf,
        name: String,
    },
    MarkRead {
        ids: Vec<CardId>,
    },
    /// Every unread station, or only those of `project`.
    MarkAllRead {
        #[serde(default)]
        project: Option<ProjectId>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// The cards created or touched, in input order.
    pub ids: Vec<CardId>,
    pub project: ProjectId,
    /// What the write removed that can no longer be read back (a deleted project's name), for the message.
    pub label: Option<String>,
}

const STEP: i64 = 1000;

impl Board {
    /// Applies `op` in one `BEGIN IMMEDIATE` transaction. `now` is unix seconds; `by` is the agent session the
    /// change is attributed to, when known.
    pub fn apply(&mut self, op: &Op, by: Option<&SessionRef>, now: i64) -> Result<Applied, BoardError> {
        if self.access() == Access::ReadOnlyNewer {
            return Err(BoardError::NewerVersion);
        }
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let applied = apply_in(&tx, op, by, now)?;
        tx.commit()?;
        Ok(applied)
    }

    /// Records that this session has now seen the current notes of `cards` (unknown ids are skipped).
    pub fn mark_notes_seen(&mut self, agent: &str, session_id: &str, cards: &[CardId]) -> Result<(), BoardError> {
        if self.access() == Access::ReadOnlyNewer {
            return Err(BoardError::NewerVersion);
        }
        if cards.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let s = SessionRef { agent: agent.into(), session_id: session_id.into() };
        for id in cards {
            mark_seen(&tx, *id, &s, crate::timefmt::now_unix())?;
        }
        tx.commit()?;
        Ok(())
    }
}

fn mark_seen(tx: &Transaction, card: CardId, s: &SessionRef, now: i64) -> Result<(), BoardError> {
    let notes: Option<String> = tx.query_row("SELECT notes FROM cards WHERE id = ?1", [card], |r| r.get(0)).optional()?;
    let Some(notes) = notes else { return Ok(()) };
    tx.execute(
        "INSERT INTO note_seen (agent, session_id, card_id, notes_hash, at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (agent, session_id, card_id) DO UPDATE SET notes_hash = excluded.notes_hash, at = excluded.at",
        params![s.agent, s.session_id, card, crate::query::notes_hash(&notes), now],
    )?;
    Ok(())
}

struct CardRow {
    project: ProjectId,
    parent: Option<CardId>,
    kind: Kind,
}

fn card_row(tx: &Transaction, id: CardId) -> Result<CardRow, BoardError> {
    let row = tx
        .query_row("SELECT project_id, parent_id, kind FROM cards WHERE id = ?1", [id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?, r.get::<_, String>(2)?))
        })
        .optional()?;
    let (project, parent, kind) = row.ok_or(BoardError::NotFound(id))?;
    let kind = Kind::parse(&kind).ok_or_else(|| BoardError::Sql(format!("卡片 {id} 的类型无法识别：{kind}")))?;
    Ok(CardRow { project, parent, kind })
}

fn apply_in(tx: &Transaction, op: &Op, by: Option<&SessionRef>, now: i64) -> Result<Applied, BoardError> {
    match op {
        Op::Add { project_dir, title, parent, task, note } => {
            let title = clean_title(title)?;
            if *task && parent.is_some() {
                return Err(BoardError::Invalid("任务不能放在别的任务下面".into()));
            }
            let (project, parent_id) = target(tx, project_dir, *parent, now)?;
            let kind = if *task { Kind::Task } else { Kind::Change };
            let id = insert_card(tx, project, parent_id, kind, &title, note.as_deref().unwrap_or(""), now, by)?;
            Ok(Applied { ids: vec![id], project, label: None })
        }
        Op::AddMany { project_dir, parent, titles } => {
            let titles: Vec<String> = titles.iter().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
            if titles.is_empty() {
                return Err(BoardError::Invalid("没有要添加的标题".into()));
            }
            let (project, parent_id) = target(tx, project_dir, *parent, now)?;
            let mut ids = Vec::new();
            for t in &titles {
                ids.push(insert_card(tx, project, parent_id, Kind::Change, t, "", now, by)?);
            }
            Ok(Applied { ids, project, label: None })
        }
        Op::SetStatus { id, status, note, by_user } => {
            let c = card_row(tx, *id)?;
            let note = note.as_deref().map(str::trim).filter(|n| !n.is_empty());
            let unread = *status == Status::Done && !by_user;
            tx.execute(
                "UPDATE cards SET status = ?1, updated_at = ?2, unread = ?3 WHERE id = ?4",
                params![status.as_str(), now, unread, id],
            )?;
            let (event, role) = match status {
                Status::Todo => ("reopened", None),
                Status::Doing => ("started", Some("started")),
                Status::Done => ("done", Some("done")),
                Status::Dropped => ("dropped", None),
            };
            add_event(tx, *id, now, event, note.unwrap_or(""), by)?;
            if let Some(role) = role {
                add_link(tx, *id, by, role, now)?;
            }
            // Starting a station is reading it: its notes are not news to this session afterwards.
            if let (Status::Doing, Some(s)) = (status, by) {
                mark_seen(tx, *id, s, now)?;
            }
            Ok(Applied { ids: vec![*id], project: c.project, label: None })
        }
        Op::Note { id, text } => {
            let c = card_row(tx, *id)?;
            let text = text.trim();
            if text.is_empty() {
                return Err(BoardError::Invalid("备注不能为空".into()));
            }
            add_event(tx, *id, now, "note", text, by)?;
            touch(tx, *id, now)?;
            Ok(Applied { ids: vec![*id], project: c.project, label: None })
        }
        Op::SetNotes { id, text } => {
            let c = card_row(tx, *id)?;
            tx.execute("UPDATE cards SET notes = ?1, updated_at = ?2 WHERE id = ?3", params![text, now, id])?;
            Ok(Applied { ids: vec![*id], project: c.project, label: None })
        }
        Op::Rename { id, title } => {
            let c = card_row(tx, *id)?;
            let title = clean_title(title)?;
            let old: String = tx.query_row("SELECT title FROM cards WHERE id = ?1", [id], |r| r.get(0))?;
            tx.execute("UPDATE cards SET title = ?1, updated_at = ?2 WHERE id = ?3", params![title, now, id])?;
            add_event(tx, *id, now, "renamed", &format!("{old} → {title}"), by)?;
            Ok(Applied { ids: vec![*id], project: c.project, label: None })
        }
        Op::Move { id, parent, before } => {
            let c = card_row(tx, *id)?;
            move_card(tx, *id, &c, *parent, *before, now)?;
            add_event(tx, *id, now, "moved", &parent.map(|p| format!("→ #{p}")).unwrap_or_default(), by)?;
            Ok(Applied { ids: vec![*id], project: c.project, label: None })
        }
        Op::Delete { id } => {
            let c = card_row(tx, *id)?;
            // A task's changes outlive it as ungrouped ones rather than vanishing with it.
            tx.execute("UPDATE cards SET parent_id = NULL WHERE parent_id = ?1", [id])?;
            tx.execute("DELETE FROM events WHERE card_id = ?1", [id])?;
            tx.execute("DELETE FROM card_sessions WHERE card_id = ?1", [id])?;
            tx.execute("DELETE FROM note_seen WHERE card_id = ?1", [id])?;
            tx.execute("DELETE FROM cards WHERE id = ?1", [id])?;
            Ok(Applied { ids: vec![*id], project: c.project, label: None })
        }
        Op::DeleteTree { id } => {
            let c = card_row(tx, *id)?;
            let mut ids = vec![*id];
            let mut q = tx.prepare("SELECT id FROM cards WHERE parent_id = ?1 ORDER BY \"order\", id")?;
            for child in q.query_map([id], |r| r.get::<_, CardId>(0))? {
                ids.push(child?);
            }
            drop(q);
            tx.execute("DELETE FROM events WHERE card_id IN (SELECT id FROM cards WHERE id = ?1 OR parent_id = ?1)", [id])?;
            tx.execute(
                "DELETE FROM card_sessions WHERE card_id IN (SELECT id FROM cards WHERE id = ?1 OR parent_id = ?1)",
                [id],
            )?;
            tx.execute("DELETE FROM note_seen WHERE card_id IN (SELECT id FROM cards WHERE id = ?1 OR parent_id = ?1)", [id])?;
            tx.execute("DELETE FROM cards WHERE parent_id = ?1", [id])?;
            tx.execute("DELETE FROM cards WHERE id = ?1", [id])?;
            Ok(Applied { ids, project: c.project, label: None })
        }
        Op::DeleteProject { project } => {
            let exists: Option<i64> = tx.query_row("SELECT id FROM projects WHERE id = ?1", [project], |r| r.get(0)).optional()?;
            if exists.is_none() {
                return Err(BoardError::Invalid(format!("项目 {project} 不存在")));
            }
            let name: String = tx.query_row("SELECT name FROM projects WHERE id = ?1", [project], |r| r.get(0))?;
            tx.execute("DELETE FROM card_sessions WHERE card_id IN (SELECT id FROM cards WHERE project_id = ?1)", [project])?;
            tx.execute("DELETE FROM note_seen WHERE card_id IN (SELECT id FROM cards WHERE project_id = ?1)", [project])?;
            tx.execute("DELETE FROM events WHERE card_id IN (SELECT id FROM cards WHERE project_id = ?1)", [project])?;
            tx.execute("DELETE FROM cards WHERE project_id = ?1", [project])?;
            tx.execute("DELETE FROM projects WHERE id = ?1", [project])?;
            Ok(Applied { ids: vec![], project: *project, label: Some(name) })
        }
        Op::Link { id } => {
            let c = card_row(tx, *id)?;
            let by = by.ok_or_else(|| BoardError::Invalid("没有可关联的会话".into()))?;
            add_link(tx, *id, Some(by), "manual", now)?;
            mark_seen(tx, *id, by, now)?;
            Ok(Applied { ids: vec![*id], project: c.project, label: None })
        }
        Op::RenameProject { project, name } => {
            let name = name.trim();
            if name.is_empty() {
                return Err(BoardError::Invalid("项目名不能为空".into()));
            }
            let n = tx.execute("UPDATE projects SET name = ?1, name_source = 'user' WHERE id = ?2", params![name, project])?;
            if n == 0 {
                return Err(BoardError::Invalid(format!("项目 {project} 不存在")));
            }
            Ok(Applied { ids: vec![], project: *project, label: None })
        }
        Op::NameProject { project_dir, name } => {
            let name = crate::project::clip_name(name).ok_or_else(|| BoardError::Invalid("项目名不能为空".into()))?;
            let project = ensure_project(tx, project_dir, now)?;
            tx.execute(
                "UPDATE projects SET name = ?1, name_source = 'agent' WHERE id = ?2 AND name_source != 'user'",
                params![name, project],
            )?;
            let current: String = tx.query_row("SELECT name FROM projects WHERE id = ?1", [project], |r| r.get(0))?;
            Ok(Applied { ids: vec![], project, label: Some(current) })
        }
        Op::MarkRead { ids } => {
            let mut project = 0;
            for id in ids {
                // Cards deleted meanwhile are simply skipped.
                let Some(p) = tx.query_row("SELECT project_id FROM cards WHERE id = ?1", [id], |r| r.get::<_, i64>(0)).optional()?
                else {
                    continue;
                };
                if project == 0 {
                    project = p;
                }
                tx.execute("UPDATE cards SET unread = 0 WHERE id = ?1", [id])?;
            }
            Ok(Applied { ids: ids.clone(), project, label: None })
        }
        Op::MarkAllRead { project } => {
            let mut stmt = tx.prepare("SELECT id FROM cards WHERE unread = 1 AND (?1 IS NULL OR project_id = ?1) ORDER BY id")?;
            let ids: Vec<CardId> = stmt.query_map([project], |r| r.get(0))?.collect::<Result<_, _>>()?;
            drop(stmt);
            tx.execute("UPDATE cards SET unread = 0 WHERE unread = 1 AND (?1 IS NULL OR project_id = ?1)", [project])?;
            Ok(Applied { ids, project: project.unwrap_or(0), label: None })
        }
    }
}

fn clean_title(t: &str) -> Result<String, BoardError> {
    let t = t.trim();
    if t.is_empty() {
        return Err(BoardError::Invalid("标题不能为空".into()));
    }
    Ok(t.to_string())
}

/// Where a new card goes: under `parent` (which must be a task, and fixes the project), else the ungrouped list
/// of `project_dir`'s project, created on first use.
fn target(
    tx: &Transaction,
    project_dir: &Path,
    parent: Option<CardId>,
    now: i64,
) -> Result<(ProjectId, Option<CardId>), BoardError> {
    if let Some(p) = parent {
        let row = card_row(tx, p)?;
        if row.kind != Kind::Task {
            return Err(BoardError::Invalid(format!("#{p} 不是任务，不能在它下面添加")));
        }
        return Ok((row.project, Some(p)));
    }
    Ok((ensure_project(tx, project_dir, now)?, None))
}

fn ensure_project(tx: &Transaction, dir: &Path, now: i64) -> Result<ProjectId, BoardError> {
    let path = dir.to_string_lossy().into_owned();
    if let Some(id) = tx.query_row("SELECT id FROM projects WHERE path = ?1", [&path], |r| r.get(0)).optional()? {
        return Ok(id);
    }
    let (name, source) = match crate::project::readme_name(dir) {
        Some(n) => (n, NameSource::Readme),
        None => (dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone()), NameSource::Dir),
    };
    let order: i64 = tx.query_row("SELECT COALESCE(MAX(\"order\"), 0) + ?1 FROM projects", [STEP], |r| r.get(0))?;
    tx.execute(
        "INSERT INTO projects (path, name, color, \"order\", created_at, name_source) VALUES (?1, ?2, NULL, ?3, ?4, ?5)",
        params![path, name, order, now, source.as_str()],
    )?;
    Ok(tx.last_insert_rowid())
}

#[allow(clippy::too_many_arguments)]
fn insert_card(
    tx: &Transaction,
    project: ProjectId,
    parent: Option<CardId>,
    kind: Kind,
    title: &str,
    notes: &str,
    now: i64,
    by: Option<&SessionRef>,
) -> Result<CardId, BoardError> {
    let order: i64 = tx.query_row(
        "SELECT COALESCE(MAX(\"order\"), 0) + ?1 FROM cards WHERE project_id = ?2 AND parent_id IS ?3",
        params![STEP, project, parent],
        |r| r.get(0),
    )?;
    let status = (kind == Kind::Change).then_some(Status::Todo.as_str());
    tx.execute(
        "INSERT INTO cards (project_id, parent_id, kind, title, status, notes, \"order\", created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
        params![project, parent, kind.as_str(), title, status, notes, order, now],
    )?;
    let id = tx.last_insert_rowid();
    add_event(tx, id, now, "created", "", by)?;
    add_link(tx, id, by, "created", now)?;
    Ok(id)
}

fn add_event(
    tx: &Transaction,
    card: CardId,
    now: i64,
    kind: &str,
    text: &str,
    by: Option<&SessionRef>,
) -> Result<(), BoardError> {
    tx.execute(
        "INSERT INTO events (card_id, at, kind, text, agent, session_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![card, now, kind, text, by.map(|s| &s.agent), by.map(|s| &s.session_id)],
    )?;
    Ok(())
}

fn add_link(tx: &Transaction, card: CardId, by: Option<&SessionRef>, role: &str, now: i64) -> Result<(), BoardError> {
    let Some(s) = by else { return Ok(()) };
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM card_sessions WHERE card_id = ?1 AND agent = ?2 AND session_id = ?3 AND role = ?4)",
        params![card, s.agent, s.session_id, role],
        |r| r.get(0),
    )?;
    if !exists {
        tx.execute(
            "INSERT INTO card_sessions (card_id, agent, session_id, role, at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![card, s.agent, s.session_id, role, now],
        )?;
    }
    Ok(())
}

fn touch(tx: &Transaction, card: CardId, now: i64) -> Result<(), BoardError> {
    tx.execute("UPDATE cards SET updated_at = ?1 WHERE id = ?2", params![now, card])?;
    Ok(())
}

fn move_card(
    tx: &Transaction,
    id: CardId,
    c: &CardRow,
    parent: Option<CardId>,
    before: Option<CardId>,
    now: i64,
) -> Result<(), BoardError> {
    if c.kind == Kind::Task && parent.is_some() {
        return Err(BoardError::Invalid("任务不能放在别的任务下面".into()));
    }
    if let Some(p) = parent {
        let pr = card_row(tx, p)?;
        if pr.kind != Kind::Task || pr.project != c.project {
            return Err(BoardError::Invalid(format!("#{p} 不是同一项目里的任务")));
        }
    }
    let order = match before {
        Some(b) if b == id => return Err(BoardError::Invalid("不能放到自己前面".into())),
        Some(b) => {
            let br = card_row(tx, b)?;
            if br.project != c.project || br.parent != parent {
                return Err(BoardError::Invalid(format!("#{b} 不在目标位置的同一列表里")));
            }
            order_before(tx, c.project, parent, id, b)?
        }
        None => tx.query_row(
            "SELECT COALESCE(MAX(\"order\"), 0) + ?1 FROM cards WHERE project_id = ?2 AND parent_id IS ?3 AND id != ?4",
            params![STEP, c.project, parent, id],
            |r| r.get(0),
        )?,
    };
    tx.execute(
        "UPDATE cards SET parent_id = ?1, \"order\" = ?2, updated_at = ?3 WHERE id = ?4",
        params![parent, order, now, id],
    )?;
    Ok(())
}

/// An `order` value that sorts `moving` directly before `before`: the mean of the neighbours, renumbering the
/// whole list when they are adjacent integers.
fn order_before(
    tx: &Transaction,
    project: ProjectId,
    parent: Option<CardId>,
    moving: CardId,
    before: CardId,
) -> Result<i64, BoardError> {
    for attempt in 0..2 {
        let at: i64 = tx.query_row("SELECT \"order\" FROM cards WHERE id = ?1", [before], |r| r.get(0))?;
        let prev: Option<i64> = tx.query_row(
            "SELECT MAX(\"order\") FROM cards WHERE project_id = ?1 AND parent_id IS ?2 AND id != ?3 AND \"order\" < ?4",
            params![project, parent, moving, at],
            |r| r.get(0),
        )?;
        match prev {
            None => return Ok(at - STEP),
            Some(p) if at - p >= 2 => return Ok(p + (at - p) / 2),
            Some(_) if attempt == 0 => renumber(tx, project, parent, moving)?,
            Some(_) => break,
        }
    }
    Err(BoardError::Sql("无法为卡片排序".into()))
}

fn renumber(tx: &Transaction, project: ProjectId, parent: Option<CardId>, skip: CardId) -> Result<(), BoardError> {
    let ids: Vec<i64> = {
        let mut stmt = tx.prepare(
            "SELECT id FROM cards WHERE project_id = ?1 AND parent_id IS ?2 AND id != ?3 ORDER BY \"order\", id",
        )?;
        let rows = stmt.query_map(params![project, parent, skip], |r| r.get(0))?;
        rows.collect::<Result<_, _>>()?
    };
    for (i, id) in ids.iter().enumerate() {
        tx.execute("UPDATE cards SET \"order\" = ?1 WHERE id = ?2", params![(i as i64 + 1) * STEP, id])?;
    }
    Ok(())
}
