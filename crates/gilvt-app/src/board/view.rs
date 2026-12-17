//! Draws the 「◈ 看板」 tab inside a `Workspace` (board v2 spec §2): the filter chips on top, then one vertically
//! scrolling page — 「正在进行」 (a card per doing station), then per project its open task cards in a grid and its
//! folded 「已完成的任务」. Every title wraps in full (no line clamp).
//!
//! Layout: a row of [the page | the detail panel (`detail_view`)]. The task-card columns follow the page's own
//! width as laid out in the previous frame (`BoardPane::map_width`, measured by a canvas behind the page; a change
//! redraws once), so the detail panel and the sidebar are already taken off.

use std::collections::HashMap;

use gilvt_board::{CardId, NameSource, SessionRef, Snapshot, Status};
use gpui::{anchored, canvas, deferred, div, point, prelude::*, px, relative, Animation, AnimationExt as _, AnyElement, BoxShadow, Context, DragMoveEvent, FontWeight, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, SharedString, Window};

use super::line_model::{accent_for, parse_hex, AgentDot};
use super::v2_model::{self, BoardV2, DoingCard, Filter, ProjectBlock, StationRow, TaskCard, V2Ui};
use super::{BoardMenu, BoardPane, BoardState, DragState, Editing};
use crate::debug_state::rects::{self, RectId};
use crate::pane_tree::PaneId;
use crate::theme::hsla;
use crate::workspace::Workspace;

/// Gap between cards (and between rows of them).
const GAP: f32 = 12.;
/// Card corner radius and padding.
const RADIUS: f32 = 10.;
/// One breath of a doing station's ring.
const PULSE: std::time::Duration = std::time::Duration::from_millis(1800);
const PAD: f32 = 12.;

struct Colors {
    bg: Hsla,
    text: Hsla,
    dim: Hsla,
    faint: Hsla,
    rule: Hsla,
    chip: Hsla,
    chip_on: Hsla,
    accent: Hsla,
    raised: Hsla,
    border: Hsla,
    danger: Hsla,
    danger_bg: Hsla,
    idle_dot: Hsla,
}

impl Colors {
    fn new(ui: &gilvt_theme::UiColors) -> Self {
        Colors {
            bg: hsla(ui.panel),
            text: hsla(ui.text),
            dim: hsla(ui.text_2),
            faint: hsla(ui.text_3),
            rule: hsla(ui.border),
            chip: hsla(ui.fill),
            chip_on: hsla(ui.selected),
            accent: hsla(ui.accent),
            raised: hsla(ui.raised),
            border: hsla(ui.border_strong),
            danger: hsla(ui.error.fg),
            danger_bg: hsla(ui.error.bg),
            idle_dot: hsla(ui.text_4),
        }
    }
}

/// The theme colors projects rotate through.
fn accents(ui: &gilvt_theme::UiColors) -> Vec<Hsla> {
    [ui.accent, ui.purple, ui.done.ring, ui.claude, ui.attention.ring, ui.error.ring].into_iter().map(hsla).collect()
}

/// Sessions linked to each card that are still in a pane: agent name, dot, pane.
pub type LiveAgents = HashMap<CardId, Vec<(String, AgentDot, PaneId)>>;

pub fn live_agents(snap: &Snapshot, cx: &gpui::App) -> LiveAgents {
    let mut out = LiveAgents::new();
    for p in &snap.projects {
        for c in p.tasks.iter().flat_map(|t| t.changes.iter()).chain(p.loose.iter()) {
            let mut seen: Vec<&SessionRef> = Vec::new();
            let mut v = Vec::new();
            for l in &c.sessions {
                if seen.contains(&&l.session) {
                    continue;
                }
                seen.push(&l.session);
                if let Some((dot, pane)) = crate::workspace::board_live_dot(&l.session, cx) {
                    v.push((l.session.agent.clone(), dot, pane));
                }
            }
            if !v.is_empty() {
                out.insert(c.id, v);
            }
        }
    }
    out
}

/// Per card, the session 「正在进行」 offers 「恢复会话」 for (`detail_model::doing_resume`): the latest one
/// that worked on it, when none is in a pane any more.
pub fn resume_targets(snap: &Snapshot, cx: &gpui::App) -> HashMap<CardId, SessionRef> {
    let writable = writable(cx);
    let mut out = HashMap::new();
    if !writable {
        return out;
    }
    let is_live = |r: &SessionRef| crate::workspace::board_live_dot(r, cx).is_some();
    for p in &snap.projects {
        for c in p.tasks.iter().flat_map(|t| t.changes.iter()).chain(p.loose.iter()) {
            let linked: Vec<SessionRef> = c.sessions.iter().filter(|l| l.role != "created").map(|l| l.session.clone()).collect();
            if let Some(r) = super::detail_model::doing_resume(&linked, &is_live, writable) {
                out.insert(c.id, r.clone());
            }
        }
    }
    out
}

/// The filter in effect: the chip's project while it is on the board, else 全部.
pub fn filter(b: &BoardPane, snap: &Snapshot) -> Filter {
    match b.ui.filter {
        Filter::Project(id) if !snap.projects.iter().any(|p| p.id == id) => Filter::All,
        f => f,
    }
}

/// This frame's board for the pane's view state (`live` from [`live_agents`] of the same snapshot).
pub fn model_with(b: &BoardPane, snap: &Snapshot, live: &LiveAgents, cx: &gpui::App) -> BoardV2 {
    let theme = crate::theme::current(cx);
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let ui = V2Ui { show_dropped: b.ui.show_dropped, expanded_done: &b.ui.expanded_done, home: home.as_deref(), now: super::now() };
    let agents = |id: CardId| live.get(&id).map(|v| v.iter().map(|(a, d, _)| (a.clone(), *d)).collect()).unwrap_or_default();
    v2_model::build(snap, filter(b, snap), &ui, &agents, &accents(&theme.ui))
}

/// This frame's board for the pane's view state.
pub fn model(b: &BoardPane, cx: &gpui::App) -> BoardV2 {
    if cx.try_global::<BoardState>().is_none() {
        return BoardV2::default();
    }
    let snap = b.visible_snapshot(cx);
    let live = live_agents(&snap, cx);
    model_with(b, &snap, &live, cx)
}

