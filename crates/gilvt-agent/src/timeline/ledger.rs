//! The subagent ledger: every subagent the session is (or was just) waiting for, read off the timeline's
//! spawner calls (Claude `Task` / `Agent`, Codex `spawn_agent`) and their nested rows.

use std::path::PathBuf;
use std::time::SystemTime;

use super::subagent::SPAWNERS;
use super::{Item, ItemStatus, Timeline, ToolItem, TurnOutcome};
use crate::summary::tool_label;

/// Tools whose calls change files (see [`Subagent::files`]).
const EDITORS: [&str; 5] = ["Edit", "Write", "MultiEdit", "NotebookEdit", "apply_patch"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubagentState {
    Running,
    Done,
    Failed,
    Interrupted,
    /// Its process went away without a completion record (not produced by the timeline itself).
    Lost,
}

/// One subagent, as the timeline knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subagent {
    /// Tool-use id / `call_id` of the parent call.
    pub id: String,
    pub agent_id: Option<String>,
    /// The call's `description`, else the agent type, else "subagent".
    pub name: String,
    pub agent_type: Option<String>,
    pub background: bool,
    pub state: SubagentState,
    pub started: Option<SystemTime>,
    pub ended: Option<SystemTime>,
    /// Label of the latest still-open call inside the subagent (`Read(foo.rs)`).
    pub current_step: Option<String>,
    /// Calls inside the subagent that have finished.
    pub steps: usize,
    pub tokens: Option<u64>,
    /// The whole final reply.
    pub result: Option<String>,
    /// Files its calls edited, first edit first, each once.
    pub files: Vec<PathBuf>,
}

/// How many subagents are running, and whether the parent is doing nothing but wait for them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SubagentLoad {
    pub running: usize,
    pub background_running: usize,
    /// The current turn's open calls are all spawners / waits on subagents, or the turn ended while
    /// background subagents still run.
    pub only_waiting: bool,
}

impl Timeline {
    /// The subagents of the latest turn, plus background subagents of earlier turns that are still running.
    pub fn subagents(&self) -> Vec<Subagent> {
        let Some((last, earlier)) = self.turns.split_last() else {
            return Vec::new();
        };
        let older = earlier
            .iter()
            .flat_map(|t| spawners(&t.items))
            .map(Subagent::of)
            .filter(|s| s.background && s.state == SubagentState::Running);
        older.chain(spawners(&last.items).map(Subagent::of)).collect()
    }

    pub fn subagent_load(&self) -> SubagentLoad {
        let subs = self.subagents();
        let running = subs
            .iter()
            .filter(|s| s.state == SubagentState::Running)
            .count();
        let background_running = subs
            .iter()
            .filter(|s| s.background && s.state == SubagentState::Running)
            .count();
        let only_waiting = match self.turns.last() {
            Some(turn) if turn.outcome == TurnOutcome::Running => {
                let mut open = turn.items.iter().filter_map(|item| match item {
                    Item::Tool(t) if t.status.is_open() => Some(t),
                    _ => None,
                });
                let mut any = false;
                let all = open.all(|t| {
                    any = true;
                    is_spawner(t) || self.codex_subagent_waits.contains(&t.id)
                });
                any && all
            }
            Some(_) => background_running > 0,
            None => false,
        };
        SubagentLoad {
            running,
            background_running,
            only_waiting,
        }
    }
}

fn is_spawner(t: &ToolItem) -> bool {
    SPAWNERS.contains(&t.tool.as_str()) || t.subagent.is_some()
}

fn spawners(items: &[Item]) -> impl Iterator<Item = &ToolItem> {
    items.iter().filter_map(|item| match item {
        Item::Tool(t) if is_spawner(t) => Some(t),
        _ => None,
    })
}

fn input<'a>(t: &'a ToolItem, key: &str) -> Option<&'a str> {
    t.detail
        .input
        .iter()
        .find(|(k, v)| k == key && !v.is_empty())
        .map(|(_, v)| v.as_str())
}

impl Subagent {
    /// The ledger entry of one spawner call (a row of the timeline, in any turn).
    pub fn of(t: &ToolItem) -> Subagent {
        subagent(t)
    }
}

fn subagent(t: &ToolItem) -> Subagent {
    let info = t.subagent.clone().unwrap_or_default();
    let agent_type = info
        .agent_type
        .clone()
        .or_else(|| input(t, "subagent_type").map(str::to_string));
    let name = input(t, "description")
        .map(str::to_string)
        .or_else(|| agent_type.clone());
    let state = if info.background {
        if info.done {
            SubagentState::Done
        } else {
            SubagentState::Running
        }
    } else {
        match t.status {
            ItemStatus::Running | ItemStatus::Pending => SubagentState::Running,
            ItemStatus::Ok => SubagentState::Done,
            ItemStatus::Failed { .. } | ItemStatus::Denied => SubagentState::Failed,
            ItemStatus::Interrupted => SubagentState::Interrupted,
        }
    };
    let calls: Vec<&ToolItem> = t
        .children
        .iter()
        .filter_map(|item| match item {
            Item::Tool(c) => Some(c),
            _ => None,
        })
        .collect();
    // A background call returns at once: it ends with the last thing the subagent did.
    let ended = match state {
        SubagentState::Running => None,
        _ if info.background => calls.iter().filter_map(|c| c.ended).chain(t.ended).max(),
        _ => t.ended,
    };
    let mut files: Vec<PathBuf> = Vec::new();
    for path in calls
        .iter()
        .filter(|c| EDITORS.contains(&c.tool.as_str()))
        .flat_map(|c| edited(c))
    {
        if !files.contains(&path) {
            files.push(path);
        }
    }
    Subagent {
        id: t.id.clone(),
        agent_id: Some(info.agent_id).filter(|a| !a.is_empty()),
        name: name.unwrap_or_else(|| "subagent".to_string()),
        agent_type,
        background: info.background,
        state,
        started: t.started,
        ended,
        current_step: calls
            .iter()
            .rev()
            .find(|c| c.status.is_open())
            .map(|c| tool_label(&c.tool, &c.summary)),
        steps: calls.iter().filter(|c| !c.status.is_open()).count(),
        tokens: info.tokens,
        result: info.full_result,
        files,
    }
}

/// The files an edit call names: its path argument, or the `*** … File:` headers of a patch.
fn edited(t: &ToolItem) -> Vec<PathBuf> {
    if let Some(path) = ["file_path", "notebook_path", "path"]
        .iter()
        .find_map(|k| input(t, k))
    {
        return vec![PathBuf::from(path)];
    }
    let patch = input(t, "input").unwrap_or("");
    patch
        .lines()
        .filter_map(|l| {
            ["*** Add File: ", "*** Update File: ", "*** Delete File: "]
                .iter()
                .find_map(|p| l.strip_prefix(p))
        })
        .map(|p| PathBuf::from(p.trim()))
        .collect()
}
