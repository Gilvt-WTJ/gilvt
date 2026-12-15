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
    let (project, is_git) = gilvt_board::project_of(Path::new(cwd));
    // The hint for a project that is not on the board yet: what it would be named on creation.
    let off_board = || {
        let name = gilvt_board::readme_name(&project)
            .or_else(|| project.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| project.display().to_string());
        format!("{}\n{}", gilvt_board::onboarding_hint(&project), gilvt_board::naming_hint(&name))
    };
    let mut seen: Vec<gilvt_board::CardId> = Vec::new();
    let text = match gilvt_board::Board::open_existing_read_only(board_path) {
        // A broken database: stay silent.
        Err(_) => return None,
        Ok(Some(board)) => {
            if board.access() == gilvt_board::Access::ReadOnlyNewer {
                return None;
            }
            let snap = board.snapshot().ok()?;
            let on_board = snap.projects.iter().find(|p| p.path == project);
            let naming = on_board
                .filter(|p| matches!(p.name_source, gilvt_board::NameSource::Readme | gilvt_board::NameSource::Dir))
                .map(|p| gilvt_board::naming_hint(&p.name));
            let summary = gilvt_board::summary_with_seen(&snap, &project, MAX_LINES).map(|(text, full)| {
                seen = full;
                text
            });
            match summary {
                Some(summary) => match naming {
                    Some(n) => format!("{summary}\n{n}"),
                    None => summary,
                },
                None if is_git && on_board.is_none() => off_board(),
                None if is_git => match naming {
                    Some(n) => format!("{}\n{n}", gilvt_board::onboarding_hint(&project)),
                    None => gilvt_board::onboarding_hint(&project),
                },
                None => return None,
            }
        }
        Ok(None) if is_git => off_board(),
        Ok(None) => return None,
    };
    // The doing cards whose notes the summary showed in full: this session has seen them.
    if let (false, Some(session)) = (seen.is_empty(), session_of(payload)) {
        mark_seen(board_path, agent, session, &seen);
    }
    serde_json::to_string(&json!({"hookSpecificOutput": {"hookEventName": "SessionStart", "additionalContext": text}})).ok()
}

/// The JSON line to print for a UserPromptSubmit hook: the notes of this session's open cards that changed since
/// it last saw them, or `None`. Same output shape for Claude Code and Codex (Codex's
/// `user-prompt-submit.command.output`, see `tests/fixtures/codex-user-prompt-submit-output.json`). Never creates
/// the board; what it reports is marked seen, so the next prompt does not repeat it.
pub fn prompt_output(agent: &str, payload: &Value, cfg: &HookConfig, board_path: &Path, inject: bool) -> Option<String> {
    if !inject || cfg.remote || !matches!(agent, "claude" | "codex") {
        return None;
    }
    let session = session_of(payload)?;
    let mut board = gilvt_board::Board::open_existing_for_write(board_path).ok()??;
    let updates = board.notes_changed_for(agent, session).ok()?;
    if updates.is_empty() {
        return None;
    }
    let text = gilvt_board::notes_update_text(&updates);
    let ids: Vec<_> = updates.iter().map(|u| u.id).collect();
    let _ = board.mark_notes_seen(agent, session, &ids);
    serde_json::to_string(&json!({"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": text}})).ok()
}

