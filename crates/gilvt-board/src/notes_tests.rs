use crate::ops_tests::{add_change, new_board};
use crate::{notes_update_text, Board, NoteUpdate, Op, SessionRef, Status, NOTES_UPDATE_MAX_CHARS};

fn s(id: &str) -> SessionRef {
    SessionRef { agent: "claude".into(), session_id: id.into() }
}

fn start(b: &mut Board, id: i64, by: &SessionRef) {
    b.apply(&Op::SetStatus { id, status: Status::Doing, note: None, by_user: false }, Some(by), 10).unwrap();
}

fn set_notes(b: &mut Board, id: i64, text: &str) {
    b.apply(&Op::SetNotes { id, text: text.into() }, None, 20).unwrap();
}

fn changed(b: &Board, by: &SessionRef) -> Vec<i64> {
    b.notes_changed_for(&by.agent, &by.session_id).unwrap().iter().map(|u| u.id).collect()
}

fn seen_all(b: &mut Board, by: &SessionRef) {
    let ids = changed(b, by);
    b.mark_notes_seen(&by.agent, &by.session_id, &ids).unwrap();
}

#[test]
fn changed_notes_reported_once() {
    let (_d, mut b) = new_board();
    let c = add_change(&mut b, None, "站");
    start(&mut b, c, &s("s1"));
    // Starting marks the notes as seen.
    assert!(changed(&b, &s("s1")).is_empty());
    set_notes(&mut b, c, "用 sqlite\n别用 json");
    let got = b.notes_changed_for("claude", "s1").unwrap();
    assert_eq!(got, vec![NoteUpdate { id: c, title: "站".into(), notes: "用 sqlite\n别用 json".into() }]);
    seen_all(&mut b, &s("s1"));
    assert!(changed(&b, &s("s1")).is_empty());
    set_notes(&mut b, c, "改了");
    assert_eq!(changed(&b, &s("s1")), vec![c]);
    // Another agent with the same session id is a different session.
    assert!(changed(&b, &SessionRef { agent: "codex".into(), session_id: "s1".into() }).is_empty());
}

#[test]
fn empty_notes_not_reported() {
    let (_d, mut b) = new_board();
    let c = add_change(&mut b, None, "站");
    start(&mut b, c, &s("s1"));
    set_notes(&mut b, c, "x");
    seen_all(&mut b, &s("s1"));
    set_notes(&mut b, c, "  \n");
    assert!(changed(&b, &s("s1")).is_empty());
    // Not linked to the session: nothing.
    let other = add_change(&mut b, None, "别的站");
    set_notes(&mut b, other, "y");
    assert!(changed(&b, &s("s1")).is_empty());
}

#[test]
fn done_station_not_reported() {
    let (_d, mut b) = new_board();
    let c = add_change(&mut b, None, "站");
    start(&mut b, c, &s("s1"));
    set_notes(&mut b, c, "x");
    for status in [Status::Done, Status::Dropped] {
        b.apply(&Op::SetStatus { id: c, status, note: None, by_user: true }, None, 30).unwrap();
        assert!(changed(&b, &s("s1")).is_empty(), "{status:?}");
    }
    b.apply(&Op::SetStatus { id: c, status: Status::Todo, note: None, by_user: true }, None, 30).unwrap();
    assert_eq!(changed(&b, &s("s1")), vec![c]);
}

#[test]
fn per_session_independent() {
    let (_d, mut b) = new_board();
    let c = add_change(&mut b, None, "站");
    start(&mut b, c, &s("s1"));
    b.apply(&Op::Link { id: c }, Some(&s("s2")), 11).unwrap();
    set_notes(&mut b, c, "x");
    assert_eq!(changed(&b, &s("s1")), vec![c]);
    assert_eq!(changed(&b, &s("s2")), vec![c]);
    seen_all(&mut b, &s("s1"));
    assert!(changed(&b, &s("s1")).is_empty());
    assert_eq!(changed(&b, &s("s2")), vec![c]);
}

#[test]
fn deleted_card_forgets_seen() {
    let (_d, mut b) = new_board();
    let c = add_change(&mut b, None, "站");
    start(&mut b, c, &s("s1"));
    b.apply(&Op::Delete { id: c }, None, 40).unwrap();
    let n: i64 = b.conn.query_row("SELECT count(*) FROM note_seen", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 0);
}

#[test]
fn update_text_shape() {
    let u = vec![
        NoteUpdate { id: 14, title: "数据层".into(), notes: "用 sqlite\n别用 json".into() },
        NoteUpdate { id: 15, title: "界面".into(), notes: "深色".into() },
    ];
    assert_eq!(
        notes_update_text(&u),
        "[gilvt 项目看板] 用户更新了你正在做的站的备注：\n#14 数据层\n  用 sqlite\n  别用 json\n#15 界面\n  深色"
    );
}

#[test]
fn update_text_truncates_at_600_chars_cjk_safe() {
    let long = "中文备注".repeat(200);
    let u = vec![
        NoteUpdate { id: 3, title: "短".into(), notes: "a".into() },
        NoteUpdate { id: 7, title: "长".into(), notes: long.clone() },
    ];
    let text = notes_update_text(&u);
    assert!(text.chars().count() <= NOTES_UPDATE_MAX_CHARS, "{}", text.chars().count());
    assert!(text.chars().count() > NOTES_UPDATE_MAX_CHARS - 60);
    assert!(text.ends_with("（已截断，运行 gilvt board show 7 看全文）"), "{text}");
    assert!(text.contains("#3 短\n  a\n#7 长\n  中文备注"));
    // Exactly at the limit: not cut.
    let head = "[gilvt 项目看板] 用户更新了你正在做的站的备注：\n#1 t\n  ".chars().count();
    let fit = vec![NoteUpdate { id: 1, title: "t".into(), notes: "字".repeat(NOTES_UPDATE_MAX_CHARS - head) }];
    let text = notes_update_text(&fit);
    assert_eq!(text.chars().count(), NOTES_UPDATE_MAX_CHARS);
    assert!(!text.contains("已截断"));
}
