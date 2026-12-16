//! The station detail panel's model (spec §7.2): what the panel right of the line map shows for the selected
//! station. Pure: the live sessions and their changed files come in through closures (`workspace::board`
//! reads them from `Agents`), so the tests need no app.

use std::time::Duration;

use gilvt_board::{CardDetail, CardId, SessionRef, Status};

use crate::pane_tree::PaneId;

/// A changed file with its line counts (from the session's 产物).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDelta {
    pub path: String,
    pub added: u32,
    pub removed: u32,
}

/// One line of 「经过」.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryRow {
    /// Unix seconds.
    pub at: i64,
    /// The event kind as stored (`created`, `started`, `note`, `done`, …); see [`event_label`].
    pub kind: String,
    pub text: String,
    pub session: Option<SessionRef>,
    /// The live session's name; None when it is not in a pane any more (the view shortens the id).
    pub session_name: Option<String>,
}

/// A linked session still in a pane, as its card shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveSession {
    pub session: SessionRef,
    pub name: String,
    pub pane: PaneId,
    /// 「标签 · 位置」.
    pub location: String,
    /// The sidebar's status line, plus the turn (「第 n 轮 · 时长」) while there is one.
    pub status_line: String,
    /// Needs you (approval, a question): the card gets the waiting border.
    pub waiting: bool,
    /// The status dot (the sidebar's marks); None = idle.
    pub mark: Option<crate::workspace::marks::Mark>,
    /// The newest timeline row, in the 「过程」 row format.
    pub last_event: Option<String>,
    /// 「TODO · 2/5 · <current item>」.
    pub todo: Option<String>,
    /// The station's notes changed since this session last saw them (board notes, `notes_changed_for`).
    pub notes_pending: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DetailBody {
    Doing { live: Vec<LiveSession>, gone: Vec<SessionRef> },
    /// `prev_open`: the nearest earlier station on the line not finished yet; `is_next`: none is.
    Todo { prev_open: Option<CardId>, is_next: bool },
    Done { conclusion: Option<String>, took: Option<Duration>, files: Vec<FileDelta> },
    Dropped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    pub id: CardId,
    /// 「项目 › #任务 任务名 · 第 i/N 站」.
    pub crumb: String,
    pub title: String,
    pub status: Status,
    pub position: (usize, usize),
    /// The line's statuses in order (the mini line; `position.0 - 1` is this station).
    pub mini_line: Vec<Status>,
    pub notes: String,
    pub history: Vec<HistoryRow>,
    pub body: DetailBody,
}

/// Where 「告诉正在做的 Agent」 shows (spec 2026-12-15 「告诉正在做的 Agent」按钮).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TellAgent {
    /// No button: no live session, all have seen the notes, or the board is read-only.
    Hidden,
    /// One live session that has not seen them: one button in the notes section.
    One(usize),
    /// Several live sessions: 「发送备注」 on each of these cards (indexes into `live`).
    PerCard(Vec<usize>),
}

/// `detail.notes_pending`: a live session has not seen the current notes (never on a read-only board). A session
/// waiting for you (approval, a question) does not count: the Return after the paste would answer its dialog.
pub fn notes_pending(body: &DetailBody, writable: bool) -> bool {
    tell_agent(body, writable) != TellAgent::Hidden
}

pub fn tell_agent(body: &DetailBody, writable: bool) -> TellAgent {
    let DetailBody::Doing { live, .. } = body else { return TellAgent::Hidden };
    if !writable {
        return TellAgent::Hidden;
    }
    let pending: Vec<usize> = live.iter().enumerate().filter(|(_, l)| l.notes_pending && !l.waiting).map(|(i, _)| i).collect();
    match (live.len(), pending.is_empty()) {
        (_, true) => TellAgent::Hidden,
        (1, false) => TellAgent::One(0),
        _ => TellAgent::PerCard(pending),
    }
}

/// Whether 「恢复会话」 shows on the station detail's gone sessions (never on a read-only board).
pub fn show_resume(body: &DetailBody, writable: bool) -> bool {
    writable && matches!(body, DetailBody::Doing { gone, .. } if !gone.is_empty())
}

/// The session 「正在进行」's card resumes in place of 「跳到会话」: the most recently linked one of `linked` (link
/// order, a session may repeat) that is not live, when none is live and the board is writable.
pub fn doing_resume<'a>(linked: &'a [SessionRef], is_live: &dyn Fn(&SessionRef) -> bool, writable: bool) -> Option<&'a SessionRef> {
    if !writable || linked.iter().any(is_live) {
        return None;
    }
    linked.last()
}

fn finished(s: Status) -> bool {
    matches!(s, Status::Done | Status::Dropped)
}