fn session_of(payload: &Value) -> Option<&str> {
    payload.get("session_id").and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// Best effort: an existing board only, errors ignored.
fn mark_seen(board_path: &Path, agent: &str, session: &str, cards: &[gilvt_board::CardId]) {
    if let Ok(Some(mut board)) = gilvt_board::Board::open_existing_for_write(board_path) {
        let _ = board.mark_notes_seen(agent, session, cards);
    }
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

    fn git_init(dir: &Path) {
        let ok = std::process::Command::new("git").arg("-C").arg(dir).args(["init", "-q"]).status().unwrap().success();
        assert!(ok);
    }

    fn context_of(out: &str) -> String {
        let v: Value = serde_json::from_str(out).unwrap();
        v["hookSpecificOutput"]["additionalContext"].as_str().unwrap().to_string()
    }

    #[test]
    fn hint_in_git_repo_without_db() {
        let d = tempfile::tempdir().unwrap();
        let repo = d.path().join("myrepo");
        std::fs::create_dir(&repo).unwrap();
        git_init(&repo);
        let db = d.path().join("none/board.db");
        let out = context_output("claude", &payload("startup", &repo), &cfg(false), &db, true).unwrap();
        assert!(!out.contains('\n'), "one line");
        let text = context_of(&out);
        assert!(text.starts_with("[gilvt 项目看板 · myrepo] 这个项目在看板上还没有未完成的事项。"), "{text}");
        assert!(text.contains("gilvt board add --task"));
        assert!(!db.exists() && !db.parent().unwrap().exists());
    }

    #[test]
    fn hint_when_project_off_board_or_all_done() {
        let (d, project, db) = fixture(1);
        let other = d.path().join("other");
        std::fs::create_dir(&other).unwrap();
        git_init(&other);
        let text = context_of(&context_output("claude", &payload("startup", &other), &cfg(false), &db, true).unwrap());
        assert!(text.contains("还没有未完成的事项"), "{text}");
        // All cards of the project done.
        git_init(&project);
        let (mut board, _) = Board::open(&db).unwrap();
        board.apply(&Op::SetStatus { id: 1, status: gilvt_board::Status::Done, note: None, by_user: false }, None, 2).unwrap();
        drop(board);
        let text = context_of(&context_output("claude", &payload("startup", &project), &cfg(false), &db, true).unwrap());
        assert!(text.contains("还没有未完成的事项"), "{text}");
    }

    #[test]
    fn summary_not_hint_when_open_cards() {
        let (_d, project, db) = fixture(2);
        git_init(&project);
        let text = context_of(&context_output("claude", &payload("startup", &project), &cfg(false), &db, true).unwrap());
        assert!(text.starts_with("[gilvt 项目看板 · "), "{text}");
        assert!(!text.contains("还没有未完成的事项"), "{text}");
    }

    #[test]
    fn no_hint_outside_git() {
        let (d, project, db) = fixture(0);
        assert_eq!(context_output("claude", &payload("startup", &project), &cfg(false), &db, true), None);
        assert_eq!(context_output("claude", &payload("startup", &project), &cfg(false), &d.path().join("none/board.db"), true), None);
    }

    #[test]
    fn garbage_db_is_silent_even_in_git() {
        let d = tempfile::tempdir().unwrap();
        git_init(d.path());
        let junk = d.path().join("junk.db");
        std::fs::write(&junk, b"not sqlite at all").unwrap();
        assert_eq!(context_output("claude", &payload("startup", d.path()), &cfg(false), &junk, true), None);
    }

    #[test]
    fn hint_is_fast() {
        let d = tempfile::tempdir().unwrap();
        git_init(d.path());
        let db = d.path().join("none/board.db");
        let p = payload("startup", d.path());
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
    fn naming_hint_by_source() {
        // fixture projects are created with the directory name as source.
        let (_d, project, db) = fixture(1);
        let text = context_of(&context_output("claude", &payload("startup", &project), &cfg(false), &db, true).unwrap());
        assert!(text.starts_with("[gilvt 项目看板 · "), "{text}");
        assert!(text.ends_with("给它起一个让人一眼看懂的名字。"), "{text}");
        assert!(text.contains("gilvt board name"), "{text}");
        assert!(text.contains("这个项目在看板上的名字还是「proj」"), "{text}");
        // Once named by an agent or the user: no hint.
        for by_user in [false, true] {
            let (mut board, _) = Board::open(&db).unwrap();
            let op = if by_user {
                Op::RenameProject { project: 1, name: "Named".into() }
            } else {
                Op::NameProject { project_dir: project.clone(), name: "Named".into() }
            };
            board.apply(&op, None, 3).unwrap();
            drop(board);
            let text = context_of(&context_output("claude", &payload("startup", &project), &cfg(false), &db, true).unwrap());
            assert!(!text.contains("gilvt board name"), "{text}");
        }
    }

    #[test]
    fn naming_hint_on_onboarding_paths() {
        let d = tempfile::tempdir().unwrap();
        let repo = d.path().join("myrepo");
        std::fs::create_dir(&repo).unwrap();
        git_init(&repo);
        std::fs::write(repo.join("README.md"), "# Cool Tool\n").unwrap();
        let db = d.path().join("none/board.db");
        let text = context_of(&context_output("claude", &payload("startup", &repo), &cfg(false), &db, true).unwrap());
        assert!(text.contains("还没有未完成的事项") && text.contains("名字还是「Cool Tool」") && text.contains("gilvt board name"), "{text}");
        // Not a git repo: still silent.
        let plain = d.path().join("plain");
        std::fs::create_dir(&plain).unwrap();
        assert_eq!(context_output("claude", &payload("startup", &plain), &cfg(false), &db, true), None);
    }

    #[test]
    fn inject_context_setting() {
        assert!(inject_enabled_in(""));
        assert!(inject_enabled_in("[board]\ninject_context = true\n"));
        assert!(!inject_enabled_in("[board]\ninject_context = false\n"));
        assert!(inject_enabled_in("[board]\ninject_context = \"no\"\n"));
        assert!(inject_enabled_in("syntax error ["));
    }

    fn started(db: &Path, agent: &str, session: &str, notes: &str) {
        let (mut board, _) = Board::open(db).unwrap();
        let by = gilvt_board::SessionRef { agent: agent.into(), session_id: session.into() };
        board.apply(&Op::SetStatus { id: 1, status: gilvt_board::Status::Doing, note: None, by_user: false }, Some(&by), 5).unwrap();
        board.apply(&Op::SetNotes { id: 1, text: notes.into() }, None, 6).unwrap();
    }

    fn prompt(session: &str) -> Value {
        json!({"session_id": session, "prompt": "继续", "cwd": "/"})
    }

    #[test]
    fn prompt_injects_changed_notes_once() {
        for agent in ["claude", "codex"] {
            let (_d, _project, db) = fixture(1);
            started(&db, agent, "s", "用 sqlite");
            let out = prompt_output(agent, &prompt("s"), &cfg(false), &db, true).unwrap_or_else(|| panic!("{agent}"));
            assert!(!out.contains('\n'), "one line");
            let v: Value = serde_json::from_str(&out).unwrap();
            assert_eq!(v["hookSpecificOutput"]["hookEventName"], "UserPromptSubmit");
            assert_eq!(
                v["hookSpecificOutput"]["additionalContext"],
                "[gilvt 项目看板] 用户更新了你正在做的站的备注：\n#1 card 0\n  用 sqlite"
            );
            // Seen now: the next prompt says nothing.
            assert_eq!(prompt_output(agent, &prompt("s"), &cfg(false), &db, true), None);
            // Other sessions and agents are not affected.
            assert_eq!(prompt_output(agent, &prompt("other"), &cfg(false), &db, true), None);
        }
    }

    #[test]
    fn prompt_output_matches_codex_schema() {
        let (_d, _project, db) = fixture(1);
        started(&db, "codex", "s", "x");
        let out: Value = serde_json::from_str(&prompt_output("codex", &prompt("s"), &cfg(false), &db, true).unwrap()).unwrap();
        let fixture: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/codex-user-prompt-submit-output.json")).unwrap();
        let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!(keys(&out["hookSpecificOutput"]), keys(&fixture["hookSpecificOutput"]));
        assert_eq!(out["hookSpecificOutput"]["hookEventName"], fixture["hookSpecificOutput"]["hookEventName"]);
        assert_eq!(keys(&out), ["hookSpecificOutput"]);
    }

    #[test]
    fn prompt_silent_without_changes_or_board() {
        let (d, _project, db) = fixture(1);
        // Linked, no notes.
        started(&db, "claude", "s", "");
        assert_eq!(prompt_output("claude", &prompt("s"), &cfg(false), &db, true), None);
        // No session id, other agents, switched off, remote.
        started(&db, "claude", "s", "n");
        assert_eq!(prompt_output("claude", &json!({"prompt": "x"}), &cfg(false), &db, true), None);
        assert_eq!(prompt_output("gemini", &prompt("s"), &cfg(false), &db, true), None);
        assert_eq!(prompt_output("claude", &prompt("s"), &cfg(false), &db, false), None);
        assert_eq!(prompt_output("claude", &prompt("s"), &cfg(true), &db, true), None);
        // No database: nothing printed, nothing created.
        let missing = d.path().join("none/board.db");
        assert_eq!(prompt_output("claude", &prompt("s"), &cfg(false), &missing, true), None);
        assert!(!missing.exists() && !missing.parent().unwrap().exists());
        // Garbage and newer boards: silent and untouched.
        let junk = d.path().join("junk.db");
        std::fs::write(&junk, b"not sqlite at all").unwrap();
        assert_eq!(prompt_output("claude", &prompt("s"), &cfg(false), &junk, true), None);
        assert_eq!(std::fs::read(&junk).unwrap(), b"not sqlite at all");
        rusqlite::Connection::open(&db).unwrap().execute("UPDATE meta SET value='999' WHERE key='schema_version'", []).unwrap();
        assert_eq!(prompt_output("claude", &prompt("s"), &cfg(false), &db, true), None);
    }

    #[test]
    fn session_start_shows_doing_notes_and_marks_seen() {
        let (_d, project, db) = fixture(1);
        started(&db, "claude", "s", "第一行\n第二行");
        let p = json!({"session_id": "s", "source": "compact", "cwd": project});
        let text = context_of(&context_output("claude", &p, &cfg(false), &db, true).unwrap());
        assert!(text.contains("#1 card 0\n      第一行\n      第二行"), "{text}");
        assert_eq!(prompt_output("claude", &prompt("s"), &cfg(false), &db, true), None);
    }

    #[test]
    fn session_start_leaves_clipped_notes_unseen() {
        let (_d, project, db) = fixture(1);
        started(&db, "claude", "s", "1\n2\n3\n4\n5\n6");
        let p = json!({"session_id": "s", "source": "startup", "cwd": project});
        let text = context_of(&context_output("claude", &p, &cfg(false), &db, true).unwrap());
        assert!(text.contains("      5") && !text.contains("      6"), "{text}");
        // Six lines, five shown: the next prompt still delivers the whole note.
        let out = prompt_output("claude", &prompt("s"), &cfg(false), &db, true).unwrap();
        assert!(context_of(&out).contains("  6"), "{out}");
    }
}
