//! Deletes on the board (spec 删除入口): what the confirm bar asks, and the one delete waiting out its 5-second
//! undo window. A pending delete is not written yet: the map is drawn from the snapshot with it already applied.

use std::time::{Duration, Instant};

use gilvt_board::{CardId, Op, ProjectId, Snapshot};

use super::BoardUi;

/// How long 「撤销」 stays before the delete is written.
pub const UNDO_WINDOW: Duration = Duration::from_secs(5);

/// What the confirm bar asks about.
#[derive(Clone, Debug, PartialEq)]
pub enum Confirm {
    /// A station (a change card).
    Card { id: CardId, title: String },
    /// A task and its `n` stations.
    Task { id: CardId, title: String, n: usize },
    /// A whole project.
    Project { id: ProjectId, name: String, tasks: usize, stations: usize },
}

impl Confirm {
    /// What to confirm for deleting card `id` (a task gets the two-way bar), from `snap`.
    pub fn for_card(snap: &Snapshot, id: CardId, title: String) -> Confirm {
        let task = snap.projects.iter().flat_map(|p| p.tasks.iter()).find(|t| t.card.id == id);
        match task {
            Some(t) => Confirm::Task { id, title, n: t.changes.len() },
            None => Confirm::Card { id, title },
        }
    }

    pub fn for_project(snap: &Snapshot, id: ProjectId) -> Option<Confirm> {
        let p = snap.projects.iter().find(|p| p.id == id)?;
        let stations = p.tasks.iter().map(|t| t.changes.len()).sum::<usize>() + p.loose.len();
        Some(Confirm::Project { id, name: p.name.clone(), tasks: p.tasks.len(), stations })
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Confirm::Card { .. } => "card",
            Confirm::Task { .. } => "task",
            Confirm::Project { .. } => "project",
        }
    }

    pub fn id(&self) -> i64 {
        match self {
            Confirm::Card { id, .. } | Confirm::Task { id, .. } => *id,
            Confirm::Project { id, .. } => *id,
        }
    }
}

/// The answer to the confirm bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteChoice {
    Cancel,
    /// The station, the task with all its stations, or the project.
    Delete,
    /// The task only; its stations move to 未分组.
    TaskOnly,
}

impl DeleteChoice {
    /// The op for answering `confirm` this way (None: cancel).
    pub fn op(self, confirm: &Confirm) -> Option<Op> {
        match (self, confirm) {
            (DeleteChoice::Cancel, _) => None,
            (DeleteChoice::Delete, Confirm::Card { id, .. }) => Some(Op::Delete { id: *id }),
            (DeleteChoice::Delete, Confirm::Task { id, .. }) => Some(Op::DeleteTree { id: *id }),
            (DeleteChoice::TaskOnly, Confirm::Task { id, .. }) => Some(Op::Delete { id: *id }),
            (DeleteChoice::TaskOnly, _) => None,
            (DeleteChoice::Delete, Confirm::Project { id, .. }) => Some(Op::DeleteProject { project: *id }),
        }
    }
}

/// A confirmed delete not yet written.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingDelete {
    pub op: Op,
    /// The undo note: 「已删除 #12」.
    pub label: String,
    pub deadline: Instant,
}

impl PendingDelete {
    pub fn new(op: Op, label: String, now: Instant) -> Self {
        PendingDelete { op, label, deadline: now + UNDO_WINDOW }
    }
}

/// The undo note for `confirm`.
pub fn label(confirm: &Confirm) -> String {
    let english = crate::i18n::english();
    match confirm {
        Confirm::Card { id, .. } | Confirm::Task { id, .. } => {
            if english {
                format!("Deleted #{id}")
            } else {
                format!("已删除 #{id}")
            }
        }
        Confirm::Project { name, .. } => {
            if english {
                format!("Removed “{name}”")
            } else {
                format!("已移除「{name}」")
            }
        }
    }
}

/// Puts `new` in the one slot; returns the op it pushed out (to be written now).
pub fn place(slot: &mut Option<PendingDelete>, new: PendingDelete) -> Option<Op> {
    slot.replace(new).map(|old| old.op)
}

/// `snap` as it will be once `op` is written (delete ops only; others leave it as is).
pub fn hide(snap: &Snapshot, op: &Op) -> Snapshot {
    let mut s = snap.clone();
    match op {
        Op::DeleteProject { project } => s.projects.retain(|p| p.id != *project),
        Op::DeleteTree { id } | Op::Delete { id } => {
            let tree = matches!(op, Op::DeleteTree { .. });
            for p in &mut s.projects {
                if let Some(i) = p.tasks.iter().position(|t| t.card.id == *id) {
                    let t = p.tasks.remove(i);
                    if !tree {
                        p.loose.extend(t.changes);
                    }
                }
                for t in &mut p.tasks {
                    t.changes.retain(|c| c.id != *id);
                }
                p.loose.retain(|c| c.id != *id);
            }
        }
        _ => {}
    }
    s
}

/// Whether card `id` is anywhere in `snap`.
pub fn has_card(snap: &Snapshot, id: CardId) -> bool {
    snap.projects.iter().any(|p| p.loose.iter().any(|c| c.id == id) || p.tasks.iter().any(|t| t.card.id == id || t.changes.iter().any(|c| c.id == id)))
}

impl BoardUi {
    /// Starts `new`'s undo window: hides it from the map (clearing a selection or filter on it). Returns the op
    /// of the delete it pushed out of the slot, which must be written now.
    pub fn begin_pending(&mut self, new: PendingDelete, snap: &Snapshot) -> Option<Op> {
        let after = hide(snap, &new.op);
        if self.selected.is_some_and(|id| !has_card(&after, id)) {
            self.selected = None;
        }
        if matches!(self.filter, super::v2_model::Filter::Project(f) if !after.projects.iter().any(|p| p.id == f)) {
            self.filter = super::v2_model::Filter::All;
        }
        place(&mut self.pending_delete, new)
    }
}