/// The panel for `d`. `live`: the session's card while it is in a pane; `files`: the files it changed.
pub fn build(d: &CardDetail, live: &dyn Fn(&SessionRef) -> Option<LiveSession>, files: &dyn Fn(&SessionRef) -> Vec<FileDelta>) -> Detail {
    let (i, n) = d.position;
    let status = d.siblings.get(i.wrapping_sub(1)).map(|s| s.1).or(d.card.status).unwrap_or(Status::Todo);
    // Each session that started or finished it once, in link order (the one that only created it, e.g. a
    // planning session, is not working on it).
    let mut sessions: Vec<&SessionRef> = Vec::new();
    for l in d.card.sessions.iter().filter(|l| l.role != "created") {
        if !sessions.contains(&&l.session) {
            sessions.push(&l.session);
        }
    }
    let body = match status {
        Status::Doing => {
            let (mut on, mut gone) = (Vec::new(), Vec::new());
            for s in sessions {
                match live(s) {
                    Some(l) => on.push(l),
                    None => gone.push(s.clone()),
                }
            }
            DetailBody::Doing { live: on, gone }
        }
        Status::Todo => {
            let mut before = d.siblings.iter().take(i.saturating_sub(1));
            let prev_open = before.rfind(|(_, s)| !finished(*s)).map(|(id, _)| *id);
            DetailBody::Todo { prev_open, is_next: prev_open.is_none() }
        }
        Status::Done => {
            let started = d.events.iter().find(|e| e.kind == "started").map(|e| e.at);
            let done = d.events.iter().rev().find(|e| e.kind == "done").map(|e| e.at);
            let took = match (started, done) {
                (Some(a), Some(b)) if b >= a => Some(Duration::from_secs((b - a) as u64)),
                _ => None,
            };
            let mut all: Vec<FileDelta> = Vec::new();
            for s in sessions {
                for f in files(s) {
                    match all.iter_mut().find(|x| x.path == f.path) {
                        Some(x) => {
                            x.added += f.added;
                            x.removed += f.removed;
                        }
                        None => all.push(f),
                    }
                }
            }
            DetailBody::Done { conclusion: d.conclusion.clone(), took, files: all }
        }
        Status::Dropped => DetailBody::Dropped,
    };
    let history = d
        .events
        .iter()
        .map(|e| HistoryRow {
            at: e.at,
            kind: e.kind.clone(),
            text: e.text.clone(),
            session: e.session.clone(),
            session_name: e.session.as_ref().and_then(live).map(|l| l.name),
        })
        .collect();
    Detail {
        id: d.card.id,
        crumb: crumb(d),
        title: d.card.title.clone(),
        status,
        position: (i, n),
        mini_line: d.siblings.iter().map(|s| s.1).collect(),
        notes: d.card.notes.clone(),
        history,
        body,
    }
}

fn crumb(d: &CardDetail) -> String {
    let (i, n) = d.position;
    let english = crate::i18n::english();
    let line = match (&d.task, d.card.kind) {
        (Some((t, title)), _) => format!("#{t} {title}"),
        (None, gilvt_board::Kind::Task) => crate::i18n::text("任务", "Tasks").to_string(),
        (None, gilvt_board::Kind::Change) => crate::i18n::text("未分组", "Ungrouped").to_string(),
    };
    let place = if english { format!("Station {i}/{n}") } else { format!("第 {i}/{n} 站") };
    format!("{} › {line} · {place}", d.project.name)
}

/// 「经过」's word for an event kind.
pub fn event_label(kind: &str) -> String {
    let t = crate::i18n::text;
    match kind {
        "created" => t("创建", "Created"),
        "started" => t("开始", "Started"),
        "done" => t("完成", "Done"),
        "reopened" => t("重新打开", "Reopened"),
        "dropped" => t("放弃", "Dropped"),
        "note" => t("备注", "Note"),
        "renamed" => t("改名", "Renamed"),
        "moved" => t("移动", "Moved"),
        other => return other.to_string(),
    }
    .to_string()
}

/// The prompt 「新建 Agent 开始做」 starts the agent with (plan Global Constraints, verbatim).
pub fn start_prompt(id: CardId, title: &str, task: Option<(CardId, &str)>) -> String {
    let task = task.map(|(tid, t)| format!("（任务 #{tid} {t}）")).unwrap_or_default();
    format!(
        "继续看板 #{id}「{title}」{task}。先运行 `gilvt board show {id}` 查看要求，开始时 `gilvt board start {id}`，完成后 `gilvt board done {id} --note \"结论\"`。"
    )
}

#[cfg(test)]
#[path = "detail_model_tests.rs"]
mod tests;
