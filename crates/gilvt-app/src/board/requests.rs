//! `Request::Board` (`gilvt board` writes): parsed, normalised to the caller's project, applied, and answered with
//! the same text the CLI prints when it writes the board itself (`applied_text`).

use std::path::Path;

use gilvt_board::{applied_text, resolve_project_dir, Applied, Board, BoardError, Op, SessionRef};
use gilvt_ipc::Response;
use gpui::App;

/// The op in `op_json`, with a relative `project_dir` replaced by the project `cwd` belongs to.
pub(crate) fn parse_op(op_json: serde_json::Value, cwd: &Path) -> Result<Op, BoardError> {
    let mut op: Op = serde_json::from_value(op_json).map_err(|e| BoardError::Invalid(e.to_string()))?;
    if let Op::Add { project_dir, .. } | Op::AddMany { project_dir, .. } = &mut op {
        if project_dir.is_relative() {
            *project_dir = resolve_project_dir(cwd);
        }
    }
    Ok(op)
}

fn error(e: BoardError) -> Response {
    Response::Tool { text: e.to_string(), is_error: true }
}

/// Applies one request to `board`; the applied result is returned so the caller can refresh its view.
pub(crate) fn answer(board: &mut Board, cwd: &Path, op_json: serde_json::Value, by: Option<&SessionRef>, now: i64) -> (Response, Option<Applied>) {
    let op = match parse_op(op_json, cwd) {
        Ok(op) => op,
        Err(e) => return (error(e), None),
    };
    match board.apply(&op, by, now) {
        Ok(applied) => (Response::Tool { text: applied_text(board, &op, &applied), is_error: false }, Some(applied)),
        Err(e) => (error(e), None),
    }
}

/// Answers a `gilvt board` write on the main thread, attributed to the agent session in `pane` if there is one.
pub fn handle_request(pane: Option<u64>, cwd: &Path, op_json: serde_json::Value, cx: &mut App) -> Response {
    let by = super::session_for_pane(pane, cx);
    let Some(board) = super::board_mut(cx) else { return error(super::not_open()) };
    let (response, applied) = answer(board, cwd, op_json, by.as_ref(), super::now());
    if applied.is_some() {
        super::refresh(cx);
    }
    response
}

#[cfg(test)]
#[path = "requests_tests.rs"]
mod tests;
