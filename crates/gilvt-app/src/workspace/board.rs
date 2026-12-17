//! The 「◈ 看板」 tab (spec §7.1): opening it (⌘⇧B, one across all windows) and the edits made on its line map.

use std::rc::Rc;

use gilvt_board::{resolve_project_dir, CardId, Op, ProjectId, SessionRef, Status};
use gpui::{App, AppContext as _, Context, Focusable as _, PathPromptOptions, Pixels, Point, Window};

use super::{PaneView, Tab, Workspace};
use crate::agents::Agents;
use crate::board::detail_model::{self, Detail, DetailBody, LiveSession};
use crate::board::recap_model::{RecapFile, RecapOutput};
use crate::inspector::artifacts_model::{self as am, ArtCard};
use crate::board::line_model::AgentDot;
use crate::board::pending::{Confirm, DeleteChoice, PendingDelete};
use crate::board::{AddProjectFields, AddProjectForm, BoardMenu, BoardPane, BoardState, BoardUi, DragState, Editing};
use crate::pane_tree::{next_pane_id, PaneId, PaneTree};
use crate::sidebar::rename::{RenameEvent, RenameField};

/// Longest path the 「＋ 添加项目」 directory input keeps (macOS PATH_MAX).
const PATH_MAX_CHARS: usize = 1024;
/// Longest text a wrapping board field (new task / station, notes) keeps.
const WRAP_MAX_CHARS: usize = 4000;

impl Workspace {
    /// This window's board pane.
    pub(crate) fn board_pane(&self) -> Option<PaneId> {
        self.panes.iter().find_map(|(id, p)| matches!(p, PaneView::Board(_)).then_some(*id))
    }

