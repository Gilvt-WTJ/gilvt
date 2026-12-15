use crate::{Access, Board, BoardError, Kind, Op, SessionRef, Status};
use std::path::PathBuf;

pub(crate) fn proj() -> PathBuf {
    PathBuf::from("/tmp/gilvt-board-test/proj-a")
}

pub(crate) fn new_board() -> (tempfile::TempDir, Board) {
    let dir = tempfile::tempdir().unwrap();
    let (b, _) = Board::open(&dir.path().join("board.db")).unwrap();
    (dir, b)
}

pub(crate) fn add_task(b: &mut Board, title: &str) -> i64 {
    let op = Op::Add { project_dir: proj(), title: title.into(), parent: None, task: true, note: None };
    b.apply(&op, None, 100).unwrap().ids[0]
}

pub(crate) fn add_change(b: &mut Board, parent: Option<i64>, title: &str) -> i64 {
    let op = Op::Add { project_dir: proj(), title: title.into(), parent, task: false, note: None };
    b.apply(&op, None, 100).unwrap().ids[0]
}

fn claude() -> SessionRef {
    SessionRef { agent: "claude".into(), session_id: "s1".into() }
}

fn titles(b: &Board, task: i64) -> Vec<String> {
    let snap = b.snapshot().unwrap();
    let t = snap.projects[0].tasks.iter().find(|t| t.card.id == task).unwrap();
    t.changes.iter().map(|c| c.title.clone()).collect()
}

#[test]
fn add_many_creates_ordered_changes_under_task() {
    let (_d, mut b) = new_board();
    let task = add_task(&mut b, "任务");
    let op = Op::AddMany { project_dir: proj(), parent: Some(task), titles: vec!["a".into(), "b".into(), "c".into()] };
    let applied = b.apply(&op, None, 101).unwrap();
    assert_eq!(applied.ids, vec![task + 1, task + 2, task + 3]);
    assert_eq!(titles(&b, task), ["a", "b", "c"]);
    let snap = b.snapshot().unwrap();
    assert_eq!(snap.projects[0].name, "proj-a");
    assert_eq!(snap.projects[0].tasks[0].changes[0].status, Some(Status::Todo));
    assert_eq!(snap.projects[0].tasks[0].card.status, None);
}

#[test]
fn add_without_parent_goes_to_loose() {
    let (_d, mut b) = new_board();
    let id = add_change(&mut b, None, "零散");
    let snap = b.snapshot().unwrap();
    assert!(snap.projects[0].tasks.is_empty());
    assert_eq!(snap.projects[0].loose.len(), 1);
    assert_eq!(snap.projects[0].loose[0].id, id);
    assert_eq!(snap.projects[0].loose[0].kind, Kind::Change);
}

#[test]
fn add_task_with_parent_is_invalid() {
    let (_d, mut b) = new_board();
    let task = add_task(&mut b, "t");
    let op = Op::Add { project_dir: proj(), title: "x".into(), parent: Some(task), task: true, note: None };
    assert!(matches!(b.apply(&op, None, 1), Err(BoardError::Invalid(_))));
    let op = Op::Add { project_dir: proj(), title: "  ".into(), parent: None, task: false, note: None };
    assert!(matches!(b.apply(&op, None, 1), Err(BoardError::Invalid(_))));
}

#[test]
fn set_status_records_event_and_link() {
    let (_d, mut b) = new_board();
    let id = add_change(&mut b, None, "c");
    b.apply(&Op::SetStatus { id, status: Status::Doing, note: None, by_user: false }, Some(&claude()), 200).unwrap();
    let d = b.card_detail(id).unwrap();
    assert_eq!(d.card.status, Some(Status::Doing));
    let kinds: Vec<_> = d.events.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, ["created", "started"]);
    assert_eq!(d.card.sessions.len(), 1);
    assert_eq!(d.card.sessions[0].role, "started");
    assert_eq!(d.card.sessions[0].session, claude());
    assert_eq!(b.cards_for_session(&claude()).unwrap(), vec![id]);
}

