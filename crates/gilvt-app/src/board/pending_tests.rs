use std::path::PathBuf;
use std::time::Instant;

use gilvt_board::{CardView, Kind, Op, ProjectView, Snapshot, Status, TaskView};
use gpui::Hsla;

use super::v2_model::{build, AgentDisplay, Filter, V2Ui};
use super::pending::{hide, place, Confirm, DeleteChoice, PendingDelete};
use super::BoardUi;

const ACCENTS: [Hsla; 1] = [Hsla { h: 0.6, s: 0.7, l: 0.5, a: 1.0 }];

fn card(id: i64, kind: Kind, status: Option<Status>) -> CardView {
    CardView { id, kind, title: format!("c{id}"), status, notes: String::new(), sessions: Vec::new(), updated_at: 0, unread: false, last_event_at: 0, conclusion: None, doing_since: None }
}

fn change(id: i64) -> CardView {
    card(id, Kind::Change, Some(Status::Todo))
}

fn task(id: i64, changes: Vec<CardView>) -> TaskView {
    TaskView { card: card(id, Kind::Task, None), changes }
}

fn project(id: i64, tasks: Vec<TaskView>, loose: Vec<CardView>) -> ProjectView {
    ProjectView { id, name: format!("p{id}"), path: PathBuf::from(format!("/p{id}")), name_source: gilvt_board::NameSource::Dir, color: None, missing: false, tasks, loose }
}

fn v2(s: &Snapshot) -> super::v2_model::BoardV2 {
    let expanded = std::collections::HashSet::new();
    let none = |_: i64| -> Vec<(String, AgentDisplay)> { Vec::new() };
    build(s, Filter::All, &V2Ui { show_dropped: false, expanded_done: &expanded, home: None, now: 0 }, &none, &ACCENTS)
}

fn snap() -> Snapshot {
    Snapshot { projects: vec![project(1, vec![task(1, vec![change(2), change(3)])], vec![]), project(2, vec![task(4, vec![change(5)])], vec![])] }
}

fn pending(op: Op) -> PendingDelete {
    PendingDelete::new(op, "x".into(), Instant::now())
}

#[test]
fn pending_hides_card_and_children() {
    let s = snap();
    let m = v2(&hide(&s, &Op::DeleteTree { id: 1 }));
    assert!(m.projects[0].tasks.is_empty(), "the task's card is gone with its stations");

    let m = v2(&hide(&s, &Op::Delete { id: 2 }));
    assert_eq!(m.projects[0].tasks[0].open_stations.iter().map(|s| s.id).collect::<Vec<_>>(), [3], "only one station less");

    let m = v2(&hide(&s, &Op::Delete { id: 1 }));
    let tasks = &m.projects[0].tasks;
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, None, "task only: its stations move to 未分组");
    assert_eq!(tasks[0].open_stations.len(), 2);

    let m = v2(&hide(&s, &Op::DeleteProject { project: 1 }));
    assert_eq!(m.projects.iter().map(|p| p.id).collect::<Vec<_>>(), [2]);
}

#[test]
fn second_delete_commits_the_first() {
    let mut slot = None;
    assert_eq!(place(&mut slot, pending(Op::Delete { id: 2 })), None);
    assert_eq!(place(&mut slot, pending(Op::Delete { id: 3 })), Some(Op::Delete { id: 2 }));
    assert_eq!(slot.map(|p| p.op), Some(Op::Delete { id: 3 }));

    let mut ui = BoardUi::default();
    assert_eq!(ui.begin_pending(pending(Op::Delete { id: 2 }), &snap()), None);
    assert_eq!(ui.begin_pending(pending(Op::DeleteTree { id: 4 }), &snap()), Some(Op::Delete { id: 2 }));
}

#[test]
fn deleting_selected_clears_selection() {
    let mut ui = BoardUi { selected: Some(3), ..BoardUi::default() };
    ui.begin_pending(pending(Op::Delete { id: 2 }), &snap());
    assert_eq!(ui.selected, Some(3), "another station: kept");
    ui.begin_pending(pending(Op::DeleteTree { id: 1 }), &snap());
    assert_eq!(ui.selected, None, "its task went with it");
}

#[test]
fn deleting_filtered_project_clears_filter() {
    let mut ui = BoardUi { filter: crate::board::v2_model::Filter::Project(1), ..BoardUi::default() };
    ui.begin_pending(pending(Op::DeleteProject { project: 2 }), &snap());
    assert_eq!(ui.filter, crate::board::v2_model::Filter::Project(1));
    ui.begin_pending(pending(Op::DeleteProject { project: 1 }), &snap());
    assert_eq!(ui.filter, crate::board::v2_model::Filter::All);
}

#[test]
fn confirm_kinds_and_ops() {
    let s = snap();
    let t = Confirm::for_card(&s, 1, "c1".into());
    assert_eq!(t, Confirm::Task { id: 1, title: "c1".into(), n: 2 });
    assert_eq!(DeleteChoice::Delete.op(&t), Some(Op::DeleteTree { id: 1 }));
    assert_eq!(DeleteChoice::TaskOnly.op(&t), Some(Op::Delete { id: 1 }));
    let c = Confirm::for_card(&s, 2, "c2".into());
    assert_eq!(c.kind(), "card");
    assert_eq!(DeleteChoice::Delete.op(&c), Some(Op::Delete { id: 2 }));
    assert_eq!(DeleteChoice::Cancel.op(&c), None);
    let p = Confirm::for_project(&s, 1).unwrap();
    assert_eq!(p, Confirm::Project { id: 1, name: "p1".into(), tasks: 1, stations: 2 });
    assert_eq!(DeleteChoice::Delete.op(&p), Some(Op::DeleteProject { project: 1 }));
}
