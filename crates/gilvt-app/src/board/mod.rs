//! The project board (spec 2026-12-14 §4.4, §5): one `BoardState` global holding the open board and its latest
//! snapshot, shared by the board UI and `gilvt board` writes arriving over IPC.

pub mod detail_model;
pub mod detail_view;
pub mod line_model;
pub mod pending;
#[cfg(test)]
mod pending_tests;
pub mod progress;
pub mod recap_model;
#[cfg(test)]
mod recap_model_tests;
pub mod requests;
pub mod v2_model;
#[cfg(test)]
mod v2_model_tests;
pub mod view;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use gilvt_board::{Access, Applied, Board, BoardError, CardId, Op, Opened, ProjectId, SessionRef, Snapshot};
use gpui::{div, prelude::*, px, App, Context, Entity, FocusHandle, Global, Pixels, Point, ScrollHandle, Subscription, Window};

use crate::sidebar::rename::RenameField;

use crate::agents::Agents;

/// How often other writers (the CLI without a running app, another gilvt) are noticed.
const POLL: Duration = Duration::from_secs(1);

pub struct BoardState {
    pub snapshot: Rc<Snapshot>,
    pub access: Access,
    pub notice: Option<String>,
    /// Bumped whenever `snapshot` changes, so views can tell they are stale.
    pub version: u64,
    board: Option<Board>,
    data_version: Option<i64>,
    /// `notes_pending` answers per (card, agent, session), dropped on every refresh (the detail panel asks each frame).
    notes_cache: RefCell<std::collections::HashMap<(CardId, String, String), bool>>,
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
            BoardState { snapshot: Rc::new(snapshot), access, notice: open_notice(&opened, access), version: 0, board: Some(board), data_version, notes_cache: RefCell::default() }
        }
        Err(e) => {
            eprintln!("gilvt: board: {e}");
            BoardState { snapshot: Rc::new(Snapshot { projects: Vec::new() }), access: Access::ReadWrite, notice: Some(e.to_string()), version: 0, board: None, data_version: None, notes_cache: RefCell::default() }
        }
    };
    cx.set_global(state);
    // A delete still in its undo window is written on quit.
    cx.on_app_quit(|cx| {
        for w in crate::workspace::workspaces(cx) {
            let _ = w.update(cx, |ws, _, cx| ws.board_commit_all_pending(cx));
        }
        async {}
    })
    .detach();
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
    state.notes_cache.borrow_mut().clear();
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

pub(crate) fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// The agent session running in `pane`, which board changes made from it are attributed to.
pub fn session_for_pane(pane: Option<u64>, cx: &App) -> Option<SessionRef> {
    let s = cx.try_global::<Agents>()?.registry().by_pane(pane?)?;
    Some(SessionRef { agent: s.agent().name().to_string(), session_id: s.session_id().to_string() })
}

/// Applies `op` (from the board UI), then refreshes the snapshot and redraws.
pub fn apply(op: Op, pane: Option<u64>, cx: &mut App) -> Result<Applied, BoardError> {
    let by = session_for_pane(pane, cx);
    let board = board_mut(cx).ok_or_else(not_open)?;
    let applied = board.apply(&op, by.as_ref(), now())?;
    refresh(cx);
    Ok(applied)
}

/// `board_store` of the debug state.
pub fn debug_store(cx: &App) -> crate::debug_state::BoardStoreDebug {
    let Some(s) = cx.try_global::<BoardState>() else { return crate::debug_state::BoardStoreDebug::default() };
    let cards = s.snapshot.projects.iter().map(|p| p.tasks.iter().map(|t| 1 + t.changes.len()).sum::<usize>() + p.loose.len()).sum();
    crate::debug_state::BoardStoreDebug {
        path: gilvt_board::default_path().display().to_string(),
        access: match s.access {
            Access::ReadWrite => "read_write",
            Access::ReadOnlyNewer => "read_only_newer",
        },
        notice: s.notice.clone(),
        cards,
    }
}

/// One card's detail, read from the open board (None when it is gone or the board is not open).
pub fn card_detail(id: CardId, cx: &App) -> Option<gilvt_board::CardDetail> {
    cx.try_global::<BoardState>()?.board.as_ref()?.card_detail(id).ok()
}