#[test]
fn conclusion_prefers_last_done_note() {
    let (_d, mut b) = new_board();
    let id = add_change(&mut b, None, "c");
    b.apply(&Op::SetNotes { id, text: "计划".into() }, None, 1).unwrap();
    assert_eq!(b.card_detail(id).unwrap().conclusion.as_deref(), Some("计划"));
    b.apply(&Op::SetStatus { id, status: Status::Done, note: Some("第一次".into()), by_user: false }, None, 2).unwrap();
    b.apply(&Op::SetStatus { id, status: Status::Todo, note: None, by_user: false }, None, 3).unwrap();
    b.apply(&Op::SetStatus { id, status: Status::Done, note: Some("最终".into()), by_user: false }, None, 4).unwrap();
    assert_eq!(b.card_detail(id).unwrap().conclusion.as_deref(), Some("最终"));
    let other = add_change(&mut b, None, "empty");
    assert_eq!(b.card_detail(other).unwrap().conclusion, None);
}

#[test]
fn move_changes_parent_and_order() {
    let (_d, mut b) = new_board();
    let t1 = add_task(&mut b, "t1");
    let t2 = add_task(&mut b, "t2");
    let x = add_change(&mut b, Some(t2), "x");
    let y = add_change(&mut b, Some(t2), "y");
    let m = add_change(&mut b, Some(t1), "m");
    b.apply(&Op::Move { id: m, parent: Some(t2), before: Some(y) }, None, 5).unwrap();
    assert_eq!(titles(&b, t2), ["x", "m", "y"]);
    assert!(titles(&b, t1).is_empty());
    // Repeated inserts at the same spot exhaust the gap and force a renumber; the order must stay right.
    let mut want = vec!["x".to_string(), "m".to_string(), "y".to_string()];
    for i in 0..15 {
        let id = add_change(&mut b, Some(t2), &format!("n{i}"));
        b.apply(&Op::Move { id, parent: Some(t2), before: Some(y) }, None, 6).unwrap();
        want.insert(want.len() - 1, format!("n{i}"));
    }
    assert_eq!(titles(&b, t2), want);
    // No `before` appends; parent None makes it loose.
    b.apply(&Op::Move { id: x, parent: Some(t2), before: None }, None, 7).unwrap();
    assert_eq!(titles(&b, t2).last().unwrap(), "x");
    b.apply(&Op::Move { id: x, parent: None, before: None }, None, 8).unwrap();
    assert_eq!(b.snapshot().unwrap().projects[0].loose[0].id, x);
}

#[test]
fn delete_removes_events() {
    let (_d, mut b) = new_board();
    let id = add_change(&mut b, None, "c");
    b.apply(&Op::SetStatus { id, status: Status::Doing, note: None, by_user: false }, Some(&claude()), 2).unwrap();
    b.apply(&Op::Delete { id }, None, 3).unwrap();
    assert_eq!(b.card_detail(id), Err(BoardError::NotFound(id)));
    for t in ["events", "card_sessions"] {
        let n: i64 = b.conn.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "{t}");
    }
    assert_eq!(b.apply(&Op::Delete { id }, None, 4).unwrap_err(), BoardError::NotFound(id));
}

#[test]
fn delete_task_keeps_its_changes_as_loose() {
    let (_d, mut b) = new_board();
    let t = add_task(&mut b, "t");
    let c = add_change(&mut b, Some(t), "c");
    b.apply(&Op::Delete { id: t }, None, 3).unwrap();
    let snap = b.snapshot().unwrap();
    assert!(snap.projects[0].tasks.is_empty());
    assert_eq!(snap.projects[0].loose[0].id, c);
}

fn count(b: &Board, t: &str) -> i64 {
    b.conn.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0)).unwrap()
}

