//! The project board (spec 2026-12-14 §4.4, §5): one `BoardState` global holding the open board and its latest
//! snapshot, shared by the board UI and `gilvt board` writes arriving over IPC.

pub mod requests;

use std::rc::Rc;
use std::time::Duration;

use gilvt_board::{Access, Applied, Board, BoardError, Op, Opened, SessionRef, Snapshot};
use gpui::{App, Global};

use crate::agents::Agents;

/// How often other writers (the CLI without a running app, another gilvt) are noticed.
const POLL: Duration = Duration::from_secs(1);

// `access`, `notice` and `apply` are read by the board UI (later tasks).
#[allow(dead_code)]
pub struct BoardState {
    pub snapshot: Rc<Snapshot>,
    pub access: Access,
    pub notice: Option<String>,
    /// Bumped whenever `snapshot` changes, so views can tell they are stale.
    pub version: u64,
    board: Option<Board>,
    data_version: Option<i64>,
}

impl Global for BoardState {}

/// The notice shown for how the board was opened (None when there is nothing to say).
pub(crate) fn open_notice(opened: &Opened, access: Access) -> Option<String> {
    if let Opened::Recovered { moved_to } = opened {
        let name = moved_to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| moved_to.display().to_string());
        return Some(format!("看板数据损坏，已移到 {name}，新建了空看板"));
    }
    (access == Access::ReadOnlyNewer).then(|| BoardError::NewerVersion.to_string())
}

pub fn init(cx: &mut App) {
    let state = match Board::open(&gilvt_board::default_path()) {
        Ok((board, opened)) => {
            let access = board.access();
            let snapshot = board.snapshot().unwrap_or_else(|e| {
                eprintln!("gilvt: board: {e}");
                Snapshot { projects: Vec::new() }
            });
            let data_version = board.data_version().ok();
            BoardState { snapshot: Rc::new(snapshot), access, notice: open_notice(&opened, access), version: 0, board: Some(board), data_version }
        }
        Err(e) => {
            eprintln!("gilvt: board: {e}");
            BoardState { snapshot: Rc::new(Snapshot { projects: Vec::new() }), access: Access::ReadWrite, notice: Some(e.to_string()), version: 0, board: None, data_version: None }
        }
    };
    cx.set_global(state);
    cx.spawn(async move |cx| loop {
        cx.background_executor().timer(POLL).await;
        if cx.update(poll).is_err() {
            break;
        }
    })
    .detach();
}

/// Rereads the snapshot when someone else committed since the last look.
fn poll(cx: &mut App) {
    let state = cx.global::<BoardState>();
    let Some(now) = state.board.as_ref().and_then(|b| b.data_version().ok()) else { return };
    if state.data_version != Some(now) {
        refresh(cx);
    }
}

/// Rereads the snapshot, bumps `version` and redraws every window.
fn refresh(cx: &mut App) {
    let state = cx.global_mut::<BoardState>();
    let Some(board) = &state.board else { return };
    state.data_version = board.data_version().ok();
    match board.snapshot() {
        Ok(s) => {
            state.snapshot = Rc::new(s);
            state.version += 1;
        }
        Err(e) => eprintln!("gilvt: board: {e}"),
    }
    cx.refresh_windows();
}

fn board_mut(cx: &mut App) -> Option<&mut Board> {
    if !cx.has_global::<BoardState>() {
        return None;
    }
    cx.global_mut::<BoardState>().board.as_mut()
}

fn not_open() -> BoardError {
    BoardError::Io("看板未打开".into())
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// The agent session running in `pane`, which board changes made from it are attributed to.
pub fn session_for_pane(pane: Option<u64>, cx: &App) -> Option<SessionRef> {
    let s = cx.try_global::<Agents>()?.registry().by_pane(pane?)?;
    Some(SessionRef { agent: s.agent().name().to_string(), session_id: s.session_id().to_string() })
}

#[allow(dead_code)]
/// Applies `op` (from the board UI), then refreshes the snapshot and redraws.
pub fn apply(op: Op, pane: Option<u64>, cx: &mut App) -> Result<Applied, BoardError> {
    let by = session_for_pane(pane, cx);
    let board = board_mut(cx).ok_or_else(not_open)?;
    let applied = board.apply(&op, by.as_ref(), now())?;
    refresh(cx);
    Ok(applied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn notices() {
        let moved = Opened::Recovered { moved_to: PathBuf::from("/s/board.db.corrupt-1") };
        assert_eq!(open_notice(&moved, Access::ReadWrite).as_deref(), Some("看板数据损坏，已移到 board.db.corrupt-1，新建了空看板"));
        assert_eq!(open_notice(&Opened::Existing, Access::ReadOnlyNewer).as_deref(), Some("看板由更新版本的 gilvt 写入"));
        assert_eq!(open_notice(&Opened::Fresh, Access::ReadWrite), None);
    }
}
