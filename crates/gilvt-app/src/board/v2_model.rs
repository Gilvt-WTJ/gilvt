//! The vertical board (board v2 spec §2–§3) as plain data: the 「正在进行」 cards, then one block per project with
//! its open task cards and its 「已完成的任务」 list. Built from a `Snapshot` each frame; no gpui state.

use std::collections::HashSet;
use std::path::Path;

use gilvt_board::{task_status, CardId, CardView, NameSource, ProjectId, ProjectView, Snapshot, Status, TaskView};
use gpui::Hsla;

use super::line_model::{accent_for, parse_hex};

/// A linked agent session's live state, as the station rows and doing cards show it.
pub type AgentDisplay = super::line_model::AgentDot;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoardV2 {
    pub doing: Vec<DoingCard>,
    pub projects: Vec<ProjectBlock>,
    /// Unread done stations on the whole board (not narrowed by the filter: the chip and the sidebar show it).
    pub unread_total: usize,
    /// Doing stations on the whole board (not narrowed by the filter).
    pub doing_total: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DoingCard {
    pub station: CardId,
    pub task: Option<CardId>,
    pub project: ProjectId,
    pub project_name: String,
    pub path_short: String,
    pub color: Hsla,
    pub task_title: String,
    pub title: String,
    pub agents: Vec<(String, AgentDisplay)>,
    pub last_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectBlock {
    pub id: ProjectId,
    pub name: String,
    pub name_source: NameSource,
    pub path_short: String,
    pub color: Hsla,
    pub missing: bool,
    pub done: usize,
    /// Stations that are not dropped.
    pub total: usize,
    pub doing: usize,
    pub tasks: Vec<TaskCard>,
    pub done_tasks: Vec<DoneTask>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskCard {
    /// None for the 未分组 card.
    pub id: Option<CardId>,
    pub title: String,
    pub done: usize,
    pub total: usize,
    /// Unread done stations.
    pub unread: usize,
    pub done_stations: Vec<StationRow>,
    /// Doing and todo stations (and dropped ones when they are shown), in order.
    pub open_stations: Vec<StationRow>,
    /// The done stations are listed.
    pub expanded: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StationRow {
    pub id: CardId,
    pub title: String,
    pub status: Status,
    /// The small line under the title.
    pub sub: String,
    pub unread: bool,
    pub agents: Vec<(String, AgentDisplay)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DoneTask {
    pub id: CardId,
    pub title: String,
    /// Stations that are not dropped.
    pub stations: usize,
    pub done_at: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Project(ProjectId),
    /// Only tasks with unread done stations, expanded.
    Unread,
}

/// The view state the model depends on.
#[derive(Clone, Copy, Debug)]
pub struct V2Ui<'a> {
    pub show_dropped: bool,
    pub expanded_done: &'a HashSet<CardId>,
    /// `$HOME`, replaced by `~` in paths.
    pub home: Option<&'a Path>,
    /// The current unix time (for 用时 of doing stations).
    pub now: i64,
}

/// The key of project `p`'s 未分组 card in `expanded_done` (card ids are positive).
pub fn loose_key(p: ProjectId) -> CardId {
    -p
}

/// Task-card columns for a board `width_px` wide.
pub fn columns(width_px: f32) -> usize {
    if width_px >= 1200. {
        3
    } else if width_px >= 760. {
        2
    } else {
        1
    }
}

/// `path` with `home` replaced by `~`.
pub fn short_path(path: &Path, home: Option<&Path>) -> String {
    if let Some(rest) = home.and_then(|h| path.strip_prefix(h).ok()) {
        return if rest.as_os_str().is_empty() { "~".into() } else { format!("~/{}", rest.display()) };
    }
    path.display().to_string()
}

/// Doing stations and unread done stations on the whole board (what the sidebar entry and the 未读 chip count).
pub fn totals(snap: &Snapshot, show_dropped: bool) -> (usize, usize) {
    let (mut doing, mut unread) = (0, 0);
    for p in &snap.projects {
        for c in all_changes(p, show_dropped) {
            unread += usize::from(c.unread && c.status == Some(Status::Done));
            doing += usize::from(c.status == Some(Status::Doing));
        }
    }
    (doing, unread)
}

pub fn build(snap: &Snapshot, filter: Filter, ui: &V2Ui, agents: &dyn Fn(CardId) -> Vec<(String, AgentDisplay)>, accents: &[Hsla]) -> BoardV2 {
    let shown = |c: &&CardView| ui.show_dropped || c.status != Some(Status::Dropped);
    let (doing_total, unread_total) = totals(snap, ui.show_dropped);
    // A filter on a project that is gone falls back to 全部.
    let filter = match filter {
        Filter::Project(id) if !snap.projects.iter().any(|p| p.id == id) => Filter::All,
        f => f,
    };
    let mut doing = Vec::new();
    let mut projects = Vec::new();
    for p in snap.projects.iter().filter(|p| !matches!(filter, Filter::Project(id) if id != p.id)) {
        let color = p.color.as_deref().and_then(parse_hex).unwrap_or_else(|| accent_for(p.id, accents));
        let path_short = short_path(&p.path, ui.home);
        let groups = groups(p, ui.show_dropped);
        for (task, title, changes) in &groups {
            for c in changes.iter().filter(|c| c.status == Some(Status::Doing)) {
                doing.push(DoingCard {
                    station: c.id,
                    task: *task,
                    project: p.id,
                    project_name: p.name.clone(),
                    path_short: path_short.clone(),
                    color,
                    task_title: title.clone(),
                    title: c.title.clone(),
                    agents: agents(c.id),
                    last_at: c.last_event_at,
                });
            }
        }
        let mut tasks = Vec::new();
        let mut done_tasks = Vec::new();
        for (task, title, changes) in &groups {
            let counted: Vec<&CardView> = changes.iter().filter(|c| c.status != Some(Status::Dropped)).collect();
            let total = counted.len();
            let done = counted.iter().filter(|c| c.status == Some(Status::Done)).count();
            let unread = counted.iter().filter(|c| c.unread && c.status == Some(Status::Done)).count();
            let all_done = total > 0 && done == total;
            if filter == Filter::Unread {
                if unread == 0 {
                    continue;
                }
            } else if all_done {
                if let Some(id) = task {
                    done_tasks.push(DoneTask { id: *id, title: title.clone(), stations: total, done_at: counted.iter().map(|c| c.last_event_at.max(c.updated_at)).max().unwrap_or(0) });
                    continue;
                }
            }
            let key = task.unwrap_or_else(|| loose_key(p.id));
            let row = |c: &CardView| StationRow { id: c.id, title: c.title.clone(), status: c.status.unwrap_or(Status::Todo), sub: sub(c, &agents(c.id), ui.now), unread: c.unread && c.status == Some(Status::Done), agents: agents(c.id) };
            let done_stations = changes.iter().filter(|c| c.status == Some(Status::Done)).map(row).collect();
            let open_stations = changes.iter().filter(shown).filter(|c| c.status != Some(Status::Done)).map(row).collect();
            let expanded = filter == Filter::Unread || ui.expanded_done.contains(&key);
            tasks.push(TaskCard { id: *task, title: title.clone(), done, total, unread, done_stations, open_stations, expanded });
        }
        // Tasks with a doing station first, the rest in task order (stable).
        tasks.sort_by_key(|t| !t.open_stations.iter().any(|s| s.status == Status::Doing));
        if filter == Filter::Unread && tasks.is_empty() {
            continue;
        }
        let counted = all_changes(p, false);
        projects.push(ProjectBlock {
            id: p.id,
            name: p.name.clone(),
            name_source: p.name_source,
            path_short,
            color,
            missing: p.missing,
            done: counted.iter().filter(|c| c.status == Some(Status::Done)).count(),
            total: counted.len(),
            doing: counted.iter().filter(|c| c.status == Some(Status::Doing)).count(),
            tasks,
            done_tasks,
        });
    }
    doing.sort_by(|a, b| b.last_at.cmp(&a.last_at).then(a.station.cmp(&b.station)));
    BoardV2 { doing, projects, unread_total, doing_total }
}

/// The project's task groups (hidden dropped tasks left out), then its 未分组 stations when there are any.
fn groups(p: &ProjectView, show_dropped: bool) -> Vec<(Option<CardId>, String, &[CardView])> {
    let mut out: Vec<(Option<CardId>, String, &[CardView])> =
        p.tasks.iter().filter(|t| show_dropped || task_status(t) != Status::Dropped).map(|t: &TaskView| (Some(t.card.id), t.card.title.clone(), t.changes.as_slice())).collect();
    if p.loose.iter().any(|c| show_dropped || c.status != Some(Status::Dropped)) {
        out.push((None, crate::i18n::text("未分组", "Ungrouped").to_string(), p.loose.as_slice()));
    }
    out
}

/// The project's stations that count (not dropped, in a visible task); dropped ones too when `show_dropped`.
fn all_changes(p: &ProjectView, show_dropped: bool) -> Vec<&CardView> {
    groups(p, show_dropped).into_iter().flat_map(|(_, _, cs)| cs.iter()).filter(|c| c.status != Some(Status::Dropped)).collect()
}

/// A station row's small line (spec §2): doing 「进行中 · agent · 用时」; done 「结论前 40 字 · agent · 日期」, or
/// 「日期 · 用时」 without a conclusion; todo 「待做」; dropped 「已放弃」.
pub(crate) fn sub(c: &CardView, agents: &[(String, AgentDisplay)], now: i64) -> String {
    let agent = agents.first().map(|(a, _)| a.clone()).or_else(|| c.sessions.last().map(|l| l.session.agent.clone()));
    let took = |from: i64, to: i64| (to > from).then(|| crate::sidebar::model::duration_label(std::time::Duration::from_secs((to - from) as u64)));
    let mut parts: Vec<String> = Vec::new();
    match c.status.unwrap_or(Status::Todo) {
        Status::Doing => {
            parts.push(crate::i18n::text("进行中", "In progress").into());
            parts.extend(agent);
            parts.extend(c.doing_since.and_then(|s| took(s, now)));
        }
        Status::Done => {
            let at = c.last_event_at.max(c.updated_at);
            match c.conclusion.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                Some(text) => {
                    parts.push(excerpt(text, 40));
                    parts.extend(agent);
                    if at > 0 {
                        parts.push(date(at, now));
                    }
                }
                None => {
                    if at > 0 {
                        parts.push(date(at, now));
                    }
                    parts.extend(c.doing_since.and_then(|s| took(s, at)));
                }
            }
        }
        Status::Todo => parts.push(crate::i18n::text("待做", "To do").into()),
        Status::Dropped => parts.push(crate::i18n::text("已放弃", "Dropped").into()),
    }
    parts.join(" · ")
}

/// The first `n` characters of `text` on one line, with 「…」 when cut.
pub(crate) fn excerpt(text: &str, n: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= n {
        return flat;
    }
    let mut cut: String = flat.chars().take(n).collect();
    cut.push('…');
    cut
}

/// The local date of unix time `at`, seen at `now`: 「12 月 15 日」 (this year), 「2025 年 12 月 30 日」.
pub(crate) fn date(at: i64, now: i64) -> String {
    use crate::launcher::sessions_model::time::local;
    let sys = |t: i64| std::time::UNIX_EPOCH + std::time::Duration::from_secs(t.max(0) as u64);
    let (t, n) = (local(sys(at)), local(sys(now)));
    let english = crate::i18n::current() == crate::i18n::Language::English;
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = MONTHS.get(t.month.saturating_sub(1) as usize).copied().unwrap_or("");
    match (t.year == n.year, english) {
        (true, true) => format!("{month} {}", t.day),
        (true, false) => format!("{} 月 {} 日", t.month, t.day),
        (false, true) => format!("{month} {}, {}", t.day, t.year),
        (false, false) => format!("{} 年 {} 月 {} 日", t.year, t.month, t.day),
    }
}
