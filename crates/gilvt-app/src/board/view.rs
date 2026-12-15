//! Draws the 「◈ 看板」 tab inside a `Workspace` (spec §7.1, mockup option A): project chips on top, then per project
//! one horizontal line per task with its stations — filled = done, a larger glowing ring = doing (pulsing unless
//! Reduce motion is on), hollow and faded = todo.
//!
//! Layout: a row of [the map | the detail panel (`detail_view`)]; the map is a column of chips, bars and sections.

use std::time::Duration;

use gilvt_board::{CardId, Status};
use gpui::{
    anchored, deferred, div, point, prelude::*, px, relative, Animation, AnimationExt as _, AnyElement, BoxShadow, Context, DragMoveEvent, FontWeight, Hsla,
    KeyDownEvent, MouseButton, MouseDownEvent, SharedString, Window,
};

use super::line_model::{self, Line, LineModel, ProjectSection, Station};
use super::{BoardMenu, BoardPane, BoardState, DragState, Editing, LineKey};
use crate::debug_state::rects::{self, RectId};
use crate::pane_tree::PaneId;
use crate::theme::hsla;
use crate::workspace::Workspace;

/// A station's own width; `STATION_GAP` is split as padding on both sides so the rail runs unbroken across it.
const STATION_W: f32 = 140.;
const STATION_GAP: f32 = 24.;
/// The dot row's height (the doing ring's size); the rail is centred in it.
const DOT_ROW: f32 = 30.;
const STATION_PAD_TOP: f32 = 4.;
const NAME_W: f32 = 170.;
const PULSE: Duration = Duration::from_millis(1800);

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
    on_accent: Hsla,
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
            on_accent: hsla(ui.on_accent),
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

/// This frame's line map for the pane's view state.
pub fn model(b: &BoardPane, cx: &gpui::App) -> LineModel {
    let theme = crate::theme::current(cx);
    if cx.try_global::<BoardState>().is_none() {
        return LineModel::default();
    }
    let snapshot = b.visible_snapshot(cx);
    let live = |r: &gilvt_board::SessionRef| crate::workspace::board_live_dot(r, cx);
    line_model::build(&snapshot, b.ui.filter, b.ui.show_dropped, &live, &accents(&theme.ui))
}

