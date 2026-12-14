use crate::types::BoardError;
use rusqlite::{Connection, ErrorCode, OpenFlags};
use std::path::{Path, PathBuf};

const SCHEMA_VERSION: i64 = 1;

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
    #[allow(dead_code)] // used by the operations added on top of this crate's foundation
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
    if version < 1 {
        // Take the write lock first and re-check: another process may have created the schema since the read above.
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if stored_version(&tx)? > SCHEMA_VERSION {
            return Ok(Access::ReadOnlyNewer);
        }
        if stored_version(&tx)? < 1 {
            tx.execute_batch(V1)?;
        }
        tx.commit()?;
    }
    Ok(Access::ReadWrite)
}

const V1: &str = r#"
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
    // SAFETY: `time` and `localtime_r` only write to the locals passed; tm is zero-initialised plain data.
    let tm = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        tm
    };
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}
