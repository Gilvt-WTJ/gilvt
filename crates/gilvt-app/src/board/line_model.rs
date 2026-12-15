//! The board tab's line map (spec §7.1) as plain data: one section per project, one line per task (the 未分组
//! changes last, grey), one station per change. Built from a `Snapshot` each frame; no gpui state.

use gilvt_board::{task_status, CardId, CardView, ProjectId, ProjectView, SessionRef, Snapshot, Status};
use gpui::Hsla;

use crate::workspace::marks::Mark;

/// The live state of an agent session working on a station (the sidebar's colors).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentDot {
    Idle,
    Running,
    NeedsYou,
    Error,
    Done,
}

impl AgentDot {
    pub fn from_mark(mark: Option<Mark>) -> Self {
        match mark {
            None => AgentDot::Idle,
            Some(Mark::Running) => AgentDot::Running,
            Some(Mark::NeedsYou) => AgentDot::NeedsYou,
            Some(Mark::Error) => AgentDot::Error,
            Some(Mark::Done) => AgentDot::Done,
        }
    }

    pub fn mark(self) -> Option<Mark> {
        match self {
            AgentDot::Idle => None,
            AgentDot::Running => Some(Mark::Running),
            AgentDot::NeedsYou => Some(Mark::NeedsYou),
            AgentDot::Error => Some(Mark::Error),
            AgentDot::Done => Some(Mark::Done),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    pub id: CardId,
    pub title: String,
    pub status: Status,
    /// Sessions linked to the card that are still in a pane: agent name and its dot.
    pub agents: Vec<(String, AgentDot)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// None for the 未分组 line.
    pub task: Option<CardId>,
    pub title: String,
    pub done: usize,
    /// Stations in progress.
    pub doing: usize,
    /// Stations that are not dropped.
    pub total: usize,
    pub color: Hsla,
    pub stations: Vec<Station>,
    /// The first doing station (index into `stations`): the line scrolls to show it.
    pub scroll_to: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectSection {
    pub id: ProjectId,
    pub name: String,
    pub color: Hsla,
    pub missing: bool,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineModel {
    /// The filter in effect: None (全部) when the asked-for project is not on the board.
    pub filter: Option<ProjectId>,
    pub projects: Vec<ProjectSection>,
}

/// The 未分组 line's color.
pub const GREY: Hsla = Hsla { h: 0., s: 0., l: 0.55, a: 1. };
/// Lightness step between a project's task lines.
const STEP: f32 = 0.08;

/// The line map of `snap`. `accents` are the theme's accent colors the projects rotate through (by id; a
/// project's own `color` wins); `live` gives the dot of a linked session that is still in a pane.
pub fn build(snap: &Snapshot, filter: Option<ProjectId>, show_dropped: bool, live: &dyn Fn(&SessionRef) -> Option<AgentDot>, accents: &[Hsla]) -> LineModel {
    let filter = filter.filter(|f| snap.projects.iter().any(|p| p.id == *f));
    let projects = snap.projects.iter().filter(|p| filter.is_none_or(|f| f == p.id)).map(|p| section(p, show_dropped, live, accents)).collect();
    LineModel { filter, projects }
}

fn section(p: &ProjectView, show_dropped: bool, live: &dyn Fn(&SessionRef) -> Option<AgentDot>, accents: &[Hsla]) -> ProjectSection {
    let color = p.color.as_deref().and_then(parse_hex).unwrap_or_else(|| accent_for(p.id, accents));
    let mut lines = Vec::new();
    for t in p.tasks.iter().filter(|t| show_dropped || task_status(t) != Status::Dropped) {
        let shade = shade(color, lines.len());
        lines.push(line(Some(t.card.id), t.card.title.clone(), &t.changes, shade, show_dropped, live));
    }
    let loose = line(None, crate::i18n::text("未分组", "Ungrouped").to_string(), &p.loose, GREY, show_dropped, live);
    if !loose.stations.is_empty() {
        lines.push(loose);
    }
    ProjectSection { id: p.id, name: p.name.clone(), color, missing: p.missing, lines }
}

fn line(task: Option<CardId>, title: String, changes: &[CardView], color: Hsla, show_dropped: bool, live: &dyn Fn(&SessionRef) -> Option<AgentDot>) -> Line {
    let stations: Vec<Station> = changes
        .iter()
        .filter(|c| show_dropped || c.status != Some(Status::Dropped))
        .map(|c| {
            let mut agents: Vec<(String, AgentDot)> = Vec::new();
            let mut seen: Vec<&SessionRef> = Vec::new();
            for l in &c.sessions {
                if seen.contains(&&l.session) {
                    continue;
                }
                seen.push(&l.session);
                if let Some(dot) = live(&l.session) {
                    agents.push((l.session.agent.clone(), dot));
                }
            }
            Station { id: c.id, title: c.title.clone(), status: c.status.unwrap_or(Status::Todo), agents }
        })
        .collect();
    let counted = changes.iter().filter(|c| c.status != Some(Status::Dropped));
    let total = counted.clone().count();
    let done = counted.clone().filter(|c| c.status == Some(Status::Done)).count();
    let doing = counted.filter(|c| c.status == Some(Status::Doing)).count();
    let scroll_to = stations.iter().position(|s| s.status == Status::Doing);
    Line { task, title, done, doing, total, color, stations, scroll_to }
}

pub(crate) fn accent_for(id: ProjectId, accents: &[Hsla]) -> Hsla {
    if accents.is_empty() {
        return GREY;
    }
    accents[(id - 1).rem_euclid(accents.len() as i64) as usize]
}

/// The `i`th task line's color: the project color, then ±8 %, ±16 % … lightness (kept readable).
fn shade(base: Hsla, i: usize) -> Hsla {
    let k = i.div_ceil(2) as f32;
    let delta = if i % 2 == 1 { k * STEP } else { -k * STEP };
    Hsla { l: (base.l + delta).clamp(0.2, 0.85), ..base }
}

/// `#rrggbb` (a project's own color).
pub(crate) fn parse_hex(s: &str) -> Option<Hsla> {
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok().map(|v| gpui::rgb(v).into())
}
