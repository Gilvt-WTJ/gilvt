use std::path::PathBuf;

use gilvt_board::{CardView, Kind, LinkView, ProjectView, SessionRef, Snapshot, Status, TaskView};
use gpui::Hsla;

use super::line_model::{build, AgentDot};

const ACCENTS: [Hsla; 2] = [Hsla { h: 0.6, s: 0.7, l: 0.5, a: 1.0 }, Hsla { h: 0.1, s: 0.7, l: 0.5, a: 1.0 }];

fn card(id: i64, kind: Kind, status: Option<Status>) -> CardView {
    CardView { id, kind, title: format!("c{id}"), status, notes: String::new(), sessions: Vec::new(), updated_at: 0, unread: false, last_event_at: 0, conclusion: None, doing_since: None }
}

fn change(id: i64, status: Status) -> CardView {
    card(id, Kind::Change, Some(status))
}

fn task(id: i64, changes: Vec<CardView>) -> TaskView {
    TaskView { card: card(id, Kind::Task, None), changes }
}

fn project(id: i64, tasks: Vec<TaskView>, loose: Vec<CardView>) -> ProjectView {
    ProjectView { id, name: format!("p{id}"), path: PathBuf::from(format!("/p{id}")), name_source: gilvt_board::NameSource::Dir, color: None, missing: false, tasks, loose }
}

fn none(_: &SessionRef) -> Option<AgentDot> {
    None
}

#[test]
fn loose_changes_form_a_grey_last_line() {
    let snap = Snapshot { projects: vec![project(1, vec![task(1, vec![change(2, Status::Done), change(3, Status::Todo)])], vec![change(4, Status::Todo)])] };
    let m = build(&snap, None, false, &none, &ACCENTS);
    let lines = &m.projects[0].lines;
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].task, Some(1));
    assert_eq!((lines[0].done, lines[0].total), (1, 2));
    let last = lines.last().unwrap();
    assert_eq!(last.task, None);
    assert_eq!(last.title, "未分组");
    assert_eq!(last.stations.iter().map(|s| s.id).collect::<Vec<_>>(), [4]);
    assert_eq!(last.color.s, 0.0, "grey");
    assert_ne!(lines[0].color.s, 0.0);
    // No loose changes: no 未分组 line.
    let snap = Snapshot { projects: vec![project(1, vec![task(1, vec![])], vec![])] };
    assert_eq!(build(&snap, None, false, &none, &ACCENTS).projects[0].lines.len(), 1);
}

#[test]
fn dropped_hidden_by_default() {
    let dropped_task = TaskView { card: card(5, Kind::Task, Some(Status::Dropped)), changes: vec![change(6, Status::Todo)] };
    let snap = Snapshot { projects: vec![project(1, vec![task(1, vec![change(2, Status::Dropped), change(3, Status::Done)]), dropped_task], vec![])] };
    let m = build(&snap, None, false, &none, &ACCENTS);
    let lines = &m.projects[0].lines;
    assert_eq!(lines.len(), 1, "the dropped task's line is hidden");
    assert_eq!(lines[0].stations.iter().map(|s| s.id).collect::<Vec<_>>(), [3]);
    assert_eq!((lines[0].done, lines[0].total), (1, 1), "dropped stations do not count");
    let m = build(&snap, None, true, &none, &ACCENTS);
    let lines = &m.projects[0].lines;
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].stations.iter().map(|s| s.id).collect::<Vec<_>>(), [2, 3]);
    assert_eq!((lines[0].done, lines[0].total), (1, 1));
}

#[test]
fn scroll_to_first_doing() {
    let snap = Snapshot {
        projects: vec![project(1, vec![task(1, vec![change(2, Status::Done), change(3, Status::Doing), change(4, Status::Doing)]), task(5, vec![change(6, Status::Todo)])], vec![])],
    };
    let m = build(&snap, None, false, &none, &ACCENTS);
    assert_eq!(m.projects[0].lines[0].scroll_to, Some(1));
    assert_eq!(m.projects[0].lines[1].scroll_to, None);
    // Counted among the drawn stations: a hidden dropped one before it shifts nothing.
    let snap = Snapshot { projects: vec![project(1, vec![task(1, vec![change(2, Status::Dropped), change(3, Status::Doing)])], vec![])] };
    assert_eq!(build(&snap, None, false, &none, &ACCENTS).projects[0].lines[0].scroll_to, Some(0));
}

#[test]
fn filter_limits_to_project() {
    let snap = Snapshot { projects: vec![project(1, vec![task(1, vec![])], vec![]), project(2, vec![task(2, vec![])], vec![])] };
    let m = build(&snap, Some(2), false, &none, &ACCENTS);
    assert_eq!(m.filter, Some(2));
    assert_eq!(m.projects.iter().map(|p| p.id).collect::<Vec<_>>(), [2]);
    let all = build(&snap, None, false, &none, &ACCENTS);
    assert_eq!(all.projects.len(), 2);
    assert_ne!(all.projects[0].color, all.projects[1].color, "colors rotate");
    // A project that is gone: back to 全部.
    let gone = build(&snap, Some(9), false, &none, &ACCENTS);
    assert_eq!((gone.filter, gone.projects.len()), (None, 2));
}

#[test]
fn live_dots_from_sessions() {
    let live_ref = SessionRef { agent: "claude".into(), session_id: "a".into() };
    let gone_ref = SessionRef { agent: "codex".into(), session_id: "b".into() };
    let mut c = change(2, Status::Doing);
    c.sessions = vec![LinkView { session: live_ref.clone(), role: "start".into(), at: 1 }, LinkView { session: gone_ref, role: "start".into(), at: 2 }];
    let snap = Snapshot { projects: vec![project(1, vec![task(1, vec![c])], vec![])] };
    let live = |s: &SessionRef| (s.session_id == "a").then_some(AgentDot::NeedsYou);
    let m = build(&snap, None, false, &live, &ACCENTS);
    assert_eq!(m.projects[0].lines[0].stations[0].agents, vec![("claude".to_string(), AgentDot::NeedsYou)]);
}

#[test]
fn task_lines_vary_lightness_of_the_project_color() {
    let snap = Snapshot { projects: vec![project(1, vec![task(1, vec![]), task(2, vec![]), task(3, vec![])], vec![])] };
    let m = build(&snap, None, false, &none, &ACCENTS);
    let p = &m.projects[0];
    let ls: Vec<f32> = p.lines.iter().map(|l| l.color.l).collect();
    assert!((ls[0] - p.color.l).abs() < 1e-6);
    assert!((ls[1] - (p.color.l + 0.08)).abs() < 1e-6);
    assert!((ls[2] - (p.color.l - 0.08)).abs() < 1e-6);
    assert!(p.lines.iter().all(|l| l.color.h == p.color.h));
}

#[test]
fn a_project_color_of_its_own_wins() {
    let mut p = project(1, vec![], vec![]);
    p.color = Some("#ff0000".into());
    let m = build(&Snapshot { projects: vec![p] }, None, false, &none, &ACCENTS);
    let want: Hsla = gpui::rgb(0xff0000).into();
    assert_eq!(m.projects[0].color, want);
}

#[test]
fn line_counts_doing() {
    let snap = Snapshot {
        projects: vec![project(1, vec![task(1, vec![change(2, Status::Done), change(3, Status::Doing), change(4, Status::Todo), change(5, Status::Dropped)])], vec![])],
    };
    let l = &build(&snap, None, true, &none, &ACCENTS).projects[0].lines[0];
    assert_eq!((l.done, l.doing, l.total), (1, 1, 3));
}
