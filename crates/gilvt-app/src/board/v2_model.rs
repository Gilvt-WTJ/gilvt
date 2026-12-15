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

pub fn build(snap: &Snapshot, filter: Filter, ui: &V2Ui, agents: &dyn Fn(CardId) -> Vec<(String, AgentDisplay)>, accents: &[Hsla]) -> BoardV2 {
    let shown = |c: &&CardView| ui.show_dropped || c.status != Some(Status::Dropped);
    let mut unread_total = 0;
    let mut doing_total = 0;
    for p in &snap.projects {
        for c in all_changes(p, ui.show_dropped) {
            unread_total += usize::from(c.unread && c.status == Some(Status::Done));
            doing_total += usize::from(c.status == Some(Status::Doing));
        }
    }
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
            let row = |c: &CardView| StationRow { id: c.id, title: c.title.clone(), status: c.status.unwrap_or(Status::Todo), sub: sub(c, &agents(c.id)), unread: c.unread && c.status == Some(Status::Done), agents: agents(c.id) };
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

/// A station row's small line: 「进行中 · agent」, 「agent · date」 for done, 「待做」, 「已放弃」.
fn sub(c: &CardView, agents: &[(String, AgentDisplay)]) -> String {
    let agent = agents.first().map(|(a, _)| a.clone()).or_else(|| c.sessions.last().map(|l| l.session.agent.clone()));
    let mut parts: Vec<String> = Vec::new();
    match c.status.unwrap_or(Status::Todo) {
        Status::Doing => {
            parts.push(crate::i18n::text("进行中", "In progress").into());
            parts.extend(agent);
        }
        Status::Done => {
            parts.extend(agent);
            let at = c.last_event_at.max(c.updated_at);
            if at > 0 {
                parts.push(date(at));
            }
        }
        Status::Todo => parts.push(crate::i18n::text("待做", "To do").into()),
        Status::Dropped => parts.push(crate::i18n::text("已放弃", "Dropped").into()),
    }
    parts.join(" · ")
}

/// `MM-DD` (UTC) of a unix time.
fn date(at: i64) -> String {
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = at.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{m:02}-{d:02}")
}
