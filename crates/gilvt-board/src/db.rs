use crate::types::BoardError;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use std::path::{Path, PathBuf};

const SCHEMA_VERSION: i64 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    ReadWrite,
    /// The file was written by a newer gilvt: reads work, writes are refused.
    ReadOnlyNewer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opened {
    Fresh,
    Existing,
    /// The file was unreadable; it was renamed to `moved_to` and a new board created.
    Recovered { moved_to: PathBuf },
}

pub struct Board {
    pub(crate) conn: Connection,
    access: Access,
}

/// `<state dir>/board.db`. Without a `HOME` the state dir is unknown; fall back to the temp dir rather than a
/// path relative to the caller's cwd.
pub fn default_path() -> PathBuf {
    gilvt_agent::default_state_dir().unwrap_or_else(|| std::env::temp_dir().join("gilvt-state")).join("board.db")
}

impl Board {
    pub fn open(path: &Path) -> Result<(Board, Opened), BoardError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let existed = path.metadata().map(|m| m.len() > 0).unwrap_or(false);
        match open_and_migrate(path) {
            Ok(board) => Ok((board, if existed { Opened::Existing } else { Opened::Fresh })),
            Err(OpenError::Corrupt) => {
                let moved_to = move_aside(path)?;
                let board = open_and_migrate(path).map_err(OpenError::into_board)?;
                Ok((board, Opened::Recovered { moved_to }))
            }
            Err(e) => Err(e.into_board()),
        }
    }

    /// For readers (the CLI, the viewer) that must not create the board: `None` when there is none yet.
    pub fn open_existing_read_only(path: &Path) -> Result<Option<Board>, BoardError> {
        if !path.is_file() {
            return Ok(None);
        }
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.busy_timeout(std::time::Duration::from_millis(2000))?;
        match stored_version(&conn)? {
            0 => Ok(None),
            v => Ok(Some(Board { conn, access: if v > SCHEMA_VERSION { Access::ReadOnlyNewer } else { Access::ReadWrite } })),
        }
    }

    /// For hooks that record what a session has seen: opens an existing board read-write (migrating an older one)
    /// but never creates the file. `None` when there is no board yet or it was written by a newer gilvt.
    pub fn open_existing_for_write(path: &Path) -> Result<Option<Board>, BoardError> {
        if !path.is_file() {
            return Ok(None);
        }
        let mut conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.busy_timeout(std::time::Duration::from_millis(500))?;
        conn.pragma_update(None, "foreign_keys", true)?;
        if stored_version(&conn)? == 0 {
            return Ok(None);
        }
        match migrate(&mut conn) {
            Ok(Access::ReadWrite) => Ok(Some(Board { conn, access: Access::ReadWrite })),
            Ok(Access::ReadOnlyNewer) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn access(&self) -> Access {
        self.access
    }

    /// Changes whenever another connection commits; the viewer polls it to know when to reload.
    pub fn data_version(&self) -> Result<i64, BoardError> {
        Ok(self.conn.query_row("PRAGMA data_version", [], |r| r.get(0))?)
    }
}

enum OpenError {
    Corrupt,
    Other(BoardError),
}

impl OpenError {
    fn into_board(self) -> BoardError {
        match self {
            OpenError::Corrupt => BoardError::Sql("看板文件已损坏".into()),
            OpenError::Other(e) => e,
        }
    }
}

impl From<rusqlite::Error> for OpenError {
    fn from(e: rusqlite::Error) -> Self {
        match e.sqlite_error_code() {
            Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => OpenError::Corrupt,
            _ => OpenError::Other(e.into()),
        }
    }
}

fn open_and_migrate(path: &Path) -> Result<Board, OpenError> {
    let mut conn = Connection::open(path)?;
    conn.busy_timeout(std::time::Duration::from_millis(2000))?;
    conn.pragma_update(None, "foreign_keys", true)?;
    // The first statement that reads the file is where a non-database surfaces.
    conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get::<_, String>(0))?;
    let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(OpenError::Corrupt);
    }
    let access = migrate(&mut conn)?;
    if access == Access::ReadOnlyNewer {
        conn.pragma_update(None, "query_only", true)?;
    }
    Ok(Board { conn, access })
}

