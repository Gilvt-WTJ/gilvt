//! The 「◈ 看板」 tab (spec §7.1): opening it (⌘⇧B, one across all windows) and the edits made on its line map.

use std::rc::Rc;

use gilvt_board::{resolve_project_dir, CardId, Op, ProjectId, SessionRef, Status};
use gpui::{App, AppContext as _, Context, Focusable as _, Pixels, Point, Window};

use super::{PaneView, Tab, Workspace};
use crate::agents::Agents;
use crate::board::line_model::AgentDot;
use crate::board::{BoardMenu, BoardPane, BoardState, BoardUi, DragState, Editing};
use crate::pane_tree::{next_pane_id, PaneId, PaneTree};
use crate::sidebar::rename::{RenameEvent, RenameField};

impl Workspace {
    /// This window's board pane.
    pub(crate) fn board_pane(&self) -> Option<PaneId> {
        self.panes.iter().find_map(|(id, p)| matches!(p, PaneView::Board(_)).then_some(*id))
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

    pub(crate) fn board_set_filter(&mut self, pane: PaneId, filter: Option<ProjectId>, cx: &mut Context<Self>) {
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
        b.ui.selected = Some(id);
        b.ui.menu = None;
        let focus = b.focus.clone();
        window.focus(&focus);
        cx.notify();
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
                ui.selected = Some(id);
            }
            ui.menu = Some(menu);
            cx.notify();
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
        self.board_apply(pane, Op::SetStatus { id, status, note: None }, cx);
    }

    /// 删除…: the confirm bar asks first.
    pub(crate) fn board_ask_delete(&mut self, pane: PaneId, id: CardId, title: String, cx: &mut Context<Self>) {
        if let Some(ui) = self.board_ui_mut(pane) {
            ui.menu = None;
            ui.confirm_delete = Some((id, title));
            cx.notify();
        }
    }

    pub(crate) fn board_answer_delete(&mut self, pane: PaneId, delete: bool, cx: &mut Context<Self>) {
        let Some(ui) = self.board_ui_mut(pane) else { return };
        let Some((id, _)) = ui.confirm_delete.take() else { return };
        if ui.selected == Some(id) && delete {
            ui.selected = None;
        }
        if delete {
            self.board_apply(pane, Op::Delete { id }, cx);
        }
        cx.notify();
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
        };
        let field = cx.new(|cx| RenameField::with_placeholder(&current, placeholder, window, cx));
        // Events of a field that was already replaced (its blur arrives after the new one opened) are ignored.
        let sub = cx.subscribe_in(&field, window, move |ws, f, ev: &RenameEvent, window, cx| {
            if !ws.board_mut(pane).is_some_and(|b| b.field.as_ref().is_some_and(|(_, cur, _)| cur == f)) {
                return;
            }
            match ev {
                RenameEvent::Commit(text) => {
                    let text = text.clone();
                    ws.board_commit_edit(pane, &text, window, cx);
                }
                RenameEvent::Cancel => ws.board_end_edit(pane, true, window, cx),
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

    /// A station dropped on a line: before `before` (a station of that line), or at its end.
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

/// The dot of a linked session still in a pane (the sidebar's status colors); None once it left.
pub fn board_live_dot(r: &SessionRef, cx: &App) -> Option<AgentDot> {
    let agents = cx.try_global::<Agents>()?;
    let s = agents.registry().sessions().find(|s| s.agent().name() == r.agent && s.session_id() == r.session_id && s.pane.is_some() && s.is_live())?;
    Some(AgentDot::from_mark(super::marks::session_mark(s)))
}