/// Card `id`'s notes changed since session `s` last saw them (false when the board is not open or read-only).
pub fn notes_pending(id: CardId, s: &SessionRef, cx: &App) -> bool {
    let Some(state) = cx.try_global::<BoardState>() else { return false };
    if state.access != Access::ReadWrite {
        return false;
    }
    let Some(board) = &state.board else { return false };
    let key = (id, s.agent.clone(), s.session_id.clone());
    if let Some(v) = state.notes_cache.borrow().get(&key) {
        return *v;
    }
    let v = board.notes_changed_for(&s.agent, &s.session_id).is_ok_and(|u| u.iter().any(|u| u.id == id));
    state.notes_cache.borrow_mut().insert(key, v);
    v
}

/// The text 「告诉正在做的 Agent」 sends for card `id` to session `s` (the hook's wording), None when there is
/// nothing new for it.
pub fn notes_update_for(id: CardId, s: &SessionRef, cx: &App) -> Option<String> {
    let board = cx.try_global::<BoardState>()?.board.as_ref()?;
    let updates: Vec<_> = board.notes_changed_for(&s.agent, &s.session_id).ok()?.into_iter().filter(|u| u.id == id).collect();
    (!updates.is_empty()).then(|| gilvt_board::notes_update_text(&updates))
}

/// Records that session `s` has seen card `id`'s current notes, then refreshes.
pub fn mark_notes_seen(id: CardId, s: &SessionRef, cx: &mut App) -> Result<(), BoardError> {
    let board = board_mut(cx).ok_or_else(not_open)?;
    board.mark_notes_seen(&s.agent, &s.session_id, &[id])?;
    refresh(cx);
    Ok(())
}

/// The 「◈ 看板」 tab's pane: keyboard focus, view state and the scroll positions of its lines. Drawn by the
/// `Workspace` (`view::render`).
/// A station detail read from the database: card id, the board `version` it was read at, the detail.
/// A done station's window (unix seconds from, to) and the commits `git log` found in it.
pub type RecapCommits = ((u64, u64), Vec<String>);

/// The cached commits for `window`, or None when they must be (re)fetched: none yet, or the station was reopened
/// and done again since (another window).
pub fn cached_commits(cached: Option<&RecapCommits>, window: (u64, u64)) -> Option<&[String]> {
    cached.filter(|c| c.0 == window).map(|c| &c.1[..])
}

pub type CachedDetail = (CardId, u64, Rc<gilvt_board::CardDetail>);

#[derive(Clone)]
pub struct BoardPane {
    pub focus: FocusHandle,
    pub ui: BoardUi,
    /// The map's vertical scroll.
    pub scroll: ScrollHandle,
    /// The map's content width as laid out in the last frame (px; 0 before the first): the task-card columns
    /// follow it (`v2_model::columns`).
    pub map_width: Rc<std::cell::Cell<f32>>,
    /// The inline field being typed in (add a station / task, rename), with its event subscription.
    pub field: Option<(Editing, Entity<RenameField>, Rc<Subscription>)>,
    /// The selected station's detail as last read, with the board `version` it was read at (so the panel
    /// reads the database once per change, not every frame).
    pub detail: Rc<RefCell<Option<CachedDetail>>>,
    /// The detail panel's vertical scroll.
    pub detail_scroll: ScrollHandle,
    /// The two inputs of the 「＋ 添加项目」 form while it is open (`ui.add_project`).
    pub add_fields: Option<AddProjectFields>,
    /// The project's commits in a done station's window (`git log`, run in the background once per station and
    /// window, unix seconds; empty while it runs, and for a project that is not a git repository).
    pub recap_commits: Rc<RefCell<std::collections::HashMap<CardId, RecapCommits>>>,
}

/// The inputs of the 「＋ 添加项目」 form, with their event subscriptions.
#[derive(Clone)]
pub struct AddProjectFields {
    pub dir: Entity<RenameField>,
    pub title: Entity<RenameField>,
    /// A submit is being resolved in the background (a second ⏎ waits for it).
    pub pending: Rc<std::cell::Cell<bool>>,
    pub _subs: Rc<Vec<Subscription>>,
}

impl BoardPane {
    pub fn new(filter: Option<ProjectId>, cx: &mut App) -> Self {
        BoardPane {
            focus: cx.focus_handle(),
            ui: BoardUi { filter: filter.map_or(v2_model::Filter::All, v2_model::Filter::Project), ..BoardUi::default() },
            scroll: ScrollHandle::new(),
            map_width: Rc::default(),
            field: None,
            detail: Rc::default(),
            detail_scroll: ScrollHandle::new(),
            add_fields: None,
            recap_commits: Rc::default(),
        }
    }