#[test]
fn delete_tree_removes_task_and_its_changes() {
    let (_d, mut b) = new_board();
    let t = add_task(&mut b, "t");
    let a = add_change(&mut b, Some(t), "a");
    let c = add_change(&mut b, Some(t), "c");
    let other = add_task(&mut b, "other");
    let keep = add_change(&mut b, Some(other), "keep");
    for id in [t, a, c, keep] {
        b.apply(&Op::SetStatus { id, status: Status::Doing, note: None, by_user: false }, Some(&claude()), 2).unwrap();
    }
    let applied = b.apply(&Op::DeleteTree { id: t }, None, 3).unwrap();
    assert_eq!(applied.ids, vec![t, a, c]);
    for id in [t, a, c] {
        assert_eq!(b.card_detail(id), Err(BoardError::NotFound(id)));
    }
    assert!(b.card_detail(other).is_ok() && b.card_detail(keep).is_ok());
    assert_eq!(count(&b, "cards"), 2);
    let ev: i64 = b.conn.query_row("SELECT count(*) FROM events WHERE card_id IN (?1, ?2, ?3)", [t, a, c], |r| r.get(0)).unwrap();
    assert_eq!(ev, 0);
    let cs: i64 = b.conn.query_row("SELECT count(*) FROM card_sessions WHERE card_id IN (?1, ?2, ?3)", [t, a, c], |r| r.get(0)).unwrap();
    assert_eq!(cs, 0);
    assert_eq!(count(&b, "card_sessions"), 1);
}

#[test]
fn delete_tree_on_a_change_deletes_just_it() {
    let (_d, mut b) = new_board();
    let t = add_task(&mut b, "t");
    let a = add_change(&mut b, Some(t), "a");
    let c = add_change(&mut b, Some(t), "c");
    let applied = b.apply(&Op::DeleteTree { id: a }, None, 3).unwrap();
    assert_eq!(applied.ids, vec![a]);
    assert_eq!(b.card_detail(a), Err(BoardError::NotFound(a)));
    assert!(b.card_detail(t).is_ok() && b.card_detail(c).is_ok());
}

#[test]
fn delete_project_removes_everything() {
    let (_d, mut b) = new_board();
    let t = add_task(&mut b, "t");
    let a = add_change(&mut b, Some(t), "a");
    let loose = add_change(&mut b, None, "loose");
    b.apply(&Op::SetStatus { id: a, status: Status::Doing, note: None, by_user: false }, Some(&claude()), 2).unwrap();
    let other = Op::Add { project_dir: "/tmp/gilvt-board-test/proj-b".into(), title: "o".into(), parent: None, task: false, note: None };
    let o = b.apply(&other, None, 5).unwrap().ids[0];
    let project = b.card_detail(t).unwrap().project.id;
    b.apply(&Op::DeleteProject { project }, None, 6).unwrap();
    for id in [t, a, loose] {
        assert_eq!(b.card_detail(id), Err(BoardError::NotFound(id)));
    }
    assert!(b.card_detail(o).is_ok());
    let snap = b.snapshot().unwrap();
    assert_eq!(snap.projects.len(), 1);
    assert_ne!(snap.projects[0].id, project);
    assert_eq!(count(&b, "cards"), 1);
    let ev: i64 = b.conn.query_row("SELECT count(*) FROM events WHERE card_id != ?1", [o], |r| r.get(0)).unwrap();
    assert_eq!(ev, 0);
    assert_eq!(count(&b, "card_sessions"), 0);
    assert!(matches!(b.apply(&Op::DeleteProject { project }, None, 7), Err(BoardError::Invalid(_))));
}

#[test]
fn next_skips_done_tasks_and_non_todo() {
    let (_d, mut b) = new_board();
    assert_eq!(b.next(&proj()).unwrap(), None);
    let t1 = add_task(&mut b, "t1");
    add_change(&mut b, Some(t1), "a1");
    let t2 = add_task(&mut b, "t2");
    let b1 = add_change(&mut b, Some(t2), "b1");
    let b2 = add_change(&mut b, Some(t2), "b2");
    let t3 = add_task(&mut b, "t3");
    let c1 = add_change(&mut b, Some(t3), "c1");
    b.apply(&Op::SetStatus { id: t1, status: Status::Done, note: None, by_user: false }, None, 2).unwrap();
    assert_eq!(b.next(&proj()).unwrap(), Some(b1));
    b.apply(&Op::SetStatus { id: b1, status: Status::Doing, note: None, by_user: false }, None, 3).unwrap();
    assert_eq!(b.next(&proj()).unwrap(), Some(b2));
    b.apply(&Op::SetStatus { id: b2, status: Status::Dropped, note: None, by_user: false }, None, 4).unwrap();
    assert_eq!(b.next(&proj()).unwrap(), Some(c1));
    assert_eq!(b.next(&PathBuf::from("/nope")).unwrap(), None);
}