pub fn render(ws: &Workspace, pane: PaneId, b: &BoardPane, window: &Window, cx: &mut Context<Workspace>) -> AnyElement {
    let theme = crate::theme::current(cx);
    let k = Colors::new(&theme.ui);
    let snapshot = b.visible_snapshot(cx);
    let live = if cx.try_global::<BoardState>().is_some() { live_agents(&snapshot, cx) } else { LiveAgents::new() };
    let model = model_with(b, &snapshot, &live, cx);
    let notice = cx.global::<BoardState>().notice.clone();
    let active = filter(b, &snapshot);

    // Chips: 全部, each project (with its color), 显示已放弃.
    let mut chips = div().flex().flex_wrap().gap(px(6.)).items_center();
    chips = chips.child(div().mr_2().font_weight(FontWeight::BOLD).text_size(px(15.)).child(crate::i18n::text("项目看板", "Project Board")));
    chips = chips.child(chip("board-chip-all", RectId::BoardChip(0), None, crate::i18n::text("全部项目", "All Projects").into(), active == Filter::All, &k, cx.listener(move |ws, _, _, cx| ws.board_set_filter(pane, Filter::All, cx))));
    for p in &snapshot.projects {
        let id = p.id;
        let color = project_color(p, &theme.ui);
        chips = chips.child(chip(("board-chip", id as usize), RectId::BoardChip(id), Some(color), p.name.clone().into(), active == Filter::Project(id), &k, cx.listener(move |ws, _, _, cx| ws.board_set_filter(pane, Filter::Project(id), cx))));
    }
    // 「新完成（未读）M」: while there is something unread, or while it is the filter (so it can be turned off).
    if model.unread_total > 0 || active == Filter::Unread {
        let label = if crate::i18n::english() { format!("Newly done (unread) {}", model.unread_total) } else { format!("新完成（未读）{}", model.unread_total) };
        let next = if active == Filter::Unread { Filter::All } else { Filter::Unread };
        chips = chips.child(chip("board-chip-unread", RectId::BoardChipUnread, Some(k.accent), label.into(), active == Filter::Unread, &k, cx.listener(move |ws, _, _, cx| ws.board_set_filter(pane, next, cx))));
    }
    chips = chips.child(chip(
        "board-chip-dropped",
        RectId::BoardChip(-1),
        None,
        crate::i18n::text("显示已放弃", "Show Dropped").into(),
        b.ui.show_dropped,
        &k,
        cx.listener(move |ws, _, _, cx| ws.board_toggle_dropped(pane, cx)),
    ));
    chips = chips.child(chip(
        "board-chip-add-project",
        RectId::BoardAddProject,
        None,
        add_project_label(),
        b.ui.add_project.is_some(),
        &k,
        cx.listener(move |ws, _, window, cx| ws.board_open_add_project(pane, window, cx)),
    ));
    if model.unread_total > 0 {
        chips = chips.child(div().flex_1()).child(
            div()
                .id("board-mark-all-read")
                .relative()
                .children(rects::recorder(RectId::BoardMarkAllRead))
                .px(px(10.))
                .py(px(3.))
                .rounded(px(4.))
                .text_color(k.accent)
                .cursor_pointer()
                .hover(|st| st.bg(with_alpha_h(k.accent, 0.12)))
                .child(crate::i18n::text("全部标为已读", "Mark All as Read"))
                .on_click(cx.listener(move |ws, _, _, cx| ws.board_mark_all_read(pane, cx))),
        );
    }

    // The page's width as laid out (the task-card columns follow it from the next frame on).
    let width = b.map_width.clone();
    let measure = canvas(
        move |bounds, window, _| {
            let w = f32::from(bounds.size.width);
            if (width.get() - w).abs() > 0.5 {
                width.set(w);
                window.on_next_frame(|window, _| window.refresh());
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    // The page's padding (px_3 on both sides) is not content.
    let cols = v2_model::columns((b.map_width.get() - 24.).max(0.));

    let mut map = div().id(("board-map", pane as usize)).relative().flex_1().min_h_0().overflow_y_scroll().track_scroll(&b.scroll).px_3().pb_3().flex().flex_col().gap(px(18.)).child(measure);
    if snapshot.projects.is_empty() {
        map = map.child(div().pt_3().text_color(k.faint).child(crate::i18n::text(
            "看板还是空的。在项目目录里运行 gilvt board add \"任务名\" --task，或者让 Agent 用 gilvt board 记录计划。",
            "The board is empty. Run gilvt board add \"Task\" --task in a project directory, or let an agent record its plan with gilvt board.",
        )));
        if b.ui.add_project.is_none() {
            map = map.child(
                div()
                    .id("board-empty-add-project")
                    .mt_2().w(px(120.)).text_center()
                    .px(px(10.))
                    .py(px(3.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(k.border)
                    .bg(k.raised)
                    .cursor_pointer()
                    .hover(|st| st.text_color(k.accent).border_color(k.accent))
                    .child(add_project_label())
                    .on_click(cx.listener(move |ws, _, window, cx| ws.board_open_add_project(pane, window, cx))),
            );
        }
    } else {
        let resume = resume_targets(&snapshot, cx);
        map = map.child(doing_section(pane, b, &model, &live, &resume, cols, &k, cx));
        for p in &model.projects {
            map = map.child(project_block(pane, b, p, cols, &k, cx));
        }
    }

    let mut main = div().flex_1().min_w_0().h_full().flex().flex_col().gap_2().child(div().px_3().pt_3().child(chips));
    if let Some(n) = notice {
        main = main.child(bar(n, &k));
    }
    if let Some(e) = &b.ui.error {
        main = main.child(bar(e.clone(), &k));
    }
    if let (Some(form), Some(fields)) = (&b.ui.add_project, &b.add_fields) {
        main = main.child(add_project_form(pane, form, fields, &k, cx));
    }
    if let Some(c) = &b.ui.confirm {
        main = main.child(confirm_bar(pane, c, &k, cx));
    }
    main = main.child(map);
    if let Some(p) = &b.ui.pending_delete {
        main = main.child(undo_bar(pane, &p.label, &k, cx));
    }

    let mut root = div()
        .id(("board", pane as usize))
        .track_focus(&b.focus)
        .size_full()
        .flex()
        .flex_row()
        .bg(k.bg)
        .text_color(k.text)
        .text_size(px(12.))
        .on_key_down(cx.listener(move |ws, e: &KeyDownEvent, _, cx| {
            if e.keystroke.key == "escape" {
                ws.board_close_menu(pane, cx);
                ws.board_answer_delete(pane, super::pending::DeleteChoice::Cancel, cx);
            }
        }))
        // Drops run before these (bubble order), so a drag released anywhere ends here.
        .on_mouse_up(MouseButton::Left, cx.listener(move |ws, _, _, cx| ws.board_drag_ended(pane, cx)))
        .on_mouse_up_out(MouseButton::Left, cx.listener(move |ws, _, _, cx| ws.board_drag_ended(pane, cx)))
        .on_drag_move(cx.listener(move |ws, e: &DragMoveEvent<DragState>, _, cx| {
            let d = e.drag(cx).clone();
            ws.board_drag_moved(pane, &d, cx);
        }))
        .child(main);
    crate::workspace::ensure_recap_commits(b, cx);
    if let Some((detail, missing)) = ws.board_detail(b, window.window_handle().window_id(), cx) {
        let dot = snapshot
            .projects
            .iter()
            .find(|p| p.loose.iter().any(|c| c.id == detail.id) || p.tasks.iter().any(|t| t.card.id == detail.id || t.changes.iter().any(|c| c.id == detail.id)))
            .map(|p| project_color(p, &theme.ui));
        root = root.child(super::detail_view::render(pane, b, &detail, missing, dot, cx));
    }
    if let Some(menu) = &b.ui.menu {
        root = root.child(menu_overlay(pane, menu, &snapshot, &k, &theme.ui, cx));
    }
    root.into_any_element()
}

/// Whether the board takes edits (a board written by a newer gilvt draws no delete buttons).
fn writable(cx: &gpui::App) -> bool {
    cx.try_global::<BoardState>().is_some_and(|s| s.access == gilvt_board::Access::ReadWrite)
}


fn chip(id: impl Into<gpui::ElementId>, rect: RectId, color: Option<Hsla>, label: SharedString, on: bool, k: &Colors, click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(3.))
        .rounded_full()
        .border_1()
        .border_color(if on { k.accent } else { k.rule })
        .bg(if on { k.chip_on } else { k.chip })
        .text_color(if on { k.text } else { k.dim })
        .cursor_pointer()
        .relative()
        .children(rects::recorder(rect))
        .children(color.map(|c| div().size(px(8.)).rounded_full().bg(c)))
        .child(label)
        .on_click(click)
        .into_any_element()
}

fn add_project_label() -> SharedString {
    crate::i18n::text("＋ 添加项目", "＋ Add Project").into()
}

/// The 「＋ 添加项目」 form above the map: directory (with 「选择文件夹…」) and first task; ⏎ adds, Esc cancels.
fn add_project_form(pane: PaneId, form: &super::AddProjectForm, fields: &super::AddProjectFields, k: &Colors, cx: &mut Context<Workspace>) -> AnyElement {
    let label = |text: &'static str| div().flex_none().text_color(k.dim).child(text);
    // RenameField has no mouse handling of its own: a click on the box moves the focus into it.
    let input = |rect: RectId, w: f32, field: gpui::Entity<crate::sidebar::rename::RenameField>| {
        let target = field.clone();
        div().relative().children(rects::recorder(rect)).w(px(w)).child(field).on_mouse_down(MouseButton::Left, move |_, window, cx| {
            let handle = gpui::Focusable::focus_handle(target.read(cx), cx);
            window.focus(&handle);
        })
    };
    let row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(label(crate::i18n::text("项目目录", "Directory")))
        .child(input(RectId::BoardAddProjectDir, 320., fields.dir.clone()))
        .child(
            div()
                .id("board-add-project-pick")
                .relative()
                .children(rects::recorder(RectId::BoardAddProjectPick))
                .px_2()
                .rounded(px(4.))
                .border_1()
                .border_color(k.border)
                .bg(k.raised)
                .cursor_pointer()
                .child(crate::i18n::text("选择文件夹…", "Choose Folder…"))
                .on_click(cx.listener(move |ws, _, window, cx| ws.board_pick_folder(pane, window, cx))),
        )
        .child(label(crate::i18n::text("第一个任务", "First task")))
        .child(input(RectId::BoardAddProjectTitle, 240., fields.title.clone()))
        .child(div().text_color(k.faint).child(crate::i18n::text("⏎ 添加 · Esc 取消", "⏎ to add · Esc to cancel")));
    div()
        .mx_3()
        .px_2()
        .py_2()
        .rounded(px(6.))
        .border_1()
        .border_color(k.rule)
        .flex()
        .flex_col()
        .gap_1()
        .child(row)
        .children(form.error.clone().map(|e| div().text_color(k.danger).child(e)))
        .into_any_element()
}

fn bar(text: String, k: &Colors) -> AnyElement {
    div().mx_3().px_2().py_1().rounded(px(4.)).bg(k.danger_bg).text_color(k.danger).child(text).into_any_element()
}

fn confirm_bar(pane: PaneId, c: &super::pending::Confirm, k: &Colors, cx: &mut Context<Workspace>) -> AnyElement {
    use super::pending::{Confirm, DeleteChoice};
    let button = |label: String, name: &'static str, rect: RectId, danger: bool, choice: DeleteChoice| {
        div()
            .id(name)
            .relative()
            .children(rects::recorder(rect))
            .px_2()
            .rounded(px(4.))
            .cursor_pointer()
            .border_1()
            .border_color(if danger { k.danger } else { k.border })
            .text_color(if danger { k.danger } else { k.text })
            .bg(k.raised)
            .whitespace_nowrap()
            .child(label)
            .on_click(cx.listener(move |ws, _, _, cx| ws.board_answer_delete(pane, choice, cx)))
    };
    let english = crate::i18n::english();
    let text = match c {
        Confirm::Card { id, title } if english => format!("Delete #{id} “{title}”? Its history goes with it."),
        Confirm::Card { id, title } => format!("删除 #{id}「{title}」？它的经过一并删除。"),
        Confirm::Task { id, title, .. } if english => format!("Delete task #{id} “{title}”?"),
        Confirm::Task { id, title, .. } => format!("删除任务 #{id}「{title}」？"),
        Confirm::Project { name, tasks, stations, .. } if english => {
            format!("Remove “{name}” from the board? Its {tasks} tasks, {stations} stations and their history are deleted. The code in the repository is not touched.")
        }
        Confirm::Project { name, tasks, stations, .. } => format!("从看板移除「{name}」？会删掉它的 {tasks} 个任务、{stations} 个站和经过。不会动仓库里的代码。"),
    };
    let mut bar = div().mx_3().px_2().py_1().rounded(px(4.)).bg(k.danger_bg).flex().items_center().gap_2().child(div().flex_1().text_color(k.danger).child(text));
    bar = match c {
        Confirm::Card { .. } => bar.child(button(crate::i18n::text("删除", "Delete").into(), "board-delete-yes", RectId::BoardConfirmYes, true, DeleteChoice::Delete)),
        Confirm::Task { n, .. } => {
            let all = if english { format!("Delete with its {n} stations") } else { format!("连同 {n} 个站一起删除") };
            bar.child(button(all, "board-delete-yes", RectId::BoardConfirmYes, true, DeleteChoice::Delete)).child(button(
                crate::i18n::text("只删任务，站移到未分组", "Task only, stations to Ungrouped").into(),
                "board-delete-task-only",
                RectId::BoardConfirmTaskOnly,
                false,
                DeleteChoice::TaskOnly,
            ))
        }
        Confirm::Project { .. } => bar.child(button(crate::i18n::text("移除", "Remove").into(), "board-delete-yes", RectId::BoardConfirmYes, true, DeleteChoice::Delete)),
    };
    bar.child(button(crate::i18n::text("取消", "Cancel").into(), "board-delete-no", RectId::BoardConfirmNo, false, DeleteChoice::Cancel)).into_any_element()
}

/// 「已删除 #12 · 撤销」 under the map while a delete waits out its undo window.
fn undo_bar(pane: PaneId, label: &str, k: &Colors, cx: &mut Context<Workspace>) -> AnyElement {
    div()
        .mx_3()
        .mb_2()
        .px_3()
        .py_1()
        .rounded(px(6.))
        .border_1()
        .border_color(k.border)
        .bg(k.raised)
        .flex()
        .items_center()
        .gap_2()
        .child(div().text_color(k.dim).child(label.to_string()))
        .child(div().text_color(k.faint).child("·"))
        .child(
            div()
                .id("board-undo")
                .relative()
                .children(rects::recorder(RectId::BoardUndo))
                .text_color(k.accent)
                .cursor_pointer()
                .hover(|st| st.underline())
                .child(crate::i18n::text("撤销", "Undo"))
                .on_click(cx.listener(move |ws, _, _, cx| ws.board_undo_delete(pane, cx))),
        )
        .into_any_element()
}

/// A small red-on-hover delete button (station ×, task line trash).
fn delete_button(id: SharedString, rect: RectId, glyph: &'static str, k: &Colors) -> gpui::Stateful<gpui::Div> {
    let danger = k.danger;
    div()
        .id(id)
        .relative()
        .children(rects::recorder(rect))
        .flex_none()
        .min_w(px(18.))
        .h(px(18.))
        .px(px(3.))
        .rounded(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.))
        .text_color(k.faint)
        .bg(k.raised)
        .border_1()
        .border_color(k.rule)
        .cursor_pointer()
        .hover(move |st| st.text_color(danger).border_color(danger))
        .child(glyph)
}

/// The inline field when it edits `what`.
fn field_for(b: &BoardPane, what: &Editing) -> Option<AnyElement> {
    // Renames sit inside a flex-row head (bounded); the add fields and notes take their own full-width row.
    let full = matches!(what, Editing::AddTask { .. } | Editing::AddStation { .. } | Editing::Notes(_));
    let rec = match what {
        Editing::AddTask { project } => rects::recorder(RectId::BoardAddTaskField(*project)),
        _ => None,
    };
    b.field.as_ref().filter(|f| &f.0 == what).map(|f| div().relative().children(rec).when(full, |d| d.w_full()).when(!full, |d| d.w(px(180.))).child(f.1.clone()).into_any_element())
}

fn project_color(p: &gilvt_board::ProjectView, ui: &gilvt_theme::UiColors) -> Hsla {
    p.color.as_deref().and_then(parse_hex).unwrap_or_else(|| accent_for(p.id, &accents(ui)))
}

/// `items` in rows of `cols` equal columns (the last row padded with empty cells so widths stay equal).
fn grid(cols: usize, items: Vec<AnyElement>) -> AnyElement {
    let cols = cols.max(1);
    let mut out = div().flex().flex_col().gap(px(GAP));
    let mut it = items.into_iter().peekable();
    while it.peek().is_some() {
        let mut row = div().flex().items_start().gap(px(GAP));
        for _ in 0..cols {
            let cell = div().flex_1().min_w_0().flex().flex_col();
            row = row.child(match it.next() {
                Some(e) => cell.child(e),
                None => cell,
            });
        }
        out = out.child(row);
    }
    out.into_any_element()
}

fn section_title(text: String, k: &Colors) -> gpui::Div {
    div().font_weight(FontWeight::BOLD).text_size(px(13.)).text_color(k.dim).child(text)
}

/// A linked session's state word (the dot's meaning).
fn agent_word(d: AgentDot) -> &'static str {
    match d {
        AgentDot::Idle => crate::i18n::text("空闲", "Idle"),
        AgentDot::Running => crate::i18n::text("运行中", "Running"),
        AgentDot::NeedsYou => crate::i18n::text("等你", "Needs you"),
        AgentDot::Error => crate::i18n::text("出错", "Error"),
        AgentDot::Done => crate::i18n::text("完成", "Done"),
    }
}

/// 「正在进行 N」 and a card per doing station (or one grey line without any).
#[allow(clippy::too_many_arguments)]
fn doing_section(pane: PaneId, b: &BoardPane, m: &BoardV2, live: &LiveAgents, resume: &HashMap<CardId, SessionRef>, cols: usize, k: &Colors, cx: &mut Context<Workspace>) -> AnyElement {
    let title = if crate::i18n::english() { format!("In Progress {}", m.doing.len()) } else { format!("正在进行 {}", m.doing.len()) };
    let mut sec = div().flex().flex_col().gap(px(10.)).child(section_title(title, k));
    if m.doing.is_empty() {
        return sec.child(div().text_color(k.faint).child(crate::i18n::text("现在没有进行中的事项", "Nothing is in progress right now"))).into_any_element();
    }
    let cards = m.doing.iter().map(|d| doing_card(pane, b, d, live.get(&d.station).map(Vec::as_slice).unwrap_or(&[]), resume.get(&d.station), k, cx)).collect();
    sec = sec.child(grid(cols, cards));
    sec.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn doing_card(pane: PaneId, b: &BoardPane, d: &DoingCard, live: &[(String, AgentDot, PaneId)], resume: Option<&SessionRef>, k: &Colors, cx: &mut Context<Workspace>) -> AnyElement {
    let ui = crate::theme::current(cx).ui.clone();
    let id = d.station;
    let selected = b.ui.selected == Some(id);
    let task = match d.task {
        Some(t) => format!("#{t} {}", d.task_title),
        None => d.task_title.clone(),
    };
    let project = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .child(div().flex_none().size(px(8.)).rounded_full().bg(d.color))
        .child(div().font_weight(FontWeight::BOLD).child(d.project_name.clone()))
        .child(div().text_size(px(11.)).text_color(k.faint).child(d.path_short.clone()));
    let mut foot = div().flex().flex_wrap().items_center().gap(px(10.)).text_size(px(11.)).text_color(k.dim);
    if live.is_empty() {
        foot = foot.child(div().text_color(k.faint).child(crate::i18n::text("没有运行中的会话", "No running session")));
    }
    for (agent, dot, _) in live {
        let color = dot.mark().map(|m| hsla(m.color(&ui))).unwrap_or(k.idle_dot);
        foot = foot.child(div().flex().items_center().gap(px(4.)).child(div().size(px(7.)).rounded_full().bg(color)).child(format!("{agent} · {}", agent_word(*dot))));
    }
    if let Some(&(_, _, target)) = live.first() {
        foot = foot.child(div().flex_1()).child(
            div()
                .id(("board-doing-jump", id as usize))
                .relative()
                .children(rects::recorder(RectId::BoardDoingJump(id)))
                .px(px(8.))
                .py(px(2.))
                .rounded(px(6.))
                .border_1()
                .border_color(k.accent)
                .text_color(k.accent)
                .cursor_pointer()
                .hover(|st| st.bg(with_alpha_h(k.accent, 0.15)))
                .child(crate::i18n::text("跳到会话", "Go to Session"))
                .on_click(cx.listener(move |ws, _, _, cx| {
                    cx.stop_propagation();
                    ws.board_jump(target, cx)
                })),
        );
    }
    if let Some(r) = resume.filter(|_| live.is_empty()).cloned() {
        foot = foot.child(div().flex_1()).child(
            div()
                .id(("board-doing-resume", id as usize))
                .relative()
                .children(rects::recorder(RectId::BoardDoingResume(id)))
                .px(px(8.))
                .py(px(2.))
                .rounded(px(6.))
                .border_1()
                .border_color(k.accent)
                .text_color(k.accent)
                .cursor_pointer()
                .hover(|st| st.bg(with_alpha_h(k.accent, 0.15)))
                .child(crate::i18n::text("恢复会话", "Resume Session"))
                .on_click(cx.listener(move |ws, _, window, cx| {
                    cx.stop_propagation();
                    ws.board_resume(pane, &r, window, cx)
                })),
        );
    }
    div()
        .id(("board-doing", id as usize))
        .relative()
        .children(rects::recorder(RectId::BoardDoingCard(id)))
        .flex()
        .flex_col()
        .gap(px(6.))
        .p(px(PAD))
        .rounded(px(RADIUS))
        .border_1()
        .border_color(if selected { k.accent } else { with_alpha_h(k.accent, 0.45) })
        .bg(with_alpha_h(k.accent, 0.08))
        .cursor_pointer()
        .child(project)
        .child(div().text_color(k.dim).child(task))
        .child(div().font_weight(FontWeight::BOLD).text_size(px(14.)).line_height(px(20.)).child(d.title.clone()))
        .child(div().my(px(2.)).h(px(1.)).bg(with_alpha_h(k.accent, 0.25)))
        .child(foot)
        .on_click(cx.listener(move |ws, _, window, cx| ws.board_select(pane, id, window, cx)))
        .on_mouse_down(MouseButton::Right, cx.listener(move |ws, e: &MouseDownEvent, _, cx| ws.board_open_menu(pane, BoardMenu::Station { id, at: e.position }, cx)))
        .into_any_element()
}

/// The small label after a project's name telling where the name came from (none when the user set it).
fn name_source_label(s: NameSource) -> Option<&'static str> {
    match s {
        NameSource::User => None,
        NameSource::Agent => Some(crate::i18n::text("Agent 命名", "Named by agent")),
        NameSource::Readme => Some("README"),
        NameSource::Dir => Some(crate::i18n::text("目录名", "Folder name")),
    }
}

fn project_block(pane: PaneId, b: &BoardPane, p: &ProjectBlock, cols: usize, k: &Colors, cx: &mut Context<Workspace>) -> AnyElement {
    let id = p.id;
    let mut head = div()
        .id(("board-project", id as usize))
        .relative()
        .children(rects::recorder(RectId::BoardProject(id)))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .pb(px(6.))
        .border_b_1()
        .border_color(k.rule)
        .child(div().flex_none().size(px(10.)).rounded_full().bg(if p.missing { k.faint } else { p.color }))
        .on_mouse_down(MouseButton::Right, cx.listener(move |ws, e: &MouseDownEvent, _, cx| ws.board_open_menu(pane, BoardMenu::Project { id, at: e.position }, cx)));
    head = match field_for(b, &Editing::RenameProject(id)) {
        Some(f) => head.child(f),
        None => head.child(div().font_weight(FontWeight::BOLD).text_size(px(14.)).text_color(if p.missing { k.faint } else { k.text }).child(p.name.clone())),
    };
    if let Some(label) = name_source_label(p.name_source) {
        head = head.child(div().px(px(6.)).rounded(px(4.)).bg(k.chip).text_size(px(10.5)).text_color(k.faint).child(label));
    }
    head = head.child(div().text_size(px(11.)).text_color(k.faint).child(p.path_short.clone()));
    if p.missing {
        head = head.child(div().text_color(k.faint).child(crate::i18n::text("目录不存在", "Directory not found")));
    }
    let counts = if crate::i18n::english() { format!("Done {} / {} · {} in progress", p.done, p.total, p.doing) } else { format!("完成 {} / {} · 进行中 {}", p.done, p.total, p.doing) };
    head = head.child(div().text_size(px(11.)).text_color(k.dim).child(counts)).child(div().flex_1());
    let add_task = Editing::AddTask { project: id };
    let add_task_field = field_for(b, &add_task);
    if add_task_field.is_none() {
        head = head.child(div()
            .id(("board-add-task", id as usize))
            .relative()
            .children(rects::recorder(RectId::BoardAddTask(id)))
            .text_color(k.faint)
            .cursor_pointer()
            .hover(|st| st.text_color(k.accent))
            .child(crate::i18n::text("＋ 新任务", "＋ New Task"))
            .on_click(cx.listener(move |ws, _, window, cx| ws.board_begin_edit(pane, add_task.clone(), String::new(), window, cx))));
    }
    let mut sec = div().flex().flex_col().gap(px(10.)).when(p.missing, |d| d.opacity(0.6)).child(head);
    // The inline field is a full-width row under the head, not squeezed into it.
    if let Some(f) = add_task_field {
        sec = sec.child(f);
    }
    if !p.tasks.is_empty() {
        let cards = p.tasks.iter().map(|t| task_card(pane, b, p, t, k, cx)).collect();
        sec = sec.child(grid(cols, cards));
    } else if p.done_tasks.is_empty() {
        sec = sec.child(div().text_color(k.faint).child(crate::i18n::text("还没有任务", "No tasks yet")));
    }
    if !p.done_tasks.is_empty() {
        sec = sec.child(done_tasks(pane, b, p, k, cx));
    }
    sec.into_any_element()
}

/// 「▾ 已完成的任务 K」 and, when open, a faded row per finished task.
fn done_tasks(pane: PaneId, b: &BoardPane, p: &ProjectBlock, k: &Colors, cx: &mut Context<Workspace>) -> AnyElement {
    let id = p.id;
    let open = b.ui.done_tasks_open.contains(&id);
    let n = p.done_tasks.len();
    let label = if crate::i18n::english() { format!("{} Finished tasks {n}", if open { "▾" } else { "▸" }) } else { format!("{} 已完成的任务 {n}", if open { "▾" } else { "▸" }) };
    let toggle = div()
        .id(("board-done-tasks", id as usize))
        .relative()
        .children(rects::recorder(RectId::BoardDoneTasksToggle(id)))
        .text_color(k.dim)
        .cursor_pointer()
        .hover(|st| st.text_color(k.accent))
        .child(label)
        .on_click(cx.listener(move |ws, _, _, cx| ws.board_toggle_done_tasks(pane, id, cx)));
    let mut list = div().flex().flex_col().gap(px(4.)).child(toggle);
    if open {
        let green = hsla(crate::theme::current(cx).ui.done.ring);
        let now = super::now();
        for t in &p.done_tasks {
            let tid = t.id;
            let meta = if crate::i18n::english() { format!("{} stations", t.stations) } else { format!("{} 站", t.stations) };
            let meta = if t.done_at > 0 { format!("{meta} · {}", v2_model::date(t.done_at, now)) } else { meta };
            list = list.child(
                div()
                    .id(("board-done-task", tid as usize))
                    .relative()
                    .children(rects::recorder(RectId::BoardDoneTask(tid)))
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .opacity(0.65)
                    .cursor_pointer()
                    .when(b.ui.selected == Some(tid), |d| d.bg(k.chip_on))
                    .hover(|st| st.bg(k.chip))
                    .on_click(cx.listener(move |ws, _, window, cx| ws.board_select(pane, tid, window, cx)))
                    .child(div().flex_none().text_color(green).child("✓"))
                    .child(div().flex_1().min_w_0().child(format!("#{tid} {}", t.title)))
                    .child(div().flex_none().text_size(px(11.)).text_color(k.faint).child(meta))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |ws, e: &MouseDownEvent, _, cx| ws.board_open_menu(pane, BoardMenu::Station { id: tid, at: e.position }, cx))),
            );
        }
    }
    list.into_any_element()
}