pub fn render(ws: &Workspace, pane: PaneId, b: &BoardPane, window: &Window, cx: &mut Context<Workspace>) -> AnyElement {
    let theme = crate::theme::current(cx);
    let k = Colors::new(&theme.ui);
    let model = model(b, cx);
    let snapshot = b.visible_snapshot(cx);
    let notice = cx.global::<BoardState>().notice.clone();
    let motion = !crate::native::reduce_motion();

    // Chips: 全部, each project (with its color), 显示已放弃.
    let mut chips = div().flex().flex_wrap().gap(px(6.)).items_center();
    chips = chips.child(chip("board-chip-all", RectId::BoardChip(0), None, crate::i18n::text("全部项目", "All Projects").into(), model.filter.is_none(), &k, cx.listener(move |ws, _, _, cx| ws.board_set_filter(pane, None, cx))));
    for p in &snapshot.projects {
        let id = p.id;
        let color = model.projects.iter().find(|s| s.id == id).map(|s| s.color).unwrap_or_else(|| project_color(p, &theme.ui));
        chips = chips.child(chip(("board-chip", id as usize), RectId::BoardChip(id), Some(color), p.name.clone().into(), model.filter == Some(id), &k, cx.listener(move |ws, _, _, cx| ws.board_set_filter(pane, Some(id), cx))));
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

    let mut map = div().id(("board-map", pane as usize)).flex_1().min_h_0().overflow_y_scroll().track_scroll(&b.scroll).px_3().pb_3().flex().flex_col().gap_3();
    if model.projects.is_empty() {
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
    }
    for section in &model.projects {
        map = map.child(project_section(pane, b, section, motion, &k, window, cx));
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
    if let Some((detail, missing)) = ws.board_detail(b, window.window_handle().window_id(), cx) {
        let dot = snapshot
            .projects
            .iter()
            .find(|p| p.loose.iter().any(|c| c.id == detail.id) || p.tasks.iter().any(|t| t.card.id == detail.id || t.changes.iter().any(|c| c.id == detail.id)))
            .map(|p| model.projects.iter().find(|s| s.id == p.id).map(|s| s.color).unwrap_or_else(|| project_color(p, &theme.ui)));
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

fn project_color(p: &gilvt_board::ProjectView, ui: &gilvt_theme::UiColors) -> Hsla {
    let snap = gilvt_board::Snapshot { projects: vec![gilvt_board::ProjectView { tasks: Vec::new(), loose: Vec::new(), ..p.clone() }] };
    line_model::build(&snap, None, false, &|_| None, &accents(ui)).projects.first().map(|s| s.color).unwrap_or(line_model::GREY)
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
    b.field.as_ref().filter(|f| &f.0 == what).map(|f| div().w(px(180.)).child(f.1.clone()).into_any_element())
}

fn project_section(pane: PaneId, b: &BoardPane, s: &ProjectSection, motion: bool, k: &Colors, window: &Window, cx: &mut Context<Workspace>) -> AnyElement {
    let id = s.id;
    let name = s.name.clone();
    let mut head = div()
        .id(("board-project", id as usize))
        .relative()
        .children(rects::recorder(RectId::BoardProject(id)))
        .flex()
        .items_center()
        .gap_2()
        .pt_2()
        .pb_1()
        .border_b_1()
        .border_color(k.rule)
        .child(div().size(px(10.)).rounded_full().bg(if s.missing { k.faint } else { s.color }))
        .on_mouse_down(MouseButton::Right, cx.listener(move |ws, e: &MouseDownEvent, _, cx| ws.board_open_menu(pane, BoardMenu::Project { id, at: e.position }, cx)));
    head = match field_for(b, &Editing::RenameProject(id)) {
        Some(f) => head.child(f),
        None => head.child(div().font_weight(FontWeight::BOLD).text_size(px(13.)).text_color(if s.missing { k.faint } else { k.text }).child(name)),
    };
    if s.missing {
        head = head.child(div().text_color(k.faint).child(crate::i18n::text("目录不存在", "Directory not found")));
    }
    let mut sec = div().flex().flex_col().when(s.missing, |d| d.opacity(0.6)).child(head);
    for line in &s.lines {
        sec = sec.child(line_row(pane, b, s, line, motion, k, window, cx));
    }
    let add_task = Editing::AddTask { project: id };
    sec = sec.child(match field_for(b, &add_task) {
        Some(f) => div().py_1().child(f).into_any_element(),
        None => div()
            .id(("board-add-task", id as usize))
            .py_1()
            .text_color(k.faint)
            .cursor_pointer()
            .hover(|st| st.text_color(k.accent))
            .child(crate::i18n::text("＋ 新任务", "＋ New Task"))
            .on_click(cx.listener(move |ws, _, window, cx| ws.board_begin_edit(pane, add_task.clone(), String::new(), window, cx)))
            .into_any_element(),
    });
    sec.into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn line_row(pane: PaneId, b: &BoardPane, s: &ProjectSection, line: &Line, motion: bool, k: &Colors, _window: &Window, cx: &mut Context<Workspace>) -> AnyElement {
    let key: LineKey = (s.id, line.task);
    let task = line.task;
    let title = match task {
        Some(t) => format!("#{t} {}", line.title),
        None => line.title.clone(),
    };
    let mut name = div().id(SharedString::from(format!("board-line-name-{}-{}", s.id, line_slot(task)))).w(px(NAME_W)).flex_none().flex().flex_col().overflow_hidden();
    let mut title_row = div().flex().items_center().gap(px(4.)).child(div().flex_1().min_w_0().font_weight(FontWeight::BOLD).whitespace_nowrap().overflow_hidden().text_ellipsis().child(title));
    if let Some(t) = task.filter(|t| b.ui.hover_task == Some(*t) && writable(cx)) {
        let line_title = line.title.clone();
        title_row = title_row.child(
            delete_button(SharedString::from(format!("board-line-delete-{t}")), RectId::BoardLineDelete(t), crate::i18n::text("删除", "Delete"), k).on_click(cx.listener(move |ws, _, _, cx| {
                cx.stop_propagation();
                ws.board_ask_delete(pane, t, line_title.clone(), cx)
            })),
        );
    }
    name = match task.and_then(|t| field_for(b, &Editing::RenameCard(t))) {
        Some(f) => name.child(f),
        None => name.child(title_row),
    };
    name = name.child(div().text_size(px(11.)).text_color(k.faint).child(format!("{} · {}/{}", s.name, line.done, line.total)));
    // Progress under the name: green share of done stations.
    let share = if line.total == 0 { 0. } else { line.done as f32 / line.total as f32 };
    let green = hsla(crate::theme::current(cx).ui.done.ring);
    name = name.child(div().mt(px(4.)).w_full().h(px(4.)).rounded_full().bg(with_alpha_h(k.rule, 0.8)).child(div().h_full().w(relative(share)).rounded_full().bg(green)));
    if let Some(t) = task {
        name = name.relative().children(rects::recorder(RectId::BoardLineName(t)));
        name = name.on_hover(cx.listener(move |ws, on: &bool, _, cx| ws.board_hover(pane, t, true, *on, cx)));
        // The task's own menu (status, rename, delete), as on a station.
        name = name.on_mouse_down(MouseButton::Right, cx.listener(move |ws, e: &MouseDownEvent, _, cx| {
            ws.board_open_menu(pane, BoardMenu::Station { id: t, at: e.position }, cx);
        }));
    }

    let handle = b.line_scroll(key);
    if let Some(i) = line.scroll_to {
        let doing = line.stations[i].id;
        let mut seen = b.scrolled_to.borrow_mut();
        if seen.get(&key) != Some(&doing) {
            seen.insert(key, doing);
            handle.scroll_to_item(i);
        }
    }
    let drop_line = k.accent;
    let mut track = div()
        .id(SharedString::from(format!("board-track-{}-{}", s.id, line_slot(task))))
        .flex_1()
        .min_w_0()
        .overflow_x_scroll()
        .track_scroll(&handle)
        .flex()
        .items_start()
        .py_1()
        .drag_over::<DragState>(move |st, _, _, _| st.bg(with_alpha_h(drop_line, 0.08)))
        .on_drop(cx.listener(move |ws, d: &DragState, _, cx| ws.board_drop(pane, d, task, None, cx)));
    let n = line.stations.len();
    for (i, st) in line.stations.iter().enumerate() {
        track = track.child(station(pane, b, line, st, i, n, task, motion, k, cx));
    }
    let add = Editing::AddStation { project: s.id, task };
    track = track.child(match field_for(b, &add) {
        Some(f) => div().flex_none().pt(px(4.)).pl_2().child(f).into_any_element(),
        None => div()
            .id(SharedString::from(format!("board-add-station-{}-{}", s.id, line_slot(task))))
            .relative()
            .children(rects::recorder(RectId::BoardAddStation(s.id, line_slot(task))))
            .flex_none()
            .ml_2()
            .mt(px(2.))
            .size(px(22.))
            .rounded_full()
            .border_1()
            .border_color(k.rule)
            .flex()
            .items_center()
            .justify_center()
            .text_color(k.faint)
            .cursor_pointer()
            .hover(|st| st.text_color(k.accent).border_color(k.accent))
            .child("＋")
            .on_click(cx.listener(move |ws, _, window, cx| ws.board_begin_edit(pane, add.clone(), String::new(), window, cx)))
            .into_any_element(),
    });
    div()
        .relative()
        .children(rects::recorder(RectId::BoardLine(s.id, line_slot(task))))
        .flex()
        .items_center()
        .gap_3()
        .py_2()
        .border_b_1()
        .border_color(with_alpha_h(k.rule, 0.6))
        .child(name)
        .child(track)
        .into_any_element()
}

/// A line's id part: its task, or 0 for 未分组.
fn line_slot(task: Option<CardId>) -> CardId {
    task.unwrap_or(0)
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

fn status_label(s: Status) -> SharedString {
    match s {
        Status::Done => crate::i18n::text("已完成", "Done"),
        Status::Doing => crate::i18n::text("进行中", "Doing"),
        Status::Todo => crate::i18n::text("待做", "To do"),
        Status::Dropped => crate::i18n::text("已放弃", "Dropped"),
    }
    .into()
}

#[allow(clippy::too_many_arguments)]
fn station(pane: PaneId, b: &BoardPane, line: &Line, st: &Station, i: usize, n: usize, task: Option<CardId>, motion: bool, k: &Colors, cx: &mut Context<Workspace>) -> AnyElement {
    let id = st.id;
    let ui = crate::theme::current(cx).ui.clone();
    let sc = status_color(st.status, &ui);
    let selected = b.ui.selected == Some(id);
    // The track behind the dots, in the project colour: it spans the whole padded width (gap included) so
    // neighbours join up, starting at the middle of the first station and ending at the middle of the last.
    let mut rail = div().absolute().top(px(STATION_PAD_TOP + DOT_ROW / 2. - 2.)).h(px(4.)).bg(with_alpha_h(line.color, 0.55));
    rail = if i == 0 { rail.left(relative(0.5)) } else { rail.left_0() };
    rail = if i + 1 == n { rail.right(relative(0.5)) } else { rail.right_0() };
    let ring = div().rounded_full().border(px(3.)).flex().items_center().justify_center().text_size(px(12.)).font_weight(FontWeight::BOLD);
    let dot: AnyElement = match st.status {
        Status::Done => ring.size(px(26.)).border_color(sc).bg(sc).text_color(k.on_accent).child("✓").into_any_element(),
        Status::Doing => {
            let ring = ring.size(px(30.)).border(px(4.)).border_color(sc).bg(k.bg);
            if motion {
                ring.with_animation(("board-pulse", id as usize), Animation::new(PULSE).repeat(), move |el, t| {
                    el.shadow(vec![BoxShadow { color: with_alpha_h(sc, 0.6 * (1. - t)), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(8. * t) }])
                })
                .into_any_element()
            } else {
                ring.shadow(vec![BoxShadow { color: with_alpha_h(sc, 0.35), offset: point(px(0.), px(0.)), blur_radius: px(4.), spread_radius: px(3.) }]).into_any_element()
            }
        }
        Status::Todo => ring.size(px(26.)).border_color(sc).bg(k.bg).into_any_element(),
        Status::Dropped => ring.size(px(26.)).border_color(sc).bg(k.bg).text_color(sc).child("×").into_any_element(),
    };
    let dot_row = div().h(px(DOT_ROW)).flex().items_center().justify_center().child(dot);
    let title_color = match st.status {
        _ if selected => k.text,
        Status::Doing => k.text,
        Status::Dropped => k.faint,
        _ => k.dim,
    };
    let mut name = div().mt(px(6.)).w_full().px_1().text_size(px(12.)).line_height(px(16.)).text_center().line_clamp(2).text_ellipsis().text_color(title_color).child(st.title.clone());
    if st.status == Status::Doing {
        name = name.font_weight(FontWeight::BOLD);
    }
    if selected {
        name = name.underline();
    }
    if st.status == Status::Dropped {
        name = name.line_through();
    }
    let tag = div().px(px(5.)).rounded(px(4.)).bg(with_alpha_h(sc, 0.14)).text_color(sc).child(status_label(st.status));
    let mut small = div().mt(px(3.)).flex().flex_wrap().justify_center().items_center().gap(px(4.)).text_size(px(11.)).text_color(k.faint).child(tag).child(format!("#{id}"));
    for (agent, d) in &st.agents {
        let color = match d.mark() {
            Some(m) => hsla(m.color(&ui)),
            None => k.idle_dot,
        };
        small = small.child(div().flex().items_center().gap(px(3.)).child(div().size(px(6.)).rounded_full().bg(color)).child(agent.clone()));
    }
    let close = (b.ui.hover_station == Some(id) && writable(cx)).then(|| {
        let title = st.title.clone();
        delete_button(SharedString::from(format!("board-station-delete-{id}")), RectId::BoardStationDelete(id), "×", k)
            .absolute()
            .top(px(2.))
            .right(px(STATION_GAP / 2. + 2.))
            .on_click(cx.listener(move |ws, _, _, cx| {
                cx.stop_propagation();
                ws.board_ask_delete(pane, id, title.clone(), cx)
            }))
    });
    let title = st.title.clone();
    let tip = st.title.clone();
    let drop_line = k.accent;
    let doing_bg = with_alpha_h(k.accent, 0.08);
    let body = div()
        .relative()
        .w_full()
        .pt(px(STATION_PAD_TOP))
        .pb(px(4.))
        .flex()
        .flex_col()
        .items_center()
        .rounded(px(8.))
        .when(st.status == Status::Doing || selected, |d| d.bg(doing_bg))
        .child(dot_row)
        .child(name)
        .child(small);
    div()
        .id(("board-station", id as usize))
        .relative()
        .children(rects::recorder(RectId::BoardStation(id)))
        .flex_none()
        .w(px(STATION_W + STATION_GAP))
        .px(px(STATION_GAP / 2.))
        .cursor_pointer()
        .tooltip(move |_, cx| cx.new(|_| crate::sidebar::tooltip::SidebarTooltip::new(vec![tip.clone()])).into())
        .child(rail)
        .child(body)
        .children(close)
        .on_hover(cx.listener(move |ws, on: &bool, _, cx| ws.board_hover(pane, id, false, *on, cx)))
        .on_click(cx.listener(move |ws, _, window, cx| ws.board_select(pane, id, window, cx)))
        .on_mouse_down(MouseButton::Right, cx.listener(move |ws, e: &MouseDownEvent, _, cx| ws.board_open_menu(pane, BoardMenu::Station { id, at: e.position }, cx)))
        .on_drag(DragState { card: id, title }, |d, _, _, cx| cx.new(|_| d.clone()))
        .drag_over::<DragState>(move |s, _, _, _| s.border_l_2().border_color(drop_line))
        .on_drop(cx.listener(move |ws, d: &DragState, _, cx| {
            cx.stop_propagation();
            ws.board_drop(pane, d, task, Some(id), cx);
        }))
        .into_any_element()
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
