//! The project board's SessionStart reminder (spec §6): after `gilvt hook <agent> SessionStart` has forwarded the
//! payload, the hook prints one `hookSpecificOutput` JSON line and the agent adds its `additionalContext` to
//! the session. Read-only and best effort: any problem means no output.
//!
//! Both agents accept it: Claude Code, and Codex (its `session-start.command.output` schema, see
//! `tests/fixtures/codex-session-start-output.json`).

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::HookConfig;

/// Summary size limit, header and overflow line included.
const MAX_LINES: usize = 15;

/// The JSON line to print for a SessionStart hook, or `None` (print nothing).
pub fn context_output(agent: &str, payload: &Value, cfg: &HookConfig, board_path: &Path, inject: bool) -> Option<String> {
    if !inject || cfg.remote || !matches!(agent, "claude" | "codex") {
        return None;
    }
    // `clear` starts a deliberately blank conversation; everything else (startup, resume, compact) wants it.
    if !matches!(payload.get("source").and_then(Value::as_str), Some("startup" | "resume" | "compact")) {
        return None;
    }
    let cwd = payload.get("cwd").and_then(Value::as_str).filter(|c| !c.is_empty())?;
    let board = gilvt_board::Board::open_existing_read_only(board_path).ok()??;
    if board.access() == gilvt_board::Access::ReadOnlyNewer {
        return None;
    }
    let project = gilvt_board::resolve_project_dir(Path::new(cwd));
    let summary = gilvt_board::summary(&board.snapshot().ok()?, &project, MAX_LINES)?;
    serde_json::to_string(&json!({"hookSpecificOutput": {"hookEventName": "SessionStart", "additionalContext": summary}})).ok()
}

/// `[board] inject_context` of the user's `config.toml`; true when unset or unreadable.
pub fn inject_enabled() -> bool {
    let Some(path) = config_path() else { return true };
    let Ok(text) = std::fs::read_to_string(path) else { return true };
    inject_enabled_in(&text)
}

fn inject_enabled_in(text: &str) -> bool {
    text.parse::<toml::Table>()
        .ok()
        .and_then(|t| t.get("board")?.get("inject_context")?.as_bool())
        .unwrap_or(true)
}

/// Same place as the app: `$XDG_CONFIG_HOME` or `~/.config`, then `gilvt/config.toml`.
fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| {
        std::env::var_os("HOME").filter(|v| !v.is_empty()).map(|h| PathBuf::from(h).join(".config"))
    })?;
    Some(base.join("gilvt/config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gilvt_board::{Board, Op};

    fn cfg(remote: bool) -> HookConfig {
        HookConfig { gilvt: "/x/gilvt".into(), state_dir: None, lease: false, remote }
    }

    /// A board with `n` open loose cards in a fresh project dir.
    fn fixture(n: usize) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("proj");
        std::fs::create_dir(&project).unwrap();
        let project = project.canonicalize().unwrap();
        let db = dir.path().join("board.db");
        let (mut board, _) = Board::open(&db).unwrap();
        for i in 0..n {
            board.apply(&Op::Add { project_dir: project.clone(), title: format!("card {i}"), parent: None, task: false, note: None }, None, 1).unwrap();
        }
        (dir, project, db)
    }

    fn payload(source: &str, cwd: &Path) -> Value {
        json!({"session_id": "s", "source": source, "cwd": cwd})
    }

    #[test]
    fn injects_for_startup_resume_compact() {
        let (_d, project, db) = fixture(2);
        for source in ["startup", "resume", "compact"] {
            let out = context_output("claude", &payload(source, &project), &cfg(false), &db, true).unwrap_or_else(|| panic!("{source}"));
            assert!(!out.contains('\n'), "one line");
            let v: Value = serde_json::from_str(&out).unwrap();
            assert_eq!(v["hookSpecificOutput"]["hookEventName"], "SessionStart");
            assert!(v["hookSpecificOutput"]["additionalContext"].as_str().unwrap().starts_with("[gilvt 项目看板 · "), "{out}");
        }
        assert!(context_output("codex", &payload("startup", &project), &cfg(false), &db, true).is_some());
    }

    #[test]
    fn skips_clear_source() {
        let (_d, project, db) = fixture(1);
        assert_eq!(context_output("claude", &payload("clear", &project), &cfg(false), &db, true), None);
        assert_eq!(context_output("claude", &json!({"cwd": project}), &cfg(false), &db, true), None);
    }

    #[test]
    fn hook_without_board_prints_nothing_and_creates_nothing() {
        let (d, project, db) = fixture(1);
        let p = payload("startup", &project);
        // No database yet.
        let missing = d.path().join("none/board.db");
        assert_eq!(context_output("claude", &p, &cfg(false), &missing, true), None);
        assert!(!missing.exists() && !missing.parent().unwrap().exists());
        // The project is not on the board.
        let other = d.path().join("other");
        std::fs::create_dir(&other).unwrap();
        assert_eq!(context_output("claude", &payload("startup", &other), &cfg(false), &db, true), None);
        // Switched off, and an ssh host.
        assert_eq!(context_output("claude", &p, &cfg(false), &db, false), None);
        assert_eq!(context_output("claude", &p, &cfg(true), &db, true), None);
        // A board written by a newer gilvt.
        rusqlite::Connection::open(&db).unwrap().execute("UPDATE meta SET value='999' WHERE key='schema_version'", []).unwrap();
        assert_eq!(context_output("claude", &p, &cfg(false), &db, true), None);
        // Garbage file.
        let junk = d.path().join("junk.db");
        std::fs::write(&junk, b"not sqlite at all").unwrap();
        assert_eq!(context_output("claude", &p, &cfg(false), &junk, true), None);
        assert_eq!(std::fs::read(&junk).unwrap(), b"not sqlite at all");
    }

    #[test]
    fn summary_is_fast() {
        let (_d, project, db) = fixture(500);
        let p = payload("startup", &project);
        assert!(context_output("claude", &p, &cfg(false), &db, true).is_some());
        // Best of 5, so a busy machine (parallel test runs) does not make it flaky; debug builds get a looser bound.
        let took = (0..5)
            .map(|_| {
                let t = std::time::Instant::now();
                assert!(context_output("claude", &p, &cfg(false), &db, true).is_some());
                t.elapsed()
            })
            .min()
            .unwrap();
        let bound = std::time::Duration::from_millis(if cfg!(debug_assertions) { 250 } else { 50 });
        assert!(took < bound, "{took:?}");
    }

    #[test]
    fn inject_context_setting() {
        assert!(inject_enabled_in(""));
        assert!(inject_enabled_in("[board]\ninject_context = true\n"));
        assert!(!inject_enabled_in("[board]\ninject_context = false\n"));
        assert!(inject_enabled_in("[board]\ninject_context = \"no\"\n"));
        assert!(inject_enabled_in("syntax error ["));
    }
}
