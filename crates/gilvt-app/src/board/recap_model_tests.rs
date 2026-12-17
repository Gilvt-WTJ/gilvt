use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use gilvt_board::{CardDetail, CardView, EventView, Kind, LinkView, ProjectRef, SessionRef, Status};
use gilvt_snapshot::{ChangeStatus, FileChange, TreeId};

use super::recap_model::*;
use crate::inspector::artifacts_model::tests_support::card;
use crate::inspector::artifacts_model::{ArtCard, CardRange, FileRow};

fn sref(id: &str) -> SessionRef {
    SessionRef { agent: "claude".into(), session_id: id.into() }
}

fn ev(at: i64, kind: &str) -> EventView {
    EventView { at, kind: kind.into(), text: String::new(), session: None }
}

fn link(id: &str, role: &str, at: i64) -> LinkView {
    LinkView { session: sref(id), role: role.into(), at }
}

fn detail(events: Vec<EventView>, sessions: Vec<LinkView>) -> CardDetail {
    CardDetail {
        card: CardView { id: 12, kind: Kind::Change, title: "t".into(), status: Some(Status::Done), notes: String::new(), sessions, updated_at: 0, unread: false, last_event_at: 0, conclusion: None, doing_since: None },
        project: ProjectRef { id: 1, name: "p".into(), path: PathBuf::from("/p") },
        task: None,
        position: (1, 1),
        events,
        conclusion: Some("done it".into()),
        siblings: vec![(12, Status::Done)],
        missing: false,
    }
}

fn range(before: &str, after: &str) -> CardRange {
    CardRange { repo_root: PathBuf::from("/r"), before: TreeId(before.into()), after: TreeId(after.into()), label: "x".into(), scope: "这一轮" }
}

fn file(path: &str, added: u32, removed: u32) -> FileRow {
    FileRow { path: path.into(), abs: PathBuf::from("/r").join(path), status: 'M', added, removed, binary: false, old_path: None }
}

fn task(key: u32, at: u64, prompt: &str, f: &str, r: Option<CardRange>) -> ArtCard {
    ArtCard { started_at: Some(UNIX_EPOCH + Duration::from_secs(at)), prompt: prompt.into(), files: vec![file(f, 1, 0)], range: r, ..card(key) }
}

fn no_diff(_: &CardRange) -> Option<Result<Vec<FileChange>, String>> {
    panic!("a single card needs no net diff")
}

fn two_cards() -> Vec<(SessionRef, Vec<ArtCard>)> {
    vec![(sref("s1"), vec![task(1, 100, "do A", "a.txt", Some(range("t0", "t1"))), task(2, 300, "do B", "b.txt", Some(range("t2", "t3")))])]
}

fn paths(o: &RecapOutput) -> Vec<String> {
    match o {
        RecapOutput::Files { files, .. } | RecapOutput::WholeSession(files) => files.iter().map(|f| f.path.clone()).collect(),
        RecapOutput::Computing => panic!("computing"),
    }
}

fn texts(r: &Recap) -> Vec<&str> {
    r.prompts.iter().map(|p| p.text.as_str()).collect()
}

#[test]
fn two_stations_in_one_session_split_by_window() {
    let d = detail(vec![ev(100, "created"), ev(250, "started"), ev(400, "done")], vec![link("s1", "started", 250)]);
    let r = build_recap(&d, &two_cards(), &no_diff, &[]);
    assert_eq!(texts(&r), ["do B"]);
    assert_eq!(paths(&r.output), ["b.txt"]);
    let RecapOutput::Files { range: got, counts_hidden, .. } = &r.output else { panic!() };
    assert_eq!(got.as_ref().unwrap().before, TreeId("t2".into()));
    assert!(!counts_hidden);
    assert_eq!(r.conclusion.as_deref(), Some("done it"));
}

#[test]
fn no_start_event_falls_back_to_link_time() {
    let d = detail(vec![ev(100, "created"), ev(400, "done")], vec![link("s1", "created", 100), link("s1", "started", 250)]);
    let r = build_recap(&d, &two_cards(), &no_diff, &[]);
    assert_eq!(texts(&r), ["do B"]);
    assert_eq!(paths(&r.output), ["b.txt"]);
    let w = station_window(&d).unwrap();
    assert_eq!(w.from, UNIX_EPOCH + Duration::from_secs(250));
    assert_eq!(w.to, UNIX_EPOCH + Duration::from_secs(400));
}

#[test]
fn no_range_hides_counts() {
    let d = detail(vec![ev(250, "started"), ev(400, "done")], vec![link("s1", "started", 250)]);
    let cards = vec![(sref("s1"), vec![task(2, 300, "do B", "b.txt", None)])];
    let r = build_recap(&d, &cards, &no_diff, &[]);
    let RecapOutput::Files { range, counts_hidden, .. } = &r.output else { panic!() };
    assert!(range.is_none() && *counts_hidden);
}

#[test]
fn multi_card_window_uses_net_diff() {
    let d = detail(vec![ev(50, "started"), ev(400, "done")], vec![link("s1", "started", 50)]);
    let change = FileChange { path: "a.txt".into(), old_path: None, status: ChangeStatus::M, added: 3, removed: 1, binary: false };
    let diff = |r: &CardRange| {
        assert_eq!((r.before.0.as_str(), r.after.0.as_str()), ("t0", "t3"));
        Some(Ok(vec![change.clone()]))
    };
    let r = build_recap(&d, &two_cards(), &diff, &[]);
    let RecapOutput::Files { files, range, counts_hidden } = &r.output else { panic!() };
    assert_eq!((files[0].path.as_str(), files[0].added, files[0].removed, files.len()), ("a.txt", 3, 1, 1));
    let range = range.as_ref().unwrap();
    assert_eq!((range.before.0.as_str(), range.after.0.as_str(), range.label.as_str(), range.scope), ("t0", "t3", "本站", "这一站"));
    assert!(!counts_hidden);
    assert_eq!(texts(&r), ["do A", "do B"]);

    let pending = |_: &CardRange| None;
    assert_eq!(build_recap(&d, &two_cards(), &pending, &[]).output, RecapOutput::Computing);
    let failed = |_: &CardRange| Some(Err("boom".to_string()));
    let r = build_recap(&d, &two_cards(), &failed, &[]);
    let RecapOutput::Files { range, counts_hidden, .. } = &r.output else { panic!() };
    assert!(range.is_none() && *counts_hidden);
    assert_eq!(paths(&r.output), ["a.txt", "b.txt"]);
}