#[test]
fn progress_counts_done_over_not_dropped() {
    let (_d, mut b) = new_board();
    assert_eq!(b.progress(&proj()).unwrap(), None);
    let t = add_task(&mut b, "t");
    let c1 = add_change(&mut b, Some(t), "1");
    let c2 = add_change(&mut b, Some(t), "2");
    let c3 = add_change(&mut b, None, "3");
    let _c4 = add_change(&mut b, Some(t), "4");
    b.apply(&Op::SetStatus { id: c1, status: Status::Done, note: None, by_user: false }, None, 2).unwrap();
    b.apply(&Op::SetStatus { id: c2, status: Status::Dropped, note: None, by_user: false }, None, 2).unwrap();
    b.apply(&Op::SetStatus { id: c3, status: Status::Done, note: None, by_user: false }, None, 2).unwrap();
    assert_eq!(b.progress(&proj()).unwrap(), Some((2, 3)));
}

#[test]
fn note_rename_link_and_rename_project() {
    let (_d, mut b) = new_board();
    let id = add_change(&mut b, None, "old");
    b.apply(&Op::Note { id, text: "hello".into() }, Some(&claude()), 2).unwrap();
    b.apply(&Op::Rename { id, title: "new".into() }, None, 3).unwrap();
    let other = SessionRef { agent: "codex".into(), session_id: "z".into() };
    b.apply(&Op::Link { id }, Some(&other), 4).unwrap();
    assert!(matches!(b.apply(&Op::Link { id }, None, 5), Err(BoardError::Invalid(_))));
    let d = b.card_detail(id).unwrap();
    assert_eq!(d.card.title, "new");
    assert!(d.events.iter().any(|e| e.kind == "note" && e.text == "hello" && e.session == Some(claude())));
    assert_eq!(d.card.sessions[0].role, "manual");
    let applied = b.apply(&Op::RenameProject { project: d.project.id, name: "看板".into() }, None, 6).unwrap();
    assert_eq!(applied.project, d.project.id);
    assert_eq!(b.snapshot().unwrap().projects[0].name, "看板");
}

#[test]
fn read_only_board_refuses_writes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("board.db");
    let (b, _) = Board::open(&path).unwrap();
    drop(b);
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute("UPDATE meta SET value='99' WHERE key='schema_version'", []).unwrap();
    drop(conn);
    let (mut b, _) = Board::open(&path).unwrap();
    assert_eq!(b.access(), Access::ReadOnlyNewer);
    let op = Op::Add { project_dir: proj(), title: "x".into(), parent: None, task: false, note: None };
    assert_eq!(b.apply(&op, None, 1).unwrap_err(), BoardError::NewerVersion);
}