fn task_card(pane: PaneId, b: &BoardPane, p: &ProjectBlock, t: &TaskCard, k: &Colors, cx: &mut Context<Workspace>) -> AnyElement {
    let task = t.id;
    let slot = task.unwrap_or(0);
    let key = task.unwrap_or_else(|| v2_model::loose_key(p.id));
    let title = match task {
        Some(i) => format!("#{i} {}", t.title),
        None => t.title.clone(),
    };
    let mut head = div().flex().items_start().gap(px(6.));
    head = match task.and_then(|i| field_for(b, &Editing::RenameCard(i))) {
        Some(f) => head.child(f),
        None => {
            let mut name = div().id(SharedString::from(format!("board-task-title-{}-{slot}", p.id))).flex_1().min_w_0().font_weight(FontWeight::BOLD).text_size(px(13.)).line_height(px(18.)).child(title);
            if let Some(i) = task {
                // The task's own menu (status, rename, delete), as on a station.
                name = name
                    .relative()
                    .children(rects::recorder(RectId::BoardLineName(i)))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |ws, e: &MouseDownEvent, _, cx| ws.board_open_menu(pane, BoardMenu::Station { id: i, at: e.position }, cx)));
            }
            head.child(name)
        }
    };
    if t.unread > 0 {
        let text = if crate::i18n::english() { format!("{} new", t.unread) } else { format!("新完成 {}", t.unread) };
        head = head.child(div().flex_none().px(px(6.)).rounded_full().bg(with_alpha_h(k.accent, 0.15)).text_size(px(11.)).text_color(k.accent).child(text));
    }
    if let Some(i) = task.filter(|i| b.ui.hover_task == Some(*i) && writable(cx)) {
        let line_title = t.title.clone();
        head = head.child(delete_button(SharedString::from(format!("board-line-delete-{i}")), RectId::BoardLineDelete(i), crate::i18n::text("删除", "Delete"), k).on_click(cx.listener(move |ws, _, _, cx| {
            cx.stop_propagation();
            ws.board_ask_delete(pane, i, line_title.clone(), cx)
        })));
    }
    let share = if t.total == 0 { 0. } else { t.done as f32 / t.total as f32 };
    let green = hsla(crate::theme::current(cx).ui.done.ring);
    let progress = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().flex_1().h(px(4.)).rounded_full().bg(with_alpha_h(k.rule, 0.8)).child(div().h_full().w(relative(share)).rounded_full().bg(green)))
        .child(div().flex_none().text_size(px(11.)).text_color(k.faint).child(format!("{}/{}", t.done, t.total)));
    let mut card = div()
        .id(SharedString::from(format!("board-task-{}-{slot}", p.id)))
        .relative()
        .children(rects::recorder(RectId::BoardLine(p.id, slot)))
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(PAD))
        .rounded(px(RADIUS))
        .border_1()
        .border_color(k.rule)
        .bg(k.raised)
        .child(head)
        .child(progress);
    let n = t.done_stations.len();
    if n > 0 {
        let label = match (crate::i18n::english(), t.expanded) {
            (true, true) => format!("▾ ✓ {n} done · click to fold"),
            (true, false) => format!("▸ ✓ {n} done · click to expand"),
            (false, true) => format!("▾ ✓ 已完成 {n} 站 点击收起"),
            (false, false) => format!("▸ ✓ 已完成 {n} 站 点击展开"),
        };
        card = card.child(
            div()
                .id(SharedString::from(format!("board-done-toggle-{}-{slot}", p.id)))
                .relative()
                .children(rects::recorder(RectId::BoardDoneToggle(p.id, slot)))
                .text_size(px(11.5))
                .text_color(green)
                .cursor_pointer()
                .hover(|st| st.underline())
                .child(label)
                .on_click(cx.listener(move |ws, _, _, cx| ws.board_toggle_done(pane, key, cx))),
        );
    }
    let rows: Vec<&StationRow> = if t.expanded { t.done_stations.iter().chain(t.open_stations.iter()).collect() } else { t.open_stations.iter().collect() };
    if !rows.is_empty() {
        let last = rows.len() - 1;
        let mut list = div().flex().flex_col();
        for (i, s) in rows.into_iter().enumerate() {
            list = list.child(station_row(pane, b, s, task, i == last, k, cx));
        }
        card = card.child(list);
    }
    let add = Editing::AddStation { project: p.id, task };
    card = card.child(match field_for(b, &add) {
        Some(f) => f,
        None => div()
            .id(SharedString::from(format!("board-add-station-{}-{slot}", p.id)))
            .relative()
            .children(rects::recorder(RectId::BoardAddStation(p.id, slot)))
            .text_color(k.faint)
            .cursor_pointer()
            .hover(|st| st.text_color(k.accent))
            .child(crate::i18n::text("＋ 加一站", "＋ Add Station"))
            .on_click(cx.listener(move |ws, _, window, cx| ws.board_begin_edit(pane, add.clone(), String::new(), window, cx)))
            .into_any_element(),
    });
    let drop_line = k.accent;
    card = card
        .drag_over::<DragState>(move |st, _, _, _| st.border_color(drop_line))
        .on_drop(cx.listener(move |ws, d: &DragState, _, cx| ws.board_drop(pane, d, task, None, cx)));
    if let Some(i) = task {
        card = card.on_hover(cx.listener(move |ws, on: &bool, _, cx| ws.board_hover(pane, i, true, *on, cx)));
    }
    card.into_any_element()
}