#[test]
fn no_window_is_whole_session() {
    let d = detail(Vec::new(), Vec::new());
    let r = build_recap(&d, &two_cards(), &no_diff, &["abc1234 fix".to_string()]);
    assert!(station_window(&d).is_none());
    assert!(matches!(r.output, RecapOutput::WholeSession(_)));
    assert_eq!(paths(&r.output), ["a.txt", "b.txt"]);
    assert_eq!(r.facts.commits, ["abc1234 fix"]);
    assert_eq!(r.facts.took, None);
}

#[test]
fn two_sessions_merge_files_by_path() {
    let d = detail(vec![ev(50, "started"), ev(400, "done")], vec![link("s1", "started", 50), link("s2", "started", 60)]);
    let mut c1 = task(1, 100, "do A", "a.txt", Some(range("t0", "t1")));
    c1.files = vec![file("a.txt", 1, 0)];
    let mut c2 = task(2, 200, "do B", "a.txt", Some(range("u0", "u1")));
    c2.files = vec![file("a.txt", 2, 1)];
    let cards = vec![(sref("s1"), vec![c1]), (sref("s2"), vec![c2])];
    let r = build_recap(&d, &cards, &no_diff, &[]);
    let RecapOutput::Files { files, range, .. } = &r.output else { panic!() };
    assert_eq!((files.len(), files[0].path.as_str(), files[0].added, files[0].removed), (1, "a.txt", 3, 1));
    assert!(range.is_none());
}

#[test]
fn facts_count_sessions_and_files() {
    let d = detail(vec![ev(250, "started"), ev(400, "done")], vec![link("s0", "created", 100), link("s1", "started", 250)]);
    let r = build_recap(&d, &two_cards(), &no_diff, &[]);
    assert_eq!(r.facts.sessions, 1);
    assert_eq!(r.facts.files, 1);
    assert_eq!(r.facts.took, Some(Duration::from_secs(150)));
}

#[test]
fn inline_marks_bold_and_code() {
    let (text, marks) = inline_marks("跑了 `cargo test`，**全部**通过");
    assert_eq!(text, "跑了 cargo test，全部通过");
    assert_eq!(marks, vec![(text.find("cargo").unwrap()..text.find("，").unwrap(), Mark::Code), (text.find("全部").unwrap()..text.find("通过").unwrap(), Mark::Bold)]);
    // An unclosed marker stays as typed.
    assert_eq!(inline_marks("a ** b `c"), ("a ** b `c".to_string(), vec![]));
}

#[test]
fn list_items() {
    assert_eq!(list_item("- a"), Some(("•".to_string(), "a")));
    assert_eq!(list_item("12. b"), Some(("12.".to_string(), "b")));
    assert_eq!(list_item("12.b"), None);
    assert_eq!(list_item("plain"), None);
}

#[test]
fn prompt_clamped_estimate() {
    assert!(!prompt_clamped("短消息", 300.));
    assert!(prompt_clamped("a\nb\nc", 300.));
    assert!(prompt_clamped(&"写".repeat(60), 300.), "60 CJK chars at 12px are over two 300px lines");
    assert!(!prompt_clamped(&"x".repeat(60), 300.), "60 ASCII chars fit in two lines");
}

#[test]
fn commit_cache_follows_the_window() {
    let cached = ((100, 200), vec!["abc x".to_string()]);
    assert_eq!(crate::board::cached_commits(Some(&cached), (100, 200)), Some(&["abc x".to_string()][..]));
    assert_eq!(crate::board::cached_commits(Some(&cached), (100, 500)), None, "reopened and done again: refetch");
    assert_eq!(crate::board::cached_commits(None, (100, 200)), None);
}

#[test]
fn back_to_back_stations_split_turns_within_a_second() {
    // One session: turn 1 (10.9 s) does station A (started 10, done 11), turn 2 (11.7 s) does B (started 11, done 12).
    let at = |ms: u64| Some(UNIX_EPOCH + Duration::from_millis(ms));
    let mut t1 = task(1, 0, "继续看板 #2", "a.txt", None);
    t1.started_at = at(10_900);
    let mut t2 = task(2, 0, "接着做下一站", "b.txt", None);
    t2.started_at = at(11_700);
    let cards = vec![(sref("s1"), vec![t1, t2])];
    let a = detail(vec![ev(10, "started"), ev(11, "done")], vec![link("s1", "started", 10)]);
    let b = detail(vec![ev(11, "started"), ev(12, "done")], vec![link("s1", "started", 11)]);
    let texts = |r: &Recap| r.prompts.iter().map(|p| p.text.clone()).collect::<Vec<_>>();
    assert_eq!(texts(&build_recap(&a, &cards, &no_diff, &[])), ["继续看板 #2"]);
    let rb = build_recap(&b, &cards, &no_diff, &[]);
    assert_eq!(texts(&rb), ["接着做下一站"]);
    assert_eq!(paths(&rb.output), ["b.txt"]);
}