    /// The active tab is the board tab (the sidebar's 「项目看板」 entry is highlighted).
    pub(crate) fn board_tab_active(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|t| t.tree.panes().iter().all(|p| matches!(self.panes.get(p), Some(PaneView::Board(_)))))
    }

    pub(crate) fn board_ui_mut(&mut self, pane: PaneId) -> Option<&mut BoardUi> {
        match self.panes.get_mut(&pane)? {
            PaneView::Board(b) => Some(&mut b.ui),
            _ => None,
        }
    }

    /// ⌘⇧B: goes to the board wherever it is (activating its window), else opens it in a new leftmost tab here,
    /// filtered to the project of the focused pane (全部 when that directory is not on the board).
    pub fn open_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = self.board_pane() {
            window.activate_window();
            self.focus_pane(pane, window, cx);
            return;
        }
        let here = window.window_handle().window_id();
        let elsewhere = super::workspaces(cx).into_iter().filter(|w| w.window_id() != here).find_map(|w| w.read(cx).ok().and_then(|ws| ws.board_pane()));
        if let Some(pane) = elsewhere {
            cx.defer(move |cx| super::focus_pane_anywhere(pane, cx));
            return;
        }
        let filter = self.focused_project(cx);
        self.active = self.insert_board_tab(filter, window, cx);
        self.focus_active(window, cx);
    }

    /// Opens the board (wherever it is, else in a new tab here) filtered to `project` and, with `card`, with that
    /// station selected: the sidebar's 「看板 4/9」 and the inspector's board row.
    pub fn open_board_at(&mut self, project: Option<ProjectId>, card: Option<CardId>, window: &mut Window, cx: &mut Context<Self>) {
        let pane = match self.board_pane() {
            Some(pane) => pane,
            None => {
                let here = window.window_handle().window_id();
                let elsewhere = super::workspaces(cx).into_iter().filter(|w| w.window_id() != here).find(|w| w.read(cx).is_ok_and(|ws| ws.board_pane().is_some()));
                if let Some(w) = elsewhere {
                    cx.defer(move |cx| {
                        cx.activate(true);
                        let _ = w.update(cx, |ws, window, cx| {
                            window.activate_window();
                            ws.open_board_at(project, card, window, cx);
                        });
                    });
                    return;
                }
                self.active = self.insert_board_tab(project, window, cx);
                self.tabs[self.active].focused
            }
        };
        if let Some(ui) = self.board_ui_mut(pane) {
            ui.filter = project.map_or(crate::board::v2_model::Filter::All, crate::board::v2_model::Filter::Project);
            ui.select(card);
            ui.menu = None;
        }
        if let Some(id) = card {
            self.board_mark_read(id, cx);
        }
        window.activate_window();
        self.focus_pane(pane, window, cx);
        cx.notify();
    }

    /// The board project of the focused pane's directory.
    fn focused_project(&self, cx: &App) -> Option<ProjectId> {
        let cwd = self.tabs.get(self.active).and_then(|t| self.panes.get(&t.focused)).and_then(|p| p.cwd(cx))?;
        let dir = resolve_project_dir(&cwd);
        cx.try_global::<BoardState>()?.snapshot.projects.iter().find(|p| p.path == dir).map(|p| p.id)
    }

    /// A new board tab in front, after a leading monitor tab (the order restore gives); returns its index. The
    /// active tab is left to the caller (its index is kept pointing at the same tab).
    pub(super) fn insert_board_tab(&mut self, filter: Option<ProjectId>, _window: &mut Window, cx: &mut Context<Self>) -> usize {
        let id = next_pane_id();
        self.panes.insert(id, PaneView::Board(BoardPane::new(filter, cx)));
        let at = usize::from(self.tabs.first().is_some_and(|t| t.tree.panes().iter().all(|p| matches!(self.panes.get(p), Some(PaneView::Monitor(_))))));
        let had_tabs = !self.tabs.is_empty();
        self.tabs.insert(at, Tab::new(PaneTree::new(id), id));
        if had_tabs && self.active >= at {
            self.active += 1;
        }
        at
    }

    fn board_mut(&mut self, pane: PaneId) -> Option<&mut BoardPane> {
        match self.panes.get_mut(&pane)? {
            PaneView::Board(b) => Some(b),
            _ => None,
        }
    }

    /// Applies an edit made on the map; a refusal is shown above it.
    fn board_apply(&mut self, pane: PaneId, op: Op, cx: &mut Context<Self>) {
        let result = crate::board::apply(op, None, cx);
        if let Some(ui) = self.board_ui_mut(pane) {
            ui.error = result.err().map(|e| e.to_string());
        }
        cx.notify();
    }

    pub(crate) fn board_set_filter(&mut self, pane: PaneId, filter: crate::board::v2_model::Filter, cx: &mut Context<Self>) {
        if let Some(ui) = self.board_ui_mut(pane) {
            ui.filter = filter;
            cx.notify();
        }
    }

    pub(crate) fn board_toggle_dropped(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        if let Some(ui) = self.board_ui_mut(pane) {
            ui.show_dropped = !ui.show_dropped;
            cx.notify();
        }
    }

    pub(crate) fn board_select(&mut self, pane: PaneId, id: CardId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.board_mut(pane) else { return };
        b.ui.select(Some(id));
        b.ui.menu = None;
        let focus = b.focus.clone();
        window.focus(&focus);
        self.board_mark_read(id, cx);
        cx.notify();
    }

    /// Opening a station's detail reads it: an unread done station becomes read (spec §3).
    fn board_mark_read(&mut self, id: CardId, cx: &mut Context<Self>) {
        let unread = cx.try_global::<BoardState>().is_some_and(|s| {
            s.access == gilvt_board::Access::ReadWrite
                && s.snapshot.projects.iter().any(|p| p.loose.iter().chain(p.tasks.iter().flat_map(|t| t.changes.iter())).any(|c| c.id == id && c.unread))
        });
        if unread {
            if let Err(e) = crate::board::apply(Op::MarkRead { ids: vec![id] }, None, cx) {
                eprintln!("gilvt: board: {e}");
            }
        }
    }

    /// 「全部标为已读」: every unread done station on the board becomes read.
    pub(crate) fn board_mark_all_read(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        if !self.board_writable(pane, cx) {
            return;
        }
        self.board_apply(pane, Op::MarkAllRead { project: None }, cx);
        if let Some(ui) = self.board_ui_mut(pane) {
            if ui.error.is_none() {
                ui.after_mark_all_read();
            }
        }
    }

    /// Whether the board takes edits; a board written by a newer gilvt is read-only (says so instead).
    fn board_writable(&mut self, pane: PaneId, cx: &mut Context<Self>) -> bool {
        let writable = cx.try_global::<BoardState>().is_some_and(|s| s.access == gilvt_board::Access::ReadWrite);
        if !writable {
            if let Some(ui) = self.board_ui_mut(pane) {
                ui.error = Some(gilvt_board::BoardError::NewerVersion.to_string());
            }
            cx.notify();
        }
        writable
    }

    pub(crate) fn board_open_menu(&mut self, pane: PaneId, menu: BoardMenu, cx: &mut Context<Self>) {
        if !self.board_writable(pane, cx) {
            return;
        }
        if let Some(ui) = self.board_ui_mut(pane) {
            if let BoardMenu::Station { id, .. } = menu {
                ui.select(Some(id));
            }
            ui.menu = Some(menu.clone());
            cx.notify();
        }
        if let BoardMenu::Station { id, .. } = menu {
            self.board_mark_read(id, cx);
        }
    }

    pub(crate) fn board_close_menu(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        if let Some(ui) = self.board_ui_mut(pane) {
            if ui.menu.take().is_some() {
                cx.notify();
            }
        }
    }

    pub(crate) fn board_set_status(&mut self, pane: PaneId, id: CardId, status: Status, cx: &mut Context<Self>) {
        self.board_close_menu(pane, cx);
        self.board_apply(pane, Op::SetStatus { id, status, note: None, by_user: true }, cx);
    }

    /// 删除… on a station or task (menu, hover button, detail panel): the confirm bar asks first.
    pub(crate) fn board_ask_delete(&mut self, pane: PaneId, id: CardId, title: String, cx: &mut Context<Self>) {
        if !self.board_writable(pane, cx) {
            return;
        }
        let Some(b) = self.board_mut(pane) else { return };
        let snap = b.visible_snapshot(cx);
        b.ui.menu = None;
        b.ui.confirm = Some(Confirm::for_card(&snap, id, title));
        cx.notify();
    }

    /// 从看板移除… on a project's heading.
    pub(crate) fn board_ask_delete_project(&mut self, pane: PaneId, id: ProjectId, cx: &mut Context<Self>) {
        if !self.board_writable(pane, cx) {
            return;
        }
        let Some(b) = self.board_mut(pane) else { return };
        let snap = b.visible_snapshot(cx);
        b.ui.menu = None;
        b.ui.confirm = Confirm::for_project(&snap, id);
        cx.notify();
    }

    /// The confirm bar's answer: a delete starts its undo window (pushing out, and so writing, an earlier one).
    pub(crate) fn board_answer_delete(&mut self, pane: PaneId, choice: DeleteChoice, cx: &mut Context<Self>) {
        let Some(b) = self.board_mut(pane) else { return };
        let Some(confirm) = b.ui.confirm.take() else { return };
        cx.notify();
        let Some(op) = choice.op(&confirm) else { return };
        let snap = cx.global::<BoardState>().snapshot.clone();
        let Some(b) = self.board_mut(pane) else { return };
        let label = crate::board::pending::label(&confirm);
        let pushed_out = b.ui.begin_pending(PendingDelete::new(op, label, std::time::Instant::now()), &snap);
        if let Some(op) = pushed_out {
            self.board_apply(pane, op, cx);
        }
        cx.spawn(async move |ws, cx| {
            cx.background_executor().timer(crate::board::pending::UNDO_WINDOW).await;
            let _ = ws.update(cx, |ws, cx| ws.board_commit_due(pane, cx));
        })
        .detach();
    }

    /// 撤销: drops the pending delete.
    pub(crate) fn board_undo_delete(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        if let Some(ui) = self.board_ui_mut(pane) {
            if ui.pending_delete.take().is_some() {
                cx.notify();
            }
        }
    }

    /// The undo timer: writes the pending delete once its window is over (a newer delete has a later deadline).
    fn board_commit_due(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        let due = self.board_ui_mut(pane).and_then(|ui| ui.pending_delete.as_ref()).is_some_and(|p| p.deadline <= std::time::Instant::now());
        if due {
            self.board_commit_pending(pane, cx);
        }
    }

    /// Writes the pending delete now.
    pub(crate) fn board_commit_pending(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        if let Some(p) = self.board_ui_mut(pane).and_then(|ui| ui.pending_delete.take()) {
            self.board_apply(pane, p.op, cx);
        }
    }

    /// Writes every board pane's pending delete (app quit).
    pub(crate) fn board_commit_all_pending(&mut self, cx: &mut Context<Self>) {
        if let Some(pane) = self.board_pane() {
            self.board_commit_pending(pane, cx);
        }
    }

    /// 「▸ ✓ 已完成 N 站」 of a task card (`key`: its task id, or `v2_model::loose_key` for 未分组).
    pub(crate) fn board_toggle_done(&mut self, pane: PaneId, key: CardId, cx: &mut Context<Self>) {
        if let Some(ui) = self.board_ui_mut(pane) {
            if !ui.expanded_done.remove(&key) {
                ui.expanded_done.insert(key);
            }
            cx.notify();
        }
    }

    /// 「已完成的任务 K」 of a project opens or folds.
    pub(crate) fn board_toggle_done_tasks(&mut self, pane: PaneId, project: ProjectId, cx: &mut Context<Self>) {
        if let Some(ui) = self.board_ui_mut(pane) {
            if !ui.done_tasks_open.remove(&project) {
                ui.done_tasks_open.insert(project);
            }
            cx.notify();
        }
    }

    /// The pointer entered or left a station row (`task` false) or a task card (`task` true).
    pub(crate) fn board_hover(&mut self, pane: PaneId, id: CardId, task: bool, on: bool, cx: &mut Context<Self>) {
        let Some(ui) = self.board_ui_mut(pane) else { return };
        let slot = if task { &mut ui.hover_task } else { &mut ui.hover_station };
        let next = if on { Some(id) } else if *slot == Some(id) { None } else { *slot };
        if *slot != next {
            *slot = next;
            cx.notify();
        }
    }

    /// Opens the inline field for `editing`, starting from `current` (selected, so typing replaces it).
    pub(crate) fn board_begin_edit(&mut self, pane: PaneId, editing: Editing, current: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.board_writable(pane, cx) {
            return;
        }
        let placeholder = match editing {
            Editing::AddStation { .. } => crate::i18n::text("新站点名，⏎ 添加", "New station, ⏎ to add"),
            Editing::AddTask { .. } => crate::i18n::text("新任务名，⏎ 添加", "New task, ⏎ to add"),
            Editing::RenameCard(_) | Editing::RenameProject(_) => crate::i18n::text("新名称，⏎ 保存", "New name, ⏎ to save"),
            Editing::Notes(_) => crate::i18n::text("写给 Agent 的要求或已定的决定，Agent 用 gilvt board 能读到", "Requirements or decisions for the agent; agents read them with gilvt board"),
        };
        let notes = matches!(editing, Editing::Notes(_));
        let field = cx.new(|cx| {
            let mut f = RenameField::with_placeholder(&current, placeholder, window, cx);
            let wraps = matches!(editing, Editing::AddStation { .. } | Editing::AddTask { .. } | Editing::Notes(_));
            f.set_wrap(wraps);
            if wraps {
                // A wrapping field shows all it holds, so it keeps long titles and notes whole (AK42).
                f.set_max_chars(WRAP_MAX_CHARS);
            }
            if notes {
                f.deselect();
            }
            f
        });
        // Events of a field that was already replaced (its blur arrives after the new one opened) are ignored.
        let sub = cx.subscribe_in(&field, window, move |ws, f, ev: &RenameEvent, window, cx| {
            if ws.board_mut(pane).is_none_or(|b| b.field.as_ref().is_none_or(|(_, cur, _)| cur != f)) {
                return;
            }
            match ev {
                RenameEvent::Commit(text) => {
                    let text = text.clone();
                    ws.board_commit_edit(pane, &text, window, cx);
                }
                RenameEvent::Cancel => ws.board_end_edit(pane, true, window, cx),
                // Notes are saved when the field loses the keyboard (spec §7.2), names are not.
                RenameEvent::Blurred if notes => {
                    let text = f.read(cx).text().to_string();
                    ws.board_commit_notes_on_blur(pane, &text, window, cx);
                }
                RenameEvent::Blurred => ws.board_end_edit(pane, false, window, cx),
            }
        });
        let Some(b) = self.board_mut(pane) else { return };
        b.ui.menu = None;
        b.field = Some((editing, field.clone(), Rc::new(sub)));
        window.focus(&field.focus_handle(cx));
        cx.notify();
    }

    fn board_commit_edit(&mut self, pane: PaneId, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = self.board_mut(pane).and_then(|b| b.field.as_ref().map(|f| f.0.clone())) else { return };
        let snapshot = cx.global::<BoardState>().snapshot.clone();
        let op = editing.op(text, |id| snapshot.projects.iter().find(|p| p.id == id).map(|p| p.path.clone()));
        self.board_end_edit(pane, true, window, cx);
        if let Some(op) = op {
            self.board_apply(pane, op, cx);
        }
    }

    /// A blurred notes field: saved (when changed) without taking the keyboard back.
    fn board_commit_notes_on_blur(&mut self, pane: PaneId, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Editing::Notes(id)) = self.board_mut(pane).and_then(|b| b.field.as_ref().map(|f| f.0.clone())) else { return };
        self.board_end_edit(pane, false, window, cx);
        let unchanged = crate::board::card_detail(id, cx).is_some_and(|d| d.card.notes == text.trim());
        if !unchanged {
            self.board_apply(pane, Op::SetNotes { id, text: text.trim().to_string() }, cx);
        }
    }

    /// Closes the inline field; `refocus` gives the keyboard back to the map (not on a blur: whatever took the
    /// keyboard keeps it).
    fn board_end_edit(&mut self, pane: PaneId, refocus: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.board_mut(pane) else { return };
        if b.field.take().is_none() {
            return;
        }
        if refocus {
            let focus = b.focus.clone();
            window.focus(&focus);
        }
        cx.notify();
    }

    /// The directory of the terminal pane last looked at in this window: the active tab's focused pane, else the
    /// nearest tab's (no focus history is kept, so the nearest tab stands in for the most recent one).
    fn recent_terminal_cwd(&self, cx: &App) -> Option<std::path::PathBuf> {
        let mut order: Vec<usize> = (0..self.tabs.len()).collect();
        order.sort_by_key(|&i| i.abs_diff(self.active));
        order.into_iter().find_map(|i| match self.panes.get(&self.tabs[i].focused) {
            Some(p @ PaneView::Terminal(_)) => p.cwd(cx),
            _ => None,
        })
    }

    /// 「＋ 添加项目」: opens the form, the directory prefilled from the recent terminal (resolved to its project
    /// root off the main thread; filled in only while the user has not changed it).
    pub(crate) fn board_open_add_project(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.board_writable(pane, cx) {
            return;
        }
        if let Some(f) = self.board_mut(pane).and_then(|b| b.add_fields.clone()) {
            window.focus(&f.title.focus_handle(cx));
            return;
        }
        let cwd = self.recent_terminal_cwd(cx);
        let prefill = cwd.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
        let dir = cx.new(|cx| {
            let mut f = crate::sidebar::rename::RenameField::with_placeholder(&prefill, crate::i18n::text("项目目录", "Project directory"), window, cx);
            // The prefilled path alone can pass the name cap (80), which would swallow everything typed after it.
            f.set_max_chars(PATH_MAX_CHARS);
            f.deselect();
            f
        });
        let title = cx.new(|cx| crate::sidebar::rename::RenameField::with_placeholder("", crate::i18n::text("第一个任务，⏎ 添加", "First task, ⏎ to add"), window, cx));
        let on_event = move |ws: &mut Self, _: &gpui::Entity<RenameField>, ev: &RenameEvent, window: &mut Window, cx: &mut Context<Self>| match ev {
            RenameEvent::Commit(_) => ws.board_submit_add_project(pane, window, cx),
            RenameEvent::Cancel => ws.board_cancel_add_project(pane, window, cx),
            // Moving between the two inputs (or to 「选择文件夹…」) keeps the form open.
            RenameEvent::Blurred => {}
        };
        let subs = vec![cx.subscribe_in(&dir, window, on_event), cx.subscribe_in(&title, window, on_event)];
        let Some(b) = self.board_mut(pane) else { return };
        b.field = None;
        b.ui.menu = None;
        b.ui.error = None;
        b.ui.add_project = Some(AddProjectForm { dir: prefill.clone(), title: String::new(), error: None });
        b.add_fields = Some(AddProjectFields { dir: dir.clone(), title: title.clone(), pending: Rc::default(), _subs: Rc::new(subs) });
        window.focus(&title.focus_handle(cx));
        cx.notify();
        let Some(cwd) = cwd else { return };
        let resolving = cx.background_spawn(async move { gilvt_board::project_of(&cwd).0 });
        cx.spawn_in(window, async move |ws, cx| {
            let root = resolving.await.display().to_string();
            let _ = ws.update_in(cx, |ws, _, cx| {
                let Some(b) = ws.board_mut(pane) else { return };
                let (Some(form), Some(fields)) = (b.ui.add_project.as_mut(), b.add_fields.as_ref()) else { return };
                // Same form (its input is still the one prefilled) and the user has not changed it.
                if fields.dir != dir || fields.dir.read(cx).text() != form.dir {
                    return;
                }
                form.dir = root.clone();
                dir.update(cx, |f, cx| f.set_text(&root, cx));
                cx.notify();
            });
        })
        .detach();
    }

    /// ⏎ in the form: checks it (a refusal shows in the form), resolves the project root off the main thread, then
    /// adds the task; the board then shows that project with the new task selected.
    pub(crate) fn board_submit_add_project(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(fields) = self.board_mut(pane).and_then(|b| b.add_fields.clone()) else { return };
        if fields.pending.get() || !self.board_writable(pane, cx) {
            return;
        }
        let (dir, title) = (fields.dir.read(cx).text().to_string(), fields.title.read(cx).text().to_string());
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
        let checked = crate::board::validate_add_project(&dir, &title, &home);
        let Some(b) = self.board_mut(pane) else { return };
        let Some(form) = b.ui.add_project.as_mut() else { return };
        form.title = title;
        let (path, title) = match checked {
            Ok(ok) => ok,
            Err(e) => {
                form.error = Some(e);
                cx.notify();
                return;
            }
        };
        form.error = None;
        fields.pending.set(true);
        let resolving = cx.background_spawn(async move { gilvt_board::project_of(&path).0 });
        cx.spawn_in(window, async move |ws, cx| {
            let project_dir = resolving.await;
            let _ = ws.update_in(cx, |ws, window, cx| {
                fields.pending.set(false);
                // The form was closed (or replaced) meanwhile: nothing is written.
                if ws.board_mut(pane).and_then(|b| b.add_fields.as_ref()).is_none_or(|f| f.dir != fields.dir) {
                    return;
                }
                match crate::board::apply(Op::Add { project_dir, title, parent: None, task: true, note: None }, None, cx) {
                    Ok(applied) => {
                        ws.board_cancel_add_project(pane, window, cx);
                        if let Some(ui) = ws.board_ui_mut(pane) {
                            ui.filter = crate::board::v2_model::Filter::Project(applied.project);
                            ui.select(applied.ids.first().copied());
                        }
                    }
                    Err(e) => {
                        if let Some(form) = ws.board_ui_mut(pane).and_then(|ui| ui.add_project.as_mut()) {
                            form.error = Some(e.to_string());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Esc in the form: closed, nothing written; the keyboard goes back to the map.
    pub(crate) fn board_cancel_add_project(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(b) = self.board_mut(pane) else { return };
        b.ui.add_project = None;
        if b.add_fields.take().is_some() {
            let focus = b.focus.clone();
            window.focus(&focus);
        }
        cx.notify();
    }

    /// 「选择文件夹…」: the system folder picker; the chosen folder goes into the directory input.
    pub(crate) fn board_pick_folder(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dir) = self.board_mut(pane).and_then(|b| b.add_fields.as_ref().map(|f| f.dir.clone())) else { return };
        let rx = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(crate::i18n::text("选择", "Choose").into()) });
        cx.spawn_in(window, async move |ws, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let text = path.display().to_string();
            let _ = ws.update_in(cx, |ws, window, cx| {
                let Some(b) = ws.board_mut(pane) else { return };
                if b.add_fields.as_ref().is_none_or(|f| f.dir != dir) {
                    return;
                }
                if let Some(form) = b.ui.add_project.as_mut() {
                    form.dir = text.clone();
                    form.error = None;
                }
                dir.update(cx, |f, cx| f.set_text(&text, cx));
                if let Some(f) = ws.board_mut(pane).and_then(|b| b.add_fields.as_ref()) {
                    window.focus(&f.title.focus_handle(cx));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A station dropped on a task card (`task`; None = 未分组): before `before` (a station row of that card), or
    /// at its end (dropped on the card elsewhere).
    pub(crate) fn board_drop(&mut self, pane: PaneId, dragged: &DragState, task: Option<CardId>, before: Option<CardId>, cx: &mut Context<Self>) {
        if let Some(ui) = self.board_ui_mut(pane) {
            ui.drag = None;
        }
        if before == Some(dragged.card) || !self.board_writable(pane, cx) {
            cx.notify();
            return;
        }
        self.board_apply(pane, Op::Move { id: dragged.card, parent: task, before }, cx);
    }

    /// A drag ended without a drop on the map (released anywhere): nothing is being dragged any more.
    pub(crate) fn board_drag_ended(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        if let Some(ui) = self.board_ui_mut(pane) {
            if ui.drag.take().is_some() {
                cx.notify();
            }
        }
    }

    pub(crate) fn board_drag_moved(&mut self, pane: PaneId, dragged: &DragState, cx: &mut Context<Self>) {
        if let Some(ui) = self.board_ui_mut(pane) {
            if ui.drag.as_ref() != Some(dragged) {
                ui.drag = Some(dragged.clone());
                cx.notify();
            }
        }
    }

    pub(crate) fn board_menu_at(&self, pane: PaneId) -> Option<Point<Pixels>> {
        match self.panes.get(&pane)? {
            PaneView::Board(b) => b.ui.menu.as_ref().map(|m| match m {
                BoardMenu::Station { at, .. } | BoardMenu::Project { at, .. } => *at,
            }),
            _ => None,
        }
    }
}

/// The dot and pane of a linked session still in a pane (the sidebar's status colors); None once it left.
pub fn board_live_dot(r: &SessionRef, cx: &App) -> Option<(AgentDot, PaneId)> {
    let agents = cx.try_global::<Agents>()?;
    let s = live_session(agents, r)?;
    Some((AgentDot::from_mark(super::marks::session_mark(s)), s.pane?))
}

/// The registry's session for a board link while it runs in a pane.
pub(super) fn live_session<'a>(agents: &'a Agents, r: &SessionRef) -> Option<&'a gilvt_agent::Session> {
    agents.registry().sessions().find(|s| s.agent().name() == r.agent && s.session_id() == r.session_id && s.pane.is_some() && s.is_live())
}

/// A session's 「产物」 task cards (the recap picks those in the station window).
fn session_cards(agents: &Agents, r: &SessionRef) -> Vec<ArtCard> {
    let Some(s) = agents.registry().sessions().find(|s| s.agent().name() == r.agent && s.session_id() == r.session_id) else { return Vec::new() };
    super::build_artifacts_for(agents, s).cards
}

/// Starts the `git log` of the selected done station's window once (in the background; the panel redraws when
/// it is in). Never runs git itself, so the render path can call it.
pub(crate) fn ensure_recap_commits(b: &BoardPane, cx: &mut Context<Workspace>) {
    let Some(d) = b.selected_detail(cx) else { return };
    let id = d.card.id;
    let status = d.siblings.get(d.position.0.wrapping_sub(1)).map(|s| s.1).or(d.card.status);
    if status != Some(Status::Done) {
        return;
    }
    let Some(window) = recap_window(&d) else { return };
    if crate::board::cached_commits(b.recap_commits.borrow().get(&id), window).is_some() {
        return;
    }
    b.recap_commits.borrow_mut().insert(id, (window, Vec::new()));
    let ((from, to), dir) = (window, d.project.path.clone());
    let cache = b.recap_commits.clone();
    let job = cx.background_executor().spawn(async move { git_commits(&dir, from, to) });
    cx.spawn(async move |ws, cx| {
        let commits = job.await;
        if commits.is_empty() {
            return;
        }
        cache.borrow_mut().insert(id, (window, commits));
        let _ = ws.update(cx, |_, cx| cx.notify());
    })
    .detach();
}

/// The station window in unix seconds (the commit cache's key beside the card).
fn recap_window(d: &gilvt_board::CardDetail) -> Option<(u64, u64)> {
    let w = crate::board::recap_model::station_window(d)?;
    let secs = |t: std::time::SystemTime| t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    Some((secs(w.from), secs(w.to)))
}

/// 「abc1234 subject」 per commit in `dir` between the two unix times; empty outside a repository or on error.
pub(crate) fn git_commits(dir: &std::path::Path, from: u64, to: u64) -> Vec<String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["log", &format!("--since=@{from}"), &format!("--until=@{to}"), "--format=%h %s"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output();
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect(),
        _ => Vec::new(),
    }
}

impl Workspace {
    /// 「标签 · 位置」 of `pane`, in this window or another one (`here`: this window, which is being drawn).
    fn board_pane_location(&self, pane: PaneId, here: gpui::WindowId, cx: &App) -> String {
        let text = |l: super::nav::PaneLocation| crate::sidebar::model::location_text(&l.tab_title, l.position, None);
        if let Some(l) = self.pane_location(pane, cx) {
            return text(l);
        }
        super::workspaces(cx)
            .into_iter()
            .filter(|w| w.window_id() != here)
            .find_map(|w| w.read(cx).ok().and_then(|ws| ws.pane_location(pane, cx)))
            .map(text)
            .unwrap_or_default()
    }

    /// The detail panel of the board pane's selected station (None: nothing selected, or it is gone).
    pub(crate) fn board_detail(&self, b: &BoardPane, here: gpui::WindowId, cx: &App) -> Option<(Detail, bool)> {
        let d = b.selected_detail(cx)?;
        let card = d.card.id;
        let agents = cx.try_global::<Agents>();
        let clock = crate::inspector::model::Clock::now();
        let live = |r: &SessionRef| -> Option<LiveSession> {
            let agents = agents?;
            let s = live_session(agents, r)?;
            let pane = s.pane?;
            let view = agents.timeline(&s.key);
            let (_, mut status_line) = crate::sidebar::model::status_line(s);
            if let Some(turn) = crate::inspector::model::card(s, view.as_deref(), None, clock).turn {
                status_line = format!("{status_line} · {turn}");
            }
            let todo = view.as_ref().and_then(|v| crate::inspector::model::plan(&v.plan)).map(|p| {
                match p.rows.iter().find(|r| r.state == gilvt_agent::PlanState::Active) {
                    Some(r) => format!("{} · {}", p.title, r.text),
                    None => p.title,
                }
            });
            Some(LiveSession {
                session: r.clone(),
                name: if s.name.is_empty() { crate::i18n::text("新会话", "New session").into() } else { s.name.clone() },
                pane,
                location: self.board_pane_location(pane, here, cx),
                status_line,
                waiting: s.needs_you(),
                mark: super::marks::session_mark(s),
                last_event: view.as_ref().and_then(|v| crate::inspector::timeline_model::last_event_line(&v.turns)),
                todo,
                notes_pending: crate::board::notes_pending(card, r, cx),
            })
        };
        let cards = |r: &SessionRef| agents.map(|a| session_cards(a, r)).unwrap_or_default();
        let diff = |r: &am::CardRange| agents.and_then(|a| a.recorder().diff(&r.repo_root, &r.before, &r.after));
        let commits = recap_window(&d)
            .and_then(|w| crate::board::cached_commits(b.recap_commits.borrow().get(&card), w).map(<[String]>::to_vec))
            .unwrap_or_default();
        Some((detail_model::build(&d, &live, &cards, &diff, &commits), d.missing))
    }

    /// The selected done station's recap files and their range (None: counted without one).
    fn board_recap_files(&self, board: PaneId, window: &Window, cx: &App) -> Option<(Vec<RecapFile>, Option<am::CardRange>)> {
        let PaneView::Board(b) = self.panes.get(&board)? else { return None };
        let (d, _) = self.board_detail(b, window.window_handle().window_id(), cx)?;
        let DetailBody::Done { recap } = d.body else { return None };
        match recap.output {
            RecapOutput::Files { files, range, .. } => Some((files, range)),
            RecapOutput::WholeSession(files) => Some((files, None)),
            RecapOutput::Computing => None,
        }
    }

    /// A recap file row: Quick Look on it as the station left it (←/→ walk the recap's files); without a range,
    /// the file as it is now.
    pub(crate) fn board_open_recap_file(&mut self, board: PaneId, file: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((files, range)) = self.board_recap_files(board, window, cx) else { return };
        if files.is_empty() {
            return;
        }
        let rows: Vec<am::FileRow> = files
            .iter()
            .map(|f| am::FileRow { path: f.path.clone(), abs: f.abs.clone(), status: 'M', added: f.added, removed: f.removed, binary: false, old_path: None })
            .collect();
        match range {
            Some(range) => self.open_range_files(&range, &rows, file, window, cx),
            None => {
                let req = crate::preview_view::OpenRequest {
                    sources: rows.iter().map(|f| crate::preview_view::Source::File(gilvt_agent::host::HostPath::local(f.abs.clone()))).collect(),
                    index: file.min(rows.len() - 1),
                    line: None,
                    annotation: None,
                    rev: None,
                    turn: None,
                };
                self.open_preview(req, false, Some(board), window, cx);
            }
        }
    }

    /// 「全部改动」: Quick Look from the recap's first file.
    pub(crate) fn board_open_recap_all(&mut self, board: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        self.board_open_recap_file(board, 0, window, cx);
    }

    /// A recap prompt clicked: shown in full / clamped again (a newly selected station starts collapsed).
    pub(crate) fn board_toggle_recap_prompt(&mut self, board: PaneId, prompt: usize, cx: &mut Context<Self>) {
        let Some(b) = self.board_mut(board) else { return };
        if !b.ui.recap_open.remove(&prompt) {
            b.ui.recap_open.insert(prompt);
        }
        cx.notify();
    }

    /// 「跳到 pane」: the pane's window and tab come to the front.
    pub(crate) fn board_jump(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        cx.defer(move |cx| super::focus_pane_anywhere(pane, cx));
    }

    /// 「告诉正在做的 Agent」 / 「发送备注」: the station's updated notes go into the session's pane as one message
    /// (the hook's wording); once its Return is written the session counts as having seen them (a pane that
    /// closes in between leaves them unseen, so the button and the hook still offer them).
    pub(crate) fn board_tell_agent(&mut self, board: PaneId, id: CardId, session: SessionRef, pane: PaneId, cx: &mut Context<Self>) {
        cx.defer(move |cx| {
            let Some(text) = crate::board::notes_update_for(id, &session, cx) else { return };
            let on_submitted = move |cx: &mut App| {
                if let Err(e) = crate::board::mark_notes_seen(id, &session, cx) {
                    board_error_anywhere(board, e.to_string(), cx);
                }
            };
            if !super::submit_to_pane_anywhere(pane, &text, on_submitted, cx) {
                board_error_anywhere(board, crate::i18n::text("会话的 pane 已不在", "The session's pane is gone").to_string(), cx);
            }
        });
    }

    /// 「过程检查器」: the pane, with the inspector on 「过程」.
    pub(crate) fn board_inspect(&mut self, pane: PaneId, cx: &mut Context<Self>) {
        cx.defer(move |cx| super::inspect_pane_anywhere(pane, cx));
    }

    /// 「打开会话回看」 / a session name in 「经过」: the M3d review of that session, or 「会话记录已不存在」.
    pub(crate) fn board_review(&mut self, board: PaneId, r: &SessionRef, window: &mut Window, cx: &mut Context<Self>) {
        let key = gilvt_agent::AgentKind::from_name(&r.agent).map(|a| gilvt_agent::local_key(a, r.session_id.clone()));
        let known = key.as_ref().is_some_and(|key| {
            cx.global::<crate::launcher::History>().snapshot().entries.iter().any(|e| e.agent == key.0 && e.session_id == key.1)
                || cx.try_global::<Agents>().is_some_and(|a| a.registry().sessions().any(|s| &s.key == key))
        });
        let Some(key) = key.filter(|_| known) else {
            if let Some(ui) = self.board_ui_mut(board) {
                ui.error = Some(crate::i18n::text("会话记录已不存在", "The session's record no longer exists").into());
            }
            cx.notify();
            return;
        };
        if self.sessions.is_none() {
            self.toggle_sessions(window, cx);
        }
        if let Some((view, _)) = &self.sessions {
            view.update(cx, |v, cx| v.open_review_for(key, window, cx));
        }
        cx.notify();
    }

    /// 「恢复会话」 on a station's session whose terminal was closed: a new tab in the session's directory running
    /// its resume command (the sidebar's 已结束 path when the registry still has it, else from the history). The
    /// same id links it again, so the card turns live once its hooks report.
    pub(crate) fn board_resume(&mut self, board: PaneId, r: &SessionRef, window: &mut Window, cx: &mut Context<Self>) {
        let key = gilvt_agent::AgentKind::from_name(&r.agent).map(|a| gilvt_agent::local_key(a, r.session_id.clone()));
        let Some(key) = key else { return self.board_error(board, crate::i18n::text("会话记录已不存在", "The session's record no longer exists"), cx) };
        if cx.try_global::<Agents>().is_some_and(|a| a.registry().get(&key).is_some()) {
            return self.resume_ended(key, crate::launcher::Location::NewTab, window, cx);
        }
        let cwd = cx.try_global::<crate::launcher::History>().and_then(|h| h.find(key.0, &key.1)).map(|e| e.cwd.clone()).filter(|c| !c.as_os_str().is_empty());
        let Some(cwd) = cwd else {
            return self.board_error(board, crate::i18n::text("不知道该会话的目录，无法恢复", "The session directory is unknown, so it cannot be resumed"), cx);
        };
        if !cwd.is_dir() {
            let outcome = crate::launcher::sessions_model::Resume::NoDir(cwd);
            if let Some(text) = outcome.toast() {
                self.board_error(board, text, cx);
            }
            return;
        }
        let launch = cx.global::<crate::theme::AppSettings>().0.agent.launch(key.0);
        let command = gilvt_agent::resume_command(launch, key.0, &key.1, &cwd);
        self.run_command(crate::launcher::Location::NewTab, cwd, command, window, cx);
    }

    fn board_error(&mut self, board: PaneId, text: impl Into<String>, cx: &mut Context<Self>) {
        if let Some(ui) = self.board_ui_mut(board) {
            ui.error = Some(text.into());
        }
        cx.notify();
    }

    /// 「新建 Agent 开始做」: a new tab in the project's directory running the remembered Agent (model,
    /// permission) with the start prompt as its argument. Nothing is typed into a running agent.
    pub(crate) fn board_start_agent(&mut self, board: PaneId, id: CardId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = crate::board::card_detail(id, cx) else { return };
        if d.missing || !d.project.path.is_dir() {
            if let Some(ui) = self.board_ui_mut(board) {
                ui.error = Some(crate::i18n::text("项目目录不存在", "The project directory does not exist").into());
            }
            cx.notify();
            return;
        }
        let prefs = crate::launcher::new_agent_view::remembered(cx);
        let choice = match prefs.agent {
            gilvt_agent::AgentKind::Claude => &prefs.claude,
            gilvt_agent::AgentKind::Codex => &prefs.codex,
        };
        let prompt = detail_model::start_prompt(id, &d.card.title, d.task.as_ref().map(|(t, title)| (*t, title.as_str())));
        let spec = gilvt_agent::NewAgent { agent: prefs.agent, dir: d.project.path.clone(), model: choice.model.clone(), permission: choice.permission, prompt: Some(prompt) };
        let launch = cx.global::<crate::theme::AppSettings>().0.agent.launch(prefs.agent).to_string();
        let command = gilvt_agent::new_agent_command(&launch, &spec);
        self.run_command(crate::launcher::Location::NewTab, d.project.path, command, window, cx);
    }
}

/// A pane is being closed: a board's delete still in its undo window is written now.
pub(super) fn board_pane_removed(v: &PaneView, cx: &mut App) {
    if let PaneView::Board(b) = v {
        if let Some(p) = &b.ui.pending_delete {
            if let Err(e) = crate::board::apply(p.op.clone(), None, cx) {
                eprintln!("gilvt: board: {e}");
            }
        }
    }
}

/// Shows `e` on the board pane `board`, wherever it is.
fn board_error_anywhere(board: PaneId, e: String, cx: &mut App) {
    for w in super::workspaces(cx) {
        let _ = w.update(cx, |ws, _, cx| {
            if let Some(ui) = ws.board_ui_mut(board) {
                ui.error = Some(e.clone());
                cx.notify();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::git_commits;
    use std::process::Command;

    #[test]
    fn git_commits_in_window_and_outside_a_repo() {
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str], date: &str| {
            let ok = Command::new("git").arg("-C").arg(dir.path()).args(args).env("GIT_AUTHOR_DATE", date).env("GIT_COMMITTER_DATE", date).env("GIT_AUTHOR_NAME", "t").env("GIT_AUTHOR_EMAIL", "t@t").env("GIT_COMMITTER_NAME", "t").env("GIT_COMMITTER_EMAIL", "t@t").status().unwrap().success();
            assert!(ok, "{args:?}");
        };
        git(&["init", "-q"], "@1700001000 +0000");
        git(&["commit", "-q", "--allow-empty", "-m", "before"], "@1700001000 +0000");
        git(&["commit", "-q", "--allow-empty", "-m", "inside"], "@1700002000 +0000");
        let got = git_commits(dir.path(), 1700001500, 1700002500);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(got[0].ends_with(" inside"), "{got:?}");
        let plain = tempfile::tempdir().unwrap();
        assert!(git_commits(plain.path(), 0, u32::MAX as u64).is_empty());
    }
}