/// One station of a task card: status dot on a rail, the full title, the small line under it.
fn station_row(pane: PaneId, b: &BoardPane, s: &StationRow, task: Option<CardId>, last: bool, k: &Colors, cx: &mut Context<Workspace>) -> AnyElement {
    let id = s.id;
    let ui = crate::theme::current(cx).ui.clone();
    let sc = status_color(s.status, &ui);
    let selected = b.ui.selected == Some(id);
    let mut dot = div().flex_none().mt(px(4.)).size(px(10.)).rounded_full().border_2().border_color(sc);
    if matches!(s.status, Status::Done | Status::Doing) {
        dot = dot.bg(sc);
    }
    // A doing station breathes: a ring growing and fading out (a still glow when Reduce motion is on).
    let dot: AnyElement = if s.status != Status::Doing {
        dot.into_any_element()
    } else if crate::native::reduce_motion() {
        dot.shadow(vec![BoxShadow { color: with_alpha_h(sc, 0.35), offset: point(px(0.), px(0.)), blur_radius: px(3.), spread_radius: px(2.) }]).into_any_element()
    } else {
        dot.with_animation(("board-pulse", id as usize), Animation::new(PULSE).repeat(), move |el, t| {
            el.shadow(vec![BoxShadow { color: with_alpha_h(sc, 0.6 * (1. - t)), offset: point(px(0.), px(0.)), blur_radius: px(2.), spread_radius: px(6. * t) }])
        })
        .into_any_element()
    };
    let rail = div().w(px(2.)).flex_1().mt(px(3.)).bg(if last { with_alpha_h(k.rule, 0.) } else { with_alpha_h(k.rule, 0.9) });
    let left = div().flex_none().w(px(12.)).flex().flex_col().items_center().child(dot).child(rail);
    let title_color = match s.status {
        Status::Doing => k.text,
        Status::Dropped => k.faint,
        _ if selected => k.text,
        _ => k.dim,
    };
    let mut title = div().flex_1().min_w_0().line_height(px(18.)).text_color(title_color).child(s.title.clone());
    if s.status == Status::Doing {
        title = title.font_weight(FontWeight::BOLD);
    }
    if s.status == Status::Dropped {
        title = title.line_through();
    }
    let mut title_row = div().flex().items_start().gap(px(4.)).child(title);
    if s.unread {
        title_row = title_row.child(div().flex_none().mt(px(6.)).size(px(6.)).rounded_full().bg(k.accent));
    }
    let right = div().flex_1().min_w_0().pb(px(if last { 0. } else { 8. })).flex().flex_col().gap(px(1.)).child(title_row).child(div().text_size(px(11.)).text_color(k.faint).child(s.sub.clone()));
    let close = (b.ui.hover_station == Some(id) && writable(cx)).then(|| {
        let title = s.title.clone();
        delete_button(SharedString::from(format!("board-station-delete-{id}")), RectId::BoardStationDelete(id), "×", k).absolute().top(px(2.)).right(px(2.)).on_click(cx.listener(move |ws, _, _, cx| {
            cx.stop_propagation();
            ws.board_ask_delete(pane, id, title.clone(), cx)
        }))
    });
    let title = s.title.clone();
    let drop_line = k.accent;
    let (on_bg, hover_bg) = (k.chip_on, k.chip);
    div()
        .id(("board-station", id as usize))
        .relative()
        .children(rects::recorder(RectId::BoardStation(id)))
        .flex()
        .gap(px(8.))
        .px(px(6.))
        .pt(px(3.))
        .rounded(px(6.))
        .when(selected, |d| d.bg(on_bg))
        .hover(move |st| st.bg(if selected { on_bg } else { hover_bg }))
        .cursor_pointer()
        .child(left)
        .child(right)
        .children(close)
        .on_hover(cx.listener(move |ws, on: &bool, _, cx| ws.board_hover(pane, id, false, *on, cx)))
        .on_click(cx.listener(move |ws, _, window, cx| ws.board_select(pane, id, window, cx)))
        .on_mouse_down(MouseButton::Right, cx.listener(move |ws, e: &MouseDownEvent, _, cx| ws.board_open_menu(pane, BoardMenu::Station { id, at: e.position }, cx)))
        .on_drag(DragState { card: id, title }, |d, _, _, cx| cx.new(|_| d.clone()))
        .drag_over::<DragState>(move |st, _, _, _| st.border_t_2().border_color(drop_line))
        .on_drop(cx.listener(move |ws, d: &DragState, _, cx| {
            cx.stop_propagation();
            ws.board_drop(pane, d, task, Some(id), cx);
        }))
        .into_any_element()
}

