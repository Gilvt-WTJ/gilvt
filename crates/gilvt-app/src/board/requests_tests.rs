use super::*;
use gilvt_board::{Board, Op, Status};

fn board() -> (tempfile::TempDir, Board) {
    let dir = tempfile::tempdir().unwrap();
    let (board, _) = Board::open(&dir.path().join("board.db")).unwrap();
    (dir, board)
}

#[test]
fn start_without_session_still_changes_status() {
    let (dir, mut b) = board();
    let added = b.apply(&Op::Add { project_dir: dir.path().into(), title: "t".into(), parent: None, task: false, note: None }, None, 1).unwrap();
    let id = added.ids[0];
    let op = serde_json::json!({"op": "set_status", "id": id, "status": "doing"});
    let (resp, applied) = answer(&mut b, dir.path(), op, None, 2);
    assert!(matches!(resp, Response::Tool { is_error: false, .. }), "{resp:?}");
    assert!(applied.is_some());
    let card = b.card_detail(id).unwrap().card;
    assert_eq!(card.status, Some(Status::Doing));
    assert!(card.sessions.is_empty());
}

#[test]
fn request_uses_cwd_project() {
    let (_db, mut b) = board();
    let cwd = tempfile::tempdir().unwrap();
    let op = serde_json::json!({"op": "add", "project_dir": ".", "title": "x", "parent": null});
    let (resp, _) = answer(&mut b, cwd.path(), op, None, 1);
    let Response::Tool { text, is_error: false } = resp else { panic!("{resp:?}") };
    assert!(text.starts_with("已添加 #1 x"), "{text}");
    let snap = b.snapshot().unwrap();
    assert_eq!(snap.projects.len(), 1);
    assert_eq!(snap.projects[0].path, gilvt_board::resolve_project_dir(cwd.path()));
}

#[test]
fn bad_op_json_is_error_response() {
    let (dir, mut b) = board();
    let (resp, applied) = answer(&mut b, dir.path(), serde_json::json!({"op": "explode"}), None, 1);
    assert!(matches!(resp, Response::Tool { is_error: true, .. }), "{resp:?}");
    assert!(applied.is_none());
}
