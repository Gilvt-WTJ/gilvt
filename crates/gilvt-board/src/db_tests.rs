use crate::{Access, Board, BoardError, Opened};
use rusqlite::Connection;

fn db_path(dir: &tempfile::TempDir) -> std::path::PathBuf {
    dir.path().join("board.db")
}

fn table_columns(conn: &Connection, table: &str) -> Vec<String> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info(\"{table}\")")).unwrap();
    stmt.query_map([], |r| r.get::<_, String>(1)).unwrap().map(Result::unwrap).collect()
}

#[test]
fn fresh_db_has_schema_v3() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_path(&dir);
    let (board, opened) = Board::open(&path).unwrap();
    assert_eq!(opened, Opened::Fresh);
    assert_eq!(board.access(), Access::ReadWrite);
    drop(board);

    let conn = Connection::open(&path).unwrap();
    let v: String = conn.query_row("SELECT value FROM meta WHERE key='schema_version'", [], |r| r.get(0)).unwrap();
    assert_eq!(v, "3");
    let mode: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
    assert_eq!(mode, "wal");
    assert_eq!(table_columns(&conn, "meta"), ["key", "value"]);
    assert_eq!(table_columns(&conn, "projects"), ["id", "path", "name", "color", "order", "created_at", "name_source"]);
    assert_eq!(
        table_columns(&conn, "cards"),
        ["id", "project_id", "parent_id", "kind", "title", "status", "notes", "order", "created_at", "updated_at", "unread"]
    );
    assert_eq!(table_columns(&conn, "events"), ["id", "card_id", "at", "kind", "text", "agent", "session_id"]);
    assert_eq!(table_columns(&conn, "card_sessions"), ["card_id", "agent", "session_id", "role", "at"]);
    let idx: i64 = conn
        .query_row("SELECT count(*) FROM sqlite_master WHERE type='index' AND tbl_name='card_sessions' AND sql LIKE '%agent, session_id%'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(idx, 1);
}

#[test]
fn reopen_is_existing() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_path(&dir);
    drop(Board::open(&path).unwrap());
    let (_board, opened) = Board::open(&path).unwrap();
    assert_eq!(opened, Opened::Existing);
}

#[test]
fn newer_schema_opens_read_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_path(&dir);
    drop(Board::open(&path).unwrap());
    Connection::open(&path).unwrap().execute("UPDATE meta SET value='4' WHERE key='schema_version'", []).unwrap();

    let (board, opened) = Board::open(&path).unwrap();
    assert_eq!(opened, Opened::Existing);
    assert_eq!(board.access(), Access::ReadOnlyNewer);
    assert!(board.data_version().is_ok());
    assert_eq!(BoardError::NewerVersion.to_string(), "看板由更新版本的 gilvt 写入");
}

#[test]
fn corrupt_file_is_moved_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_path(&dir);
    std::fs::write(&path, b"not a database").unwrap();

    let (board, opened) = Board::open(&path).unwrap();
    let Opened::Recovered { moved_to } = opened else { panic!("expected Recovered, got {opened:?}") };
    assert!(moved_to.file_name().unwrap().to_str().unwrap().starts_with("board.db.bad-"));
    assert_eq!(std::fs::read(&moved_to).unwrap(), b"not a database");
    assert_eq!(board.access(), Access::ReadWrite);
}

#[test]
fn open_existing_read_only_missing_is_none() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_path(&dir);
    assert!(Board::open_existing_read_only(&path).unwrap().is_none());
    assert!(!path.exists());
}

#[test]
fn open_existing_read_only_reads_existing_board() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_path(&dir);
    drop(Board::open(&path).unwrap());
    let board = Board::open_existing_read_only(&path).unwrap().expect("board exists");
    assert!(board.data_version().is_ok());
}

#[test]
fn concurrent_first_open_all_succeed() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_path(&dir);
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let (path, barrier) = (path.clone(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                Board::open(&path).map(|(b, _)| b.access())
            })
        })
        .collect();
    for h in handles {
        assert_eq!(h.join().unwrap().unwrap(), Access::ReadWrite);
    }
}