fn with_alpha_h(c: Hsla, a: f32) -> Hsla {
    Hsla { a, ..c }
}

/// A station status's fixed colour (spec 线路图): done green, doing accent, todo and dropped greys.
pub(crate) fn status_color(s: Status, ui: &gilvt_theme::UiColors) -> Hsla {
    match s {
        Status::Done => hsla(ui.done.ring),
        Status::Doing => hsla(ui.accent),
        Status::Todo => hsla(ui.text_3),
        Status::Dropped => hsla(ui.text_4),
    }
}


/// The right-click menu at the click.
fn menu_overlay(pane: PaneId, menu: &BoardMenu, snap: &gilvt_board::Snapshot, k: &Colors, ui: &gilvt_theme::UiColors, cx: &mut Context<Workspace>) -> AnyElement {
    let mut list = div()
        .id("board-menu")
        .occlude()
        .min_w(px(200.))
        .max_w(px(280.))
        .py(px(5.))
        .rounded(px(10.))
        .border_1()
        .border_color(k.border)
        .bg(k.raised)
        .shadow_xl()
        .text_size(px(12.5))
        .text_color(k.text)
        .on_mouse_down_out(cx.listener(move |ws, e: &MouseDownEvent, _, cx| {
            // The right click that opens a menu also reaches the one it replaces.
            if ws.board_menu_at(pane) != Some(e.position) {
                ws.board_close_menu(pane, cx);
            }
        }));
    let (hover, on_bg) = (k.chip, k.chip_on);
    // Ids stay fixed per action (status 0–3, rename 4, delete 5, start 6) so GUI cases can rely on them.
    let item = |i: usize, label: String, dot: Option<Hsla>, checked: bool, danger: bool| {
        div()
            .id(("board-menu-item", i))
            .relative()
            .children(rects::recorder(RectId::BoardMenuItem(i)))
            .flex()
            .items_center()
            .gap(px(8.))
            .mx(px(5.))
            .px(px(8.))
            .h(px(30.))
            .rounded(px(6.))
            .cursor_pointer()
            .when(checked, |d| d.bg(on_bg))
            .when(danger, |d| d.text_color(k.danger))
            // The current status row keeps its own (stronger) background under the pointer.
            .hover(move |s| s.bg(if checked { on_bg } else { hover }))
            .when_some(dot, |d, c| d.child(div().flex_none().size(px(8.)).rounded_full().bg(c)))
            .child(div().flex_1().whitespace_nowrap().child(label))
            .child(div().flex_none().w(px(12.)).text_color(k.accent).child(if checked { "✓" } else { "" }))
    };
    let sep = || div().mx(px(5.)).my(px(4.)).h(px(1.)).bg(k.rule);
    let header = |text: String| div().px(px(13.)).pt(px(3.)).pb(px(5.)).text_size(px(11.)).text_color(k.faint).overflow_hidden().text_ellipsis().whitespace_nowrap().child(text);
    let at = match *menu {
        BoardMenu::Station { id, at } => {
            let card = find_card(snap, id);
            let (title, status) = card.unwrap_or_default();
            list = list.child(header(format!("#{id} {title}")));
            let statuses = [
                (Status::Todo, crate::i18n::text("标为待做", "Mark To Do")),
                (Status::Doing, crate::i18n::text("标为进行中", "Mark Doing")),
                (Status::Done, crate::i18n::text("标为完成", "Mark Done")),
                (Status::Dropped, crate::i18n::text("放弃", "Drop")),
            ];
            for (i, (s, label)) in statuses.into_iter().enumerate() {
                list = list.child(item(i, label.into(), Some(status_color(s, ui)), status == Some(s), false).on_click(cx.listener(move |ws, _, _, cx| ws.board_set_status(pane, id, s, cx))));
            }
            list = list.child(sep());
            let current = title.clone();
            list = list.child(item(4, crate::i18n::text("改名…", "Rename…").into(), None, false, false).on_click(cx.listener(move |ws, _, window, cx| {
                ws.board_begin_edit(pane, Editing::RenameCard(id), current.clone(), window, cx)
            })));
            if status == Some(Status::Todo) {
                list = list.child(item(6, crate::i18n::text("新建 Agent 开始做", "Start in New Agent").into(), None, false, false).on_click(cx.listener(move |ws, _, window, cx| {
                    ws.board_close_menu(pane, cx);
                    ws.board_start_agent(pane, id, window, cx)
                })));
            }
            list = list.child(sep());
            list = list.child(item(5, crate::i18n::text("删除…", "Delete…").into(), None, false, true).on_click(cx.listener(move |ws, _, _, cx| ws.board_ask_delete(pane, id, title.clone(), cx))));
            at
        }
        BoardMenu::Project { id, at } => {
            let current = snap.projects.iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_default();
            list = list.child(header(current.clone()));
            list = list.child(item(0, crate::i18n::text("改名…", "Rename…").into(), None, false, false).on_click(cx.listener(move |ws, _, window, cx| {
                ws.board_begin_edit(pane, Editing::RenameProject(id), current.clone(), window, cx)
            })));
            list = list.child(sep());
            // A new id (7): 0–6 stay tied to the station menu's actions.
            list = list.child(item(7, crate::i18n::text("从看板移除…", "Remove from Board…").into(), None, false, true).on_click(cx.listener(move |ws, _, _, cx| ws.board_ask_delete_project(pane, id, cx))));
            at
        }
    };
    deferred(anchored().position(at).snap_to_window_with_margin(px(8.)).child(list)).with_priority(1).into_any_element()
}