/// 0 when the file has no board schema yet.
fn stored_version(conn: &Connection) -> Result<i64, rusqlite::Error> {
    let has_meta: i64 =
        conn.query_row("SELECT count(*) FROM sqlite_master WHERE type='table' AND name='meta'", [], |r| r.get(0))?;
    if has_meta == 0 {
        return Ok(0);
    }
    let v: Option<String> =
        conn.query_row("SELECT value FROM meta WHERE key='schema_version'", [], |r| r.get(0)).map(Some).or_else(
            |e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                e => Err(e),
            },
        )?;
    Ok(v.and_then(|s| s.parse().ok()).unwrap_or(0))
}

fn migrate(conn: &mut Connection) -> Result<Access, rusqlite::Error> {
    let version = stored_version(conn)?;
    if version > SCHEMA_VERSION {
        return Ok(Access::ReadOnlyNewer);
    }
    if version < SCHEMA_VERSION {
        // Take the write lock first and re-check: another process may have migrated since the read above.
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let v = stored_version(&tx)?;
        if v > SCHEMA_VERSION {
            return Ok(Access::ReadOnlyNewer);
        }
        if v < 1 {
            tx.execute_batch(V1)?;
        }
        if v < 2 {
            tx.execute_batch(V2)?;
            mark_renamed_projects(&tx)?;
        }
        if v < 3 {
            tx.execute_batch(V3)?;
        }
        tx.commit()?;
    }
    Ok(Access::ReadWrite)
}

pub(crate) const V1: &str = r#"
CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE projects (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    color TEXT,
    "order" INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE cards (
    id INTEGER PRIMARY KEY,
    project_id INTEGER NOT NULL REFERENCES projects(id),
    parent_id INTEGER REFERENCES cards(id),
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    status TEXT,
    notes TEXT NOT NULL DEFAULT '',
    "order" INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX cards_by_parent ON cards(project_id, parent_id, "order");
CREATE TABLE events (
    id INTEGER PRIMARY KEY,
    card_id INTEGER NOT NULL REFERENCES cards(id),
    at INTEGER NOT NULL,
    kind TEXT NOT NULL,
    text TEXT NOT NULL,
    agent TEXT,
    session_id TEXT
);
CREATE TABLE card_sessions (
    card_id INTEGER NOT NULL REFERENCES cards(id),
    agent TEXT NOT NULL,
    session_id TEXT NOT NULL,
    role TEXT NOT NULL,
    at INTEGER NOT NULL
);
CREATE INDEX card_sessions_by_session ON card_sessions(agent, session_id);
INSERT INTO meta(key, value) VALUES ('schema_version', '1');
"#;

const V2: &str = r#"
ALTER TABLE projects ADD COLUMN name_source TEXT NOT NULL DEFAULT 'dir';
ALTER TABLE cards ADD COLUMN unread INTEGER NOT NULL DEFAULT 0;
UPDATE meta SET value = '2' WHERE key = 'schema_version';
"#;

const V3: &str = r#"
CREATE TABLE note_seen (
    agent TEXT NOT NULL,
    session_id TEXT NOT NULL,
    card_id INTEGER NOT NULL,
    notes_hash TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (agent, session_id, card_id)
);
UPDATE meta SET value = '3' WHERE key = 'schema_version';
"#;

/// Projects whose name differs from their directory's were renamed by the user under v1.
fn mark_renamed_projects(tx: &rusqlite::Transaction) -> Result<(), rusqlite::Error> {
    let rows: Vec<(i64, String, String)> = {
        let mut stmt = tx.prepare("SELECT id, path, name FROM projects")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    for (id, path, name) in rows {
        let dir = Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
        if name != dir {
            tx.execute("UPDATE projects SET name_source = 'user' WHERE id = ?1", [id])?;
        }
    }
    Ok(())
}

/// `<path>.bad-<YYYYmmdd-HHMMSS>` (local time); the WAL/SHM sidecars of a dead file are removed.
fn move_aside(path: &Path) -> Result<PathBuf, BoardError> {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(format!(".bad-{}", local_stamp()));
    let moved_to = path.with_file_name(name);
    match std::fs::rename(path, &moved_to) {
        Ok(()) => {}
        // Another opener already moved the corrupt file aside; just reopen.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    for ext in ["-wal", "-shm"] {
        let mut side = path.as_os_str().to_os_string();
        side.push(ext);
        let _ = std::fs::remove_file(side);
    }
    Ok(moved_to)
}

fn local_stamp() -> String {
    crate::timefmt::local_compact(crate::timefmt::now_unix())
}