#[test]
fn foreign_keys_are_enforced() {
    let dir = tempfile::tempdir().unwrap();
    let (board, _) = Board::open(&db_path(&dir)).unwrap();
    let on: i64 = board.conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0)).unwrap();
    assert_eq!(on, 1);
}

#[test]
fn migrates_v1_to_v2() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_path(&dir);
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(crate::db::V1).unwrap();
        conn.execute_batch(
            "INSERT INTO projects (id, path, name, color, \"order\", created_at) VALUES (1, '/x/alpha', 'alpha', NULL, 1000, 1);
             INSERT INTO projects (id, path, name, color, \"order\", created_at) VALUES (2, '/x/beta', '我的项目', NULL, 2000, 1);
             INSERT INTO cards (id, project_id, parent_id, kind, title, status, notes, \"order\", created_at, updated_at)
               VALUES (1, 1, NULL, 'change', 'a', 'done', '', 1000, 1, 1);
             INSERT INTO events (card_id, at, kind, text) VALUES (1, 5, 'done', '');",
        )
        .unwrap();
    }
    let (board, opened) = Board::open(&path).unwrap();
    assert_eq!(opened, Opened::Existing);
    assert_eq!(board.access(), Access::ReadWrite);
    let v: String = board.conn.query_row("SELECT value FROM meta WHERE key='schema_version'", [], |r| r.get(0)).unwrap();
    assert_eq!(v, "3");
    let snap = board.snapshot().unwrap();
    assert_eq!(snap.projects[0].name_source, crate::NameSource::Dir);
    assert_eq!(snap.projects[1].name_source, crate::NameSource::User);
    assert_eq!(snap.projects[1].name, "我的项目");
    let c = &snap.projects[0].loose[0];
    assert_eq!((c.title.as_str(), c.unread, c.last_event_at), ("a", false, 5));
    drop(board);
    // A second open is a no-op.
    let (board, _) = Board::open(&path).unwrap();
    assert_eq!(board.snapshot().unwrap().projects[1].name_source, crate::NameSource::User);
}

#[test]
fn migrates_v2_to_v3() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_path(&dir);
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(crate::db::V1).unwrap();
        conn.execute_batch(
            "ALTER TABLE projects ADD COLUMN name_source TEXT NOT NULL DEFAULT 'dir';
             ALTER TABLE cards ADD COLUMN unread INTEGER NOT NULL DEFAULT 0;
             UPDATE meta SET value = '2' WHERE key = 'schema_version';
             INSERT INTO projects (id, path, name, color, \"order\", created_at) VALUES (1, '/x/alpha', 'alpha', NULL, 1000, 1);
             INSERT INTO cards (id, project_id, parent_id, kind, title, status, notes, \"order\", created_at, updated_at)
               VALUES (1, 1, NULL, 'change', 'a', 'doing', 'n', 1000, 1, 1);",
        )
        .unwrap();
    }
    // A hook's write-open migrates too, and never creates a missing board.
    assert!(Board::open_existing_for_write(&dir.path().join("none.db")).unwrap().is_none());
    assert!(!dir.path().join("none.db").exists());
    let board = Board::open_existing_for_write(&path).unwrap().unwrap();
    let v: String = board.conn.query_row("SELECT value FROM meta WHERE key='schema_version'", [], |r| r.get(0)).unwrap();
    assert_eq!(v, "3");
    assert_eq!(table_columns(&board.conn, "note_seen"), ["agent", "session_id", "card_id", "notes_hash", "at"]);
    assert_eq!(board.snapshot().unwrap().projects[0].loose[0].notes, "n");
    drop(board);
    let (board, opened) = Board::open(&path).unwrap();
    assert_eq!((opened, board.access()), (Opened::Existing, Access::ReadWrite));
    // A newer board is not opened for writing.
    board.conn.execute("UPDATE meta SET value='999' WHERE key='schema_version'", []).unwrap();
    drop(board);
    assert!(Board::open_existing_for_write(&path).unwrap().is_none());
}