#[test]
fn concurrent_writers_lose_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("board.db");
    let id = {
        let (mut b, _) = Board::open(&path).unwrap();
        add_change(&mut b, None, "shared")
    };
    let handles: Vec<_> = (0..3)
        .map(|t| {
            let path = path.clone();
            std::thread::spawn(move || {
                let (mut b, _) = Board::open(&path).unwrap();
                for i in 0..50 {
                    b.apply(&Op::Note { id, text: format!("{t}-{i}") }, None, 10).unwrap();
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let (b, _) = Board::open(&path).unwrap();
    let notes = b.card_detail(id).unwrap().events.iter().filter(|e| e.kind == "note").count();
    assert_eq!(notes, 150);
}

#[test]
fn op_json_round_trips_with_op_tag() {
    let op = Op::SetStatus { id: 3, status: Status::Doing, note: None, by_user: false };
    let v = serde_json::to_value(&op).unwrap();
    assert_eq!(v["op"], "set_status");
    assert_eq!(v["status"], "doing");
    assert_eq!(serde_json::from_value::<Op>(v).unwrap(), op);
    let add: Op = serde_json::from_str(r#"{"op":"add","project_dir":"/p","title":"t","parent":null}"#).unwrap();
    assert!(matches!(add, Op::Add { task: false, note: None, .. }));
}

#[test]
fn note_text_is_trimmed_and_empty_is_rejected() {
    let (_d, mut b) = new_board();
    let id = add_change(&mut b, None, "c");
    assert_eq!(
        b.apply(&Op::Note { id, text: "  \n".into() }, None, 2).unwrap_err(),
        BoardError::Invalid("备注不能为空".into())
    );
    b.apply(&Op::Note { id, text: "  hi  ".into() }, None, 3).unwrap();
    b.apply(&Op::SetStatus { id, status: Status::Done, note: Some("   ".into()), by_user: false }, None, 4).unwrap();
    let d = b.card_detail(id).unwrap();
    assert_eq!(d.events.iter().find(|e| e.kind == "note").unwrap().text, "hi");
    assert_eq!(d.events.last().unwrap().text, "");
    assert_eq!(d.conclusion, None);
}

#[test]
fn card_detail_lists_the_line_siblings() {
    let (_d, mut b) = new_board();
    let task = add_task(&mut b, "t");
    let a = add_change(&mut b, Some(task), "a");
    let c = add_change(&mut b, Some(task), "c");
    b.apply(&Op::SetStatus { id: a, status: Status::Done, note: None, by_user: false }, None, 200).unwrap();
    let d = b.card_detail(c).unwrap();
    assert_eq!(d.position, (2, 2));
    assert_eq!(d.siblings, vec![(a, Status::Done), (c, Status::Todo)]);
    assert!(d.missing, "the test project directory does not exist");
    let t = b.card_detail(task).unwrap();
    assert_eq!(t.siblings, vec![(task, Status::Doing)], "a task's status is summarised");
}

fn unread(b: &Board, id: i64) -> bool {
    let snap = b.snapshot().unwrap();
    let p = &snap.projects[0];
    p.tasks.iter().flat_map(|t| t.changes.iter()).chain(p.loose.iter()).find(|c| c.id == id).unwrap().unread
}

fn set(b: &mut Board, id: i64, status: Status, by_user: bool, now: i64) {
    b.apply(&Op::SetStatus { id, status, note: None, by_user }, None, now).unwrap();
}

#[test]
fn done_sets_unread_unless_by_user() {
    let (_d, mut b) = new_board();
    let a = add_change(&mut b, None, "a");
    let c = add_change(&mut b, None, "c");
    assert!(!unread(&b, a));
    set(&mut b, a, Status::Done, false, 700);
    set(&mut b, c, Status::Done, true, 8);
    assert!(unread(&b, a));
    assert!(!unread(&b, c));
    let snap = b.snapshot().unwrap();
    assert_eq!(snap.projects[0].loose[0].last_event_at, 700);
}

#[test]
fn reopen_clears_unread() {
    let (_d, mut b) = new_board();
    let a = add_change(&mut b, None, "a");
    set(&mut b, a, Status::Done, false, 2);
    set(&mut b, a, Status::Todo, false, 3);
    assert!(!unread(&b, a));
}

#[test]
fn mark_read_and_mark_all_read() {
    let (_d, mut b) = new_board();
    let other = PathBuf::from("/tmp/gilvt-board-test/proj-b");
    let a = add_change(&mut b, None, "a");
    let c = add_change(&mut b, None, "c");
    let x = b.apply(&Op::Add { project_dir: other, title: "x".into(), parent: None, task: false, note: None }, None, 1).unwrap();
    let x = x.ids[0];
    for id in [a, c, x] {
        set(&mut b, id, Status::Done, false, 2);
    }
    b.apply(&Op::MarkRead { ids: vec![a, 9999] }, None, 3).unwrap();
    assert!(!unread(&b, a));
    assert!(unread(&b, c));
    let p0 = b.snapshot().unwrap().projects[0].id;
    let applied = b.apply(&Op::MarkAllRead { project: Some(p0) }, None, 4).unwrap();
    assert_eq!(applied.ids, vec![c]);
    assert!(!unread(&b, c));
    assert!(b.snapshot().unwrap().projects[1].loose[0].unread);
    let applied = b.apply(&Op::MarkAllRead { project: None }, None, 5).unwrap();
    assert_eq!(applied.ids, vec![x]);
    assert!(!b.snapshot().unwrap().projects[1].loose[0].unread);
}

#[test]
fn agent_name_does_not_override_user() {
    let (_d, mut b) = new_board();
    add_change(&mut b, None, "a");
    let snap = b.snapshot().unwrap();
    assert_eq!(snap.projects[0].name_source, crate::NameSource::Dir);
    let pid = snap.projects[0].id;
    b.apply(&Op::NameProject { project_dir: proj(), name: "Agent Box".into() }, None, 2).unwrap();
    let p = &b.snapshot().unwrap().projects[0];
    assert_eq!((p.name.as_str(), p.name_source), ("Agent Box", crate::NameSource::Agent));
    b.apply(&Op::RenameProject { project: pid, name: "我的".into() }, None, 3).unwrap();
    let applied = b.apply(&Op::NameProject { project_dir: proj(), name: "Other".into() }, None, 4).unwrap();
    assert_eq!(applied.label.as_deref(), Some("我的"));
    let p = &b.snapshot().unwrap().projects[0];
    assert_eq!((p.name.as_str(), p.name_source), ("我的", crate::NameSource::User));
}

#[test]
fn name_is_trimmed_and_limited_to_40() {
    let (_d, mut b) = new_board();
    assert!(matches!(
        b.apply(&Op::NameProject { project_dir: proj(), name: "   ".into() }, None, 1),
        Err(BoardError::Invalid(_))
    ));
    let long = "名".repeat(50);
    b.apply(&Op::NameProject { project_dir: proj(), name: format!("  {long}  ") }, None, 1).unwrap();
    assert_eq!(b.snapshot().unwrap().projects[0].name, "名".repeat(40));
    b.apply(&Op::NameProject { project_dir: proj(), name: "  Box  ".into() }, None, 1).unwrap();
    assert_eq!(b.snapshot().unwrap().projects[0].name, "Box");
}

#[test]
fn new_project_takes_readme_name() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("README.md"), "intro\n# Gilvt 终端\n").unwrap();
    let (_d, mut b) = new_board();
    b.apply(&Op::Add { project_dir: dir.path().into(), title: "a".into(), parent: None, task: false, note: None }, None, 1)
        .unwrap();
    let p = &b.snapshot().unwrap().projects[0];
    assert_eq!((p.name.as_str(), p.name_source), ("Gilvt 终端", crate::NameSource::Readme));
}

#[test]
fn snapshot_has_conclusion_and_doing_since() {
    let (_d, mut b) = new_board();
    let id = add_change(&mut b, None, "c");
    let card = |b: &Board| b.snapshot().unwrap().projects[0].loose[0].clone();
    assert_eq!((card(&b).conclusion, card(&b).doing_since), (None, None));
    b.apply(&Op::SetStatus { id, status: Status::Doing, note: None, by_user: false }, None, 5).unwrap();
    b.apply(&Op::SetStatus { id, status: Status::Todo, note: None, by_user: false }, None, 6).unwrap();
    b.apply(&Op::SetStatus { id, status: Status::Doing, note: None, by_user: false }, None, 7).unwrap();
    assert_eq!(card(&b).doing_since, Some(7), "the last start");
    b.apply(&Op::SetStatus { id, status: Status::Done, note: Some("定了".into()), by_user: false }, None, 9).unwrap();
    b.apply(&Op::SetNotes { id, text: "备注".into() }, None, 10).unwrap();
    assert_eq!(card(&b).conclusion.as_deref(), Some("定了"), "done text only, not notes");
}