    /// The selected station's detail (cached per board version).
    pub fn selected_detail(&self, cx: &App) -> Option<Rc<gilvt_board::CardDetail>> {
        let id = self.ui.selected?;
        let version = cx.try_global::<BoardState>()?.version;
        let mut cache = self.detail.borrow_mut();
        if let Some((cid, v, d)) = cache.as_ref() {
            if *cid == id && *v == version {
                return Some(d.clone());
            }
        }
        let d = Rc::new(card_detail(id, cx)?);
        *cache = Some((id, version, d.clone()));
        Some(d)
    }

    /// The snapshot as the map draws it: with the pending delete (if any) already applied.
    pub fn visible_snapshot(&self, cx: &App) -> Rc<Snapshot> {
        let Some(state) = cx.try_global::<BoardState>() else { return Rc::new(Snapshot { projects: Vec::new() }) };
        match &self.ui.pending_delete {
            Some(p) => Rc::new(pending::hide(&state.snapshot, &p.op)),
            None => state.snapshot.clone(),
        }
    }
}

/// The tab's view state (kept in its pane; `filter`, `expanded_done` and `done_tasks_open` are saved with the layout).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoardUi {
    /// The chip that is on: 全部, a project, or 新完成（未读）.
    pub filter: v2_model::Filter,
    /// Set through [`BoardUi::select`] (it resets `recap_open`).
    pub selected: Option<CardId>,
    /// The selected station's recap prompts shown in full (the rest are clamped to two lines).
    pub recap_open: std::collections::HashSet<usize>,
    pub show_dropped: bool,
    /// The station being dragged over the map.
    pub drag: Option<DragState>,
    pub menu: Option<BoardMenu>,
    /// A delete being asked about: the confirm bar shows.
    pub confirm: Option<pending::Confirm>,
    /// The confirmed delete waiting out its undo window (hidden from the map, not yet written).
    pub pending_delete: Option<pending::PendingDelete>,
    /// The station under the pointer (its × shows).
    pub hover_station: Option<CardId>,
    /// The task card under the pointer (its 「删除」 shows).
    pub hover_task: Option<CardId>,
    /// The last edit the board refused (shown above the map until the next edit).
    pub error: Option<String>,
    /// The 「＋ 添加项目」 form, while it is open.
    pub add_project: Option<AddProjectForm>,
    /// Task cards whose done stations are expanded (the 未分组 card of project p is `v2_model::loose_key(p)`).
    pub expanded_done: HashSet<CardId>,
    /// Projects whose 「已完成的任务」 list is open.
    pub done_tasks_open: HashSet<ProjectId>,
}

impl BoardUi {
    /// Selects `id` (None: nothing); another station's recap starts with every prompt collapsed.
    pub fn select(&mut self, id: Option<CardId>) {
        if self.selected != id {
            self.recap_open.clear();
        }
        self.selected = id;
    }
}

impl BoardUi {
    /// After 「全部标为已读」 nothing is unread, so the 新完成（未读） filter would show an empty page: fall back to 全部.
    pub fn after_mark_all_read(&mut self) {
        if self.filter == v2_model::Filter::Unread {
            self.filter = v2_model::Filter::All;
        }
    }

    /// The part saved with the layout.
    pub fn snap(&self) -> crate::persist::snapshot::BoardUiSnap {
        let mut expanded_done: Vec<_> = self.expanded_done.iter().copied().collect();
        let mut done_tasks_open: Vec<_> = self.done_tasks_open.iter().copied().collect();
        expanded_done.sort_unstable();
        done_tasks_open.sort_unstable();
        let (filter_project, filter_unread) = match self.filter {
            v2_model::Filter::All => (None, false),
            v2_model::Filter::Project(p) => (Some(p), false),
            v2_model::Filter::Unread => (None, true),
        };
        crate::persist::snapshot::BoardUiSnap { expanded_done, done_tasks_open, filter_project, filter_unread }
    }

    pub fn restore(&mut self, snap: &crate::persist::snapshot::BoardUiSnap) {
        self.expanded_done = snap.expanded_done.iter().copied().collect();
        self.done_tasks_open = snap.done_tasks_open.iter().copied().collect();
        self.filter = match (snap.filter_unread, snap.filter_project) {
            (true, _) => v2_model::Filter::Unread,
            (false, Some(p)) => v2_model::Filter::Project(p),
            (false, None) => v2_model::Filter::All,
        };
    }
}

