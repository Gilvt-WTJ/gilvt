use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gilvt_board::{CardView, Kind, NameSource, ProjectView, Snapshot, Status, TaskView};
use gpui::Hsla;

use super::v2_model::{build, date, excerpt, sub, columns, loose_key, short_path, AgentDisplay, Filter, V2Ui};

const ACCENTS: [Hsla; 2] = [Hsla { h: 0.6, s: 0.7, l: 0.5, a: 1.0 }, Hsla { h: 0.1, s: 0.7, l: 0.5, a: 1.0 }];

fn card(id: i64, kind: Kind, status: Option<Status>) -> CardView {
    CardView { id, kind, title: format!("c{id}"), status, notes: String::new(), sessions: Vec::new(), updated_at: 0, unread: false, last_event_at: 0, conclusion: None, doing_since: None }
}

fn st(id: i64, status: Status, at: i64) -> CardView {
    CardView { last_event_at: at, ..card(id, Kind::Change, Some(status)) }
}

fn unread(id: i64) -> CardView {
    CardView { unread: true, ..st(id, Status::Done, 0) }
}

fn task(id: i64, changes: Vec<CardView>) -> TaskView {
    TaskView { card: card(id, Kind::Task, None), changes }
}

fn project(id: i64, tasks: Vec<TaskView>, loose: Vec<CardView>) -> ProjectView {
    ProjectView { id, name: format!("p{id}"), path: PathBuf::from(format!("/home/u/p{id}")), name_source: NameSource::Dir, color: None, missing: false, tasks, loose }
}

fn no_agents(_: i64) -> Vec<(String, AgentDisplay)> {
    Vec::new()
}

fn run(snap: &Snapshot, filter: Filter, expanded: &HashSet<i64>, show_dropped: bool) -> super::v2_model::BoardV2 {
    let ui = V2Ui { show_dropped, expanded_done: expanded, home: Some(Path::new("/home/u")), now: 0 };
    build(snap, filter, &ui, &no_agents, &ACCENTS)
}

#[test]
fn doing_is_newest_first_across_projects() {
    let snap = Snapshot {
        projects: vec![
            project(1, vec![task(10, vec![st(11, Status::Doing, 100), st(12, Status::Doing, 300)])], vec![]),
            project(2, vec![], vec![st(21, Status::Doing, 200), st(22, Status::Todo, 900)]),
        ],
    };
    let m = run(&snap, Filter::All, &HashSet::new(), false);
    assert_eq!(m.doing.iter().map(|d| d.station).collect::<Vec<_>>(), vec![12, 21, 11]);
    assert_eq!(m.doing_total, 3);
    assert_eq!(m.doing[1].task, None);
    assert_eq!(m.doing[0].path_short, "~/p1");
    assert_eq!(m.doing[0].task_title, "c10");
    let only2 = run(&snap, Filter::Project(2), &HashSet::new(), false);
    assert_eq!(only2.doing.len(), 1);
    assert_eq!(only2.doing_total, 3, "totals are board-wide");
}

#[test]
fn tasks_with_doing_come_first_and_done_tasks_fold() {
    let snap = Snapshot {
        projects: vec![project(
            1,
            vec![
                task(10, vec![st(11, Status::Todo, 0)]),
                task(20, vec![st(21, Status::Done, 50), st(22, Status::Dropped, 0)]),
                task(30, vec![st(31, Status::Done, 0), st(32, Status::Doing, 0)]),
                task(40, vec![]),
            ],
            vec![st(51, Status::Todo, 0)],
        )],
    };
    let m = run(&snap, Filter::All, &HashSet::new(), false);
    let p = &m.projects[0];
    assert_eq!(p.tasks.iter().map(|t| t.id).collect::<Vec<_>>(), vec![Some(30), Some(10), Some(40), None]);
    assert_eq!(p.done_tasks.len(), 1);
    assert_eq!((p.done_tasks[0].id, p.done_tasks[0].stations, p.done_tasks[0].done_at), (20, 1, 50));
    assert_eq!((p.done, p.total, p.doing), (2, 5, 1));
    let t30 = &p.tasks[0];
    assert_eq!((t30.done, t30.total, t30.expanded), (1, 2, false));
    assert_eq!(t30.done_stations.len(), 1);
    assert_eq!(t30.open_stations[0].id, 32);
}

#[test]
fn dropped_stations_only_when_shown() {
    let snap = Snapshot { projects: vec![project(1, vec![task(10, vec![st(11, Status::Todo, 0), st(12, Status::Dropped, 0)])], vec![])] };
    assert_eq!(run(&snap, Filter::All, &HashSet::new(), false).projects[0].tasks[0].open_stations.len(), 1);
    let shown = run(&snap, Filter::All, &HashSet::new(), true);
    assert_eq!(shown.projects[0].tasks[0].open_stations.len(), 2);
    assert_eq!(shown.projects[0].tasks[0].total, 1, "dropped never counts");
}