/// A card's title and own status (a task summarised from its changes has none).
fn find_card(snap: &gilvt_board::Snapshot, id: CardId) -> Option<(String, Option<Status>)> {
    for p in &snap.projects {
        for t in &p.tasks {
            if t.card.id == id {
                return Some((t.card.title.clone(), Some(gilvt_board::task_status(t))));
            }
            if let Some(c) = t.changes.iter().find(|c| c.id == id) {
                return Some((c.title.clone(), c.status));
            }
        }
        if let Some(c) = p.loose.iter().find(|c| c.id == id) {
            return Some((c.title.clone(), c.status));
        }
    }
    None
}

/// The board menu's items as drawn: `(board-menu-item id, label)`, in order. Kept beside [`menu_overlay`] for DebugState.
pub(crate) fn menu_entries(menu: &BoardMenu, snap: &gilvt_board::Snapshot) -> Vec<(usize, String)> {
    match *menu {
        BoardMenu::Station { id, .. } => {
            let status = find_card(snap, id).and_then(|c| c.1);
            let mut v: Vec<(usize, String)> = vec![
                (0, crate::i18n::text("标为待做", "Mark To Do").into()),
                (1, crate::i18n::text("标为进行中", "Mark Doing").into()),
                (2, crate::i18n::text("标为完成", "Mark Done").into()),
                (3, crate::i18n::text("放弃", "Drop").into()),
                (4, crate::i18n::text("改名…", "Rename…").into()),
            ];
            if status == Some(Status::Todo) {
                v.push((6, crate::i18n::text("新建 Agent 开始做", "Start in New Agent").into()));
            }
            v.push((5, crate::i18n::text("删除…", "Delete…").into()));
            v
        }
        BoardMenu::Project { .. } => vec![(0, crate::i18n::text("改名…", "Rename…").into()), (7, crate::i18n::text("从看板移除…", "Remove from Board…").into())],
    }
}