/// The 「＋ 添加项目」 form: the project directory and the first task's title as last filled in by the app (the
/// inputs hold what is typed), and the refusal of the last submit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AddProjectForm {
    pub dir: String,
    pub title: String,
    pub error: Option<String>,
}

/// Checks the form's directory and title: trimmed, `~` expanded to `home`, the directory absolute and existing.
/// Returns the canonical directory (not yet resolved to its git root) and the title.
pub fn validate_add_project(dir: &str, title: &str, home: &std::path::Path) -> Result<(std::path::PathBuf, String), String> {
    let dir = dir.trim();
    if dir.is_empty() {
        return Err(crate::i18n::text("请填写项目目录", "Enter the project directory").into());
    }
    let path = if dir == "~" {
        home.to_path_buf()
    } else if let Some(rest) = dir.strip_prefix("~/") {
        home.join(rest)
    } else {
        std::path::PathBuf::from(dir)
    };
    if !path.is_absolute() {
        return Err(crate::i18n::text("项目目录要写完整路径（以 / 或 ~ 开头）", "Use a full path for the project directory (starting with / or ~)").into());
    }
    if !path.exists() {
        return Err(match crate::i18n::current() {
            crate::i18n::Language::English => format!("The directory does not exist: {}", path.display()),
            _ => format!("目录不存在：{}", path.display()),
        });
    }
    if !path.is_dir() {
        return Err(match crate::i18n::current() {
            crate::i18n::Language::English => format!("Not a directory: {}", path.display()),
            _ => format!("不是目录：{}", path.display()),
        });
    }
    let title = title.trim();
    if title.is_empty() {
        return Err(crate::i18n::text("请填写第一个任务", "Enter the first task").into());
    }
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    Ok((path, title.to_string()))
}

/// What a station drags: its card and title (for the chip under the pointer).
#[derive(Clone, Debug, PartialEq)]
pub struct DragState {
    pub card: CardId,
    pub title: String,
}

impl Render for DragState {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = crate::theme::current(cx);
        let (ui, h) = (&theme.ui, crate::theme::hsla);
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(h(ui.accent))
            .bg(h(ui.raised))
            .text_color(h(ui.text))
            .text_size(px(12.))
            .whitespace_nowrap()
            .shadow_lg()
            .child(format!("#{} {}", self.card, self.title))
    }
}

/// The right-click menu: on a station, or on a project's heading.
#[derive(Clone, Debug, PartialEq)]
pub enum BoardMenu {
    Station { id: CardId, at: Point<Pixels> },
    Project { id: ProjectId, at: Point<Pixels> },
}

/// What the inline field does on ⏎.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Editing {
    /// 「＋ 加一站」 at the bottom of a task card: a new station on it.
    AddStation { project: ProjectId, task: Option<CardId> },
    /// 「＋ 新任务」 at the end of a project.
    AddTask { project: ProjectId },
    RenameCard(CardId),
    RenameProject(ProjectId),
    /// The detail panel's 「备注（Agent 可见）」 (saved on ⏎ and on blur; may be emptied).
    Notes(CardId),
}

impl Editing {
    /// The board operation for the typed `text` (None: nothing to do). `project_dir` resolves a project's path.
    pub fn op(&self, text: &str, project_dir: impl Fn(ProjectId) -> Option<std::path::PathBuf>) -> Option<Op> {
        let text = text.trim();
        if let Editing::Notes(id) = self {
            return Some(Op::SetNotes { id: *id, text: text.to_string() });
        }
        if text.is_empty() {
            return None;
        }
        let title = text.to_string();
        Some(match self {
            Editing::AddStation { project, task } => Op::Add { project_dir: project_dir(*project)?, title, parent: *task, task: false, note: None },
            Editing::AddTask { project } => Op::Add { project_dir: project_dir(*project)?, title, parent: None, task: true, note: None },
            Editing::RenameCard(id) => Op::Rename { id: *id, title },
            Editing::RenameProject(project) => Op::RenameProject { project: *project, name: title },
            Editing::Notes(_) => unreachable!("handled above"),
        })
    }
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