#[test]
fn unread_counts_and_unread_filter() {
    let snap = Snapshot {
        projects: vec![
            project(1, vec![task(10, vec![unread(11), st(12, Status::Todo, 0)]), task(20, vec![st(21, Status::Todo, 0)]), task(30, vec![unread(31)])], vec![]),
            project(2, vec![task(40, vec![st(41, Status::Done, 0)])], vec![]),
        ],
    };
    let all = run(&snap, Filter::All, &HashSet::new(), false);
    assert_eq!(all.unread_total, 2);
    assert_eq!(all.projects[0].tasks[0].unread, 1);
    assert!(all.projects[0].tasks[0].done_stations[0].unread);
    let u = run(&snap, Filter::Unread, &HashSet::new(), false);
    assert_eq!(u.projects.len(), 1, "projects without unread are left out");
    let tasks = &u.projects[0].tasks;
    assert_eq!(tasks.iter().map(|t| t.id).collect::<Vec<_>>(), vec![Some(10), Some(30)], "fully done tasks with unread show as cards");
    assert!(tasks.iter().all(|t| t.expanded));
}

#[test]
fn expanded_follows_ui_state() {
    let snap = Snapshot { projects: vec![project(3, vec![task(10, vec![st(11, Status::Done, 0), st(12, Status::Todo, 0)])], vec![st(13, Status::Done, 0), st(14, Status::Todo, 0)])] };
    let open: HashSet<i64> = [10, loose_key(3)].into();
    let m = run(&snap, Filter::All, &open, false);
    assert!(m.projects[0].tasks.iter().all(|t| t.expanded));
}

#[test]
fn missing_project_filter_falls_back_to_all() {
    let snap = Snapshot { projects: vec![project(1, vec![task(10, vec![])], vec![])] };
    assert_eq!(run(&snap, Filter::Project(9), &HashSet::new(), false).projects.len(), 1);
}

#[test]
fn column_breakpoints() {
    assert_eq!(columns(1199.), 2);
    assert_eq!(columns(1200.), 3);
    assert_eq!(columns(760.), 2);
    assert_eq!(columns(759.), 1);
}

#[test]
fn paths_shorten_home() {
    assert_eq!(short_path(Path::new("/home/u"), Some(Path::new("/home/u"))), "~");
    assert_eq!(short_path(Path::new("/home/u/a/b"), Some(Path::new("/home/u"))), "~/a/b");
    assert_eq!(short_path(Path::new("/home/uu"), Some(Path::new("/home/u"))), "/home/uu");
    assert_eq!(short_path(Path::new("/x"), None), "/x");
}

#[test]
fn empty_snapshot() {
    let m = run(&Snapshot { projects: vec![] }, Filter::Unread, &HashSet::new(), false);
    assert!(m.doing.is_empty() && m.projects.is_empty());
    let m = run(&Snapshot { projects: vec![project(1, vec![], vec![])] }, Filter::All, &HashSet::new(), false);
    assert!(m.projects[0].tasks.is_empty());
}

#[test]
fn excerpt_cuts_by_chars() {
    let long = "结".repeat(45);
    let e = excerpt(&long, 40);
    assert_eq!(e.chars().count(), 41);
    assert!(e.ends_with('…'));
    assert_eq!(excerpt("短 结论\n第二行", 40), "短 结论 第二行");
}

#[test]
fn dates_are_local() {
    let at = 1_765_800_000; // 2025-12-15 around noon UTC
    let lt = crate::launcher::sessions_model::time::local(std::time::UNIX_EPOCH + std::time::Duration::from_secs(at as u64));
    let d = date(at, at);
    assert!(d.contains(&lt.day.to_string()) && d.contains(&lt.month.to_string()) || d.contains(&format!(" {}", lt.day)), "{d}");
    assert!(!d.contains(&lt.year.to_string()), "same year: no year");
    assert!(date(at, at + 400 * 86_400).contains(&lt.year.to_string()), "other year shows it");
}

#[test]
fn station_sub_lines() {
    let agent = vec![("claude".to_string(), AgentDisplay::Running)];
    let doing = CardView { doing_since: Some(100), ..st(1, Status::Doing, 0) };
    let s = sub(&doing, &agent, 100 + 300);
    assert!(s.starts_with(&format!("{} · claude · ", crate::i18n::text("进行中", "In progress"))), "{s}");
    let concl = CardView { conclusion: Some("结".repeat(50)), ..st(2, Status::Done, 1_765_800_000) };
    let s = sub(&concl, &agent, 1_765_800_000);
    assert!(s.starts_with(&format!("{}… · claude · ", "结".repeat(40))), "{s}");
    let bare = CardView { doing_since: Some(1_765_800_000 - 600), ..st(3, Status::Done, 1_765_800_000) };
    let s = sub(&bare, &[], 1_765_800_000);
    assert_eq!(s.matches(" · ").count(), 1, "date · took: {s}");
    assert_eq!(sub(&st(4, Status::Todo, 0), &[], 0), crate::i18n::text("待做", "To do"));
}