    #[test]
    fn editing_makes_the_op() {
        let dir = |p: ProjectId| (p == 1).then(|| PathBuf::from("/p1"));
        let add = Editing::AddStation { project: 1, task: Some(3) }.op(" 写测试 ", dir).unwrap();
        assert_eq!(add, Op::Add { project_dir: "/p1".into(), title: "写测试".into(), parent: Some(3), task: false, note: None });
        let task = Editing::AddTask { project: 1 }.op("新任务", dir).unwrap();
        assert!(matches!(task, Op::Add { parent: None, task: true, .. }));
        assert_eq!(Editing::RenameCard(4).op("x", dir), Some(Op::Rename { id: 4, title: "x".into() }));
        assert_eq!(Editing::RenameProject(1).op("名", dir), Some(Op::RenameProject { project: 1, name: "名".into() }));
        assert_eq!(Editing::RenameCard(4).op("  ", dir), None, "empty: nothing");
        assert_eq!(Editing::AddTask { project: 9 }.op("x", dir), None, "the project is gone");
        assert_eq!(Editing::Notes(4).op(" 定了 ", dir), Some(Op::SetNotes { id: 4, text: "定了".into() }));
        assert_eq!(Editing::Notes(4).op("", dir), Some(Op::SetNotes { id: 4, text: String::new() }), "notes may be emptied");
    }

    #[test]
    fn filter_round_trips_through_the_layout() {
        use v2_model::Filter;
        for f in [Filter::All, Filter::Project(7), Filter::Unread] {
            let mut ui = BoardUi { filter: f, ..BoardUi::default() };
            ui.expanded_done.insert(3);
            ui.done_tasks_open.insert(2);
            let json = serde_json::to_string(&ui.snap()).unwrap();
            let back: crate::persist::snapshot::BoardUiSnap = serde_json::from_str(&json).unwrap();
            let mut restored = BoardUi::default();
            restored.restore(&back);
            assert_eq!(restored.filter, f);
            assert_eq!(restored.expanded_done, ui.expanded_done);
            assert_eq!(restored.done_tasks_open, ui.done_tasks_open);
        }
        // A layout saved before the filter was kept restores 全部.
        let old: crate::persist::snapshot::BoardUiSnap = serde_json::from_str(r#"{"expanded_done":[1],"done_tasks_open":[]}"#).unwrap();
        let mut restored = BoardUi { filter: Filter::Unread, ..BoardUi::default() };
        restored.restore(&old);
        assert_eq!(restored.filter, Filter::All);
    }

    #[test]
    fn mark_all_read_leaves_the_unread_filter() {
        use v2_model::Filter;
        let mut ui = BoardUi { filter: Filter::Unread, ..BoardUi::default() };
        ui.after_mark_all_read();
        assert_eq!(ui.filter, Filter::All);
        let mut ui = BoardUi { filter: Filter::Project(3), ..BoardUi::default() };
        ui.after_mark_all_read();
        assert_eq!(ui.filter, Filter::Project(3), "a project filter stays");
    }

    #[test]
    fn add_project_is_validated() {
        let tmp = std::env::temp_dir().join(format!("gilvt-add-project-{}", std::process::id()));
        let home = tmp.join("home");
        std::fs::create_dir_all(home.join("x")).unwrap();
        std::fs::write(tmp.join("file"), "").unwrap();
        let canon = |p: &std::path::Path| p.canonicalize().unwrap();

        assert_eq!(validate_add_project("~/x", " 第一件事 ", &home), Ok((canon(&home.join("x")), "第一件事".to_string())), "~ expands to home");
        assert_eq!(validate_add_project("~", "t", &home), Ok((canon(&home), "t".to_string())));
        let padded = format!("  {}  ", tmp.display());
        assert_eq!(validate_add_project(&padded, "t", &home), Ok((canon(&tmp), "t".to_string())), "trimmed");
        assert!(validate_add_project("rel/dir", "t", &home).is_err(), "relative paths are refused");
        assert!(validate_add_project("", "t", &home).is_err(), "empty dir");
        let gone = validate_add_project(&tmp.join("nope").display().to_string(), "t", &home).unwrap_err();
        assert!(gone.contains("不存在") || gone.contains("does not exist"), "{gone}");
        assert!(validate_add_project(&tmp.join("file").display().to_string(), "t", &home).is_err(), "a file is not a directory");
        assert!(validate_add_project(&tmp.display().to_string(), "   ", &home).is_err(), "empty title");
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
