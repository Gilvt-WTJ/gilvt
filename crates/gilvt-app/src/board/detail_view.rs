//! Draws the station detail panel right of the line map (spec §7.2, mockup drawer): the crumb and a mini line
//! on top, then by status — doing: a card per session still in a pane (waiting ones outlined in the
//! waiting color) and a row per session that left; todo: whether it can start, 新建 Agent 开始做 / 标为进行中;
//! done: 结论, 用时, changed files, 打开会话回看 / 重新打开 — then the notes (edited in place) and 经过.
//!
//! Every button and section has its own element id (`board-detail-…`), for DebugState rects (Task 9).

use std::time::{Duration, UNIX_EPOCH};

use gilvt_board::{SessionRef, Status};
use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, Hsla, SharedString};

use super::detail_model::{event_label, Detail, DetailBody, LiveSession, TellAgent};
use super::{BoardPane, Editing};
use crate::debug_state::rects::{self, RectId};
use crate::pane_tree::PaneId;
use crate::theme::{hsla, AppSettings};
use crate::workspace::Workspace;

pub const WIDTH: f32 = 340.;

struct K {
    bg: Hsla,
    card: Hsla,
    text: Hsla,
    dim: Hsla,
    faint: Hsla,
    rule: Hsla,
    accent: Hsla,
    on_accent: Hsla,
    raised: Hsla,
    border: Hsla,
    waiting: Hsla,
    waiting_bg: Hsla,
    done: Hsla,
    added: Hsla,
    removed: Hsla,
    idle: Hsla,
}

impl K {
    fn new(ui: &gilvt_theme::UiColors) -> K {
        K {
            bg: hsla(ui.panel),
            card: hsla(ui.card),
            text: hsla(ui.text),
            dim: hsla(ui.text_2),
            faint: hsla(ui.text_3),
            rule: hsla(ui.border),
            accent: hsla(ui.accent),
            on_accent: hsla(ui.on_accent),
            raised: hsla(ui.raised),
            border: hsla(ui.border_strong),
            waiting: hsla(ui.attention.ring),
            waiting_bg: hsla(ui.attention.bg),
            done: hsla(ui.done.ring),
            added: hsla(ui.done.fg),
            removed: hsla(ui.error.fg),
            idle: hsla(ui.text_4),
        }
    }
}

fn t(zh: &'static str, en: &'static str) -> &'static str {
    crate::i18n::text(zh, en)
}

/// A panel button; a disabled one is greyed and ignores clicks.
fn button(id: impl Into<gpui::ElementId>, label: &str, primary: bool, enabled: bool, k: &K) -> gpui::Stateful<gpui::Div> {
    let (fg, bg, border) = if primary { (k.on_accent, k.accent, k.accent) } else { (k.text, k.raised, k.border) };
    div()
        .id(id)
        .px(px(10.))
        .py(px(3.))
        .rounded(px(5.))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(fg)
        .text_size(px(12.))
        .whitespace_nowrap()
        .child(label.to_string())
        .when(enabled, |d| d.cursor_pointer().hover(|s| s.opacity(0.85)))
        .when(!enabled, |d| d.opacity(0.45))
}

/// A bordered rounded card with a small grey title.
fn section(title: &str, k: &K) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .min_w_0()
        .p(px(10.))
        .rounded(px(8.))
        .border_1()
        .border_color(k.rule)
        .child(div().min_w_0().text_size(px(11.)).text_color(k.faint).font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
}

fn short(r: &SessionRef) -> String {
    let id: String = r.session_id.chars().take(8).collect();
    format!("{} {id}", r.agent)
}

fn status_word(s: Status) -> &'static str {
    match s {
        Status::Todo => t("待做", "To do"),
        Status::Doing => t("进行中", "Doing"),
        Status::Done => t("已完成", "Done"),
        Status::Dropped => t("已放弃", "Dropped"),
    }
}

/// The session a done station's 「打开会话回看」 opens: the one that finished it, else the last that touched it.
fn review_session(d: &Detail) -> Option<SessionRef> {
    let by_kind = |kind: &str| d.history.iter().rev().find(|h| h.kind == kind).and_then(|h| h.session.clone());
    by_kind("done").or_else(|| d.history.iter().rev().find_map(|h| h.session.clone()))
}

pub fn render(pane: PaneId, b: &BoardPane, d: &Detail, missing: bool, project_dot: Option<Hsla>, cx: &mut Context<Workspace>) -> AnyElement {
    let theme = crate::theme::current(cx);
    let k = K::new(&theme.ui);
    let mono = crate::inspector::timeline_view::mono_font(&cx.global::<AppSettings>().0.fallback_fonts);
    let id = d.id;
    let writable = cx.try_global::<super::BoardState>().is_some_and(|s| s.access == gilvt_board::Access::ReadWrite);

    // Head: project dot + crumb, title + status badge, the mini line.
    let badge = super::view::status_color(d.status, &theme.ui);
    let mut mini = div().id("board-detail-mini").flex().items_center().gap(px(3.)).pt_1();
    for (i, s) in d.mini_line.iter().enumerate() {
        let here = i + 1 == d.position.0;
        let dot = div().rounded_full().border(px(2.));
        let dot = match s {
            Status::Done => dot.size(px(10.)).border_color(k.accent).bg(k.accent),
            Status::Doing => dot.size(px(10.)).border_color(k.accent).bg(k.bg),
            Status::Todo => dot.size(px(10.)).border_color(Hsla { a: 0.45, ..k.accent }).bg(k.bg),
            Status::Dropped => dot.size(px(10.)).border_color(Hsla { a: 0.4, ..k.faint }).bg(k.bg),
        };
        let dot = if here { dot.size(px(14.)).border_color(k.text) } else { dot };
        if i > 0 {
            mini = mini.child(div().w(px(10.)).h(px(2.)).bg(Hsla { a: 0.5, ..k.accent }));
        }
        mini = mini.child(dot);
    }
    let head = div()
        .id("board-detail-head")
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(11.))
                .text_color(k.faint)
                .child(div().flex_none().size(px(8.)).rounded_full().bg(project_dot.unwrap_or(k.idle)))
                .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(d.crumb.clone())),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_1().min_w_0().overflow_hidden().text_size(px(15.)).font_weight(FontWeight::BOLD).child(format!("#{id} {}", d.title)))
                .child(
                    div()
                        .flex_none()
                        .px(px(7.))
                        .py(px(1.))
                        .rounded(px(9.))
                        .border_1()
                        .border_color(badge)
                        .bg(Hsla { a: 0.12, ..badge })
                        .text_size(px(11.))
                        .text_color(badge)
                        .child(status_word(d.status)),
                )
                .when(writable, |row| {
                    let title = d.title.clone();
                    row.child(
                        div()
                            .id("board-detail-delete")
                            .relative()
                            .children(rects::recorder(RectId::BoardDetailDelete))
                            .flex_none()
                            .h(px(24.))
                            .px(px(8.))
                            .rounded(px(5.))
                            .border_1()
                            .border_color(Hsla { a: 0.5, ..k.removed })
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.))
                            .text_color(k.removed)
                            .cursor_pointer()
                            .hover(|st| st.bg(Hsla { a: 0.12, ..k.removed }))
                            .child(t("删除", "Delete"))
                            .on_click(cx.listener(move |ws, _, _, cx| ws.board_ask_delete(pane, id, title.clone(), cx))),
                    )
                }),
        )
        .child(mini);

    let tell = super::detail_model::tell_agent(&d.body, writable);
    let body: AnyElement = match &d.body {
        DetailBody::Doing { live, gone } => {
            let mut s = section(t("正在做的会话", "Sessions working on it"), &k).id("board-detail-sessions");
            if live.is_empty() && gone.is_empty() {
                s = s.child(div().min_w_0().text_color(k.faint).child(t("还没有会话在做这一站", "No session is on this station yet")));
            }
            for (i, l) in live.iter().enumerate() {
                let send = matches!(&tell, TellAgent::PerCard(v) if v.contains(&i));
                s = s.child(session_card(pane, id, i, l, send, &k, &mono, cx));
            }
            let resume = super::detail_model::show_resume(&d.body, writable);
            for (i, g) in gone.iter().enumerate() {
                let r = g.clone();
                let back = g.clone();
                s = s.child(
                    div()
                        .id(("board-detail-gone", i))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .text_color(k.dim)
                        .child(div().min_w_0().child(short(g)))
                        .child(div().text_color(k.faint).child(format!("· {} ·", t("已断开", "Disconnected"))))
                        .when(resume, |row| {
                            row.child(
                                div()
                                    .id(("board-detail-resume", i))
                                    .relative()
                                    .children(rects::recorder(RectId::BoardDetailResume(i)))
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded(px(6.))
                                    .border_1()
                                    .border_color(k.accent)
                                    .text_color(k.accent)
                                    .cursor_pointer()
                                    .child(t("恢复会话", "Resume Session"))
                                    .on_click(cx.listener(move |ws, _, window, cx| ws.board_resume(pane, &back, window, cx))),
                            )
                        })
                        .child(
                            div()
                                .id(("board-detail-gone-review", i))
                                .text_color(k.accent)
                                .cursor_pointer()
                                .child(t("打开会话回看", "Open Session Review"))
                                .on_click(cx.listener(move |ws, _, window, cx| ws.board_review(pane, &r, window, cx))),
                        ),
                );
            }
            s.into_any_element()
        }
        DetailBody::Todo { prev_open, is_next } => {
            let hint = match (prev_open, is_next) {
                (Some(p), _) => match crate::i18n::current() {
                    crate::i18n::Language::English => format!("The previous station #{p} is not finished yet."),
                    _ => format!("前一站 #{p} 还没完成。"),
                },
                (None, true) => t("这是这条线上下一个可开工的站。", "This is the next station on the line that can start.").to_string(),
                (None, false) => String::new(),
            };
            let start = button("board-detail-start", t("新建 Agent 开始做", "Start in New Agent"), true, !missing, &k).relative().children(rects::recorder(RectId::BoardDetailStart));
            let start = if missing { start } else { start.on_click(cx.listener(move |ws, _, window, cx| ws.board_start_agent(pane, id, window, cx))) };
            let mut s = div().id("board-detail-todo").flex().flex_col().gap_2().min_w_0().p(px(10.)).rounded(px(8.)).border_1().border_color(k.rule).child(div().min_w_0().text_color(k.dim).child(hint));
            if missing {
                s = s.child(div().min_w_0().text_size(px(11.)).text_color(k.faint).child(t("项目目录不存在，无法新建 Agent。", "The project directory does not exist; cannot start an agent.")));
            }
            s.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(start)
                    .child(button("board-detail-mark-doing", t("标为进行中", "Mark Doing"), false, true, &k).relative().children(rects::recorder(RectId::BoardDetailMarkDoing)).on_click(cx.listener(move |ws, _, _, cx| ws.board_set_status(pane, id, Status::Doing, cx)))),
            )
            .into_any_element()
        }
        DetailBody::Done { conclusion, took, files } => {
            let mut s = div().id("board-detail-done").flex().flex_col().gap_2();
            if let Some(c) = conclusion {
                s = s.child(section(t("结论", "Conclusion"), &k).child(div().min_w_0().text_color(k.text).child(c.clone())));
            }
            if let Some(took) = took {
                s = s.child(section(t("用时", "Took"), &k).child(div().min_w_0().text_color(k.dim).child(crate::sidebar::model::duration_label(*took))));
            }
            if !files.is_empty() {
                let mut list = section(t("改动的文件", "Changed files"), &k);
                for (i, f) in files.iter().enumerate() {
                    let full = f.path.clone();
                    list = list.child(
                        div()
                            .id(("board-detail-file", i))
                            .tooltip(move |_, cx| cx.new(|_| crate::sidebar::tooltip::SidebarTooltip::new(vec![full.clone()])).into())
                            .flex()
                            .min_w_0()
                            .gap_2()
                            .font(mono.clone())
                            .text_size(px(11.5))
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(k.text).child(f.path.clone()))
                            .child(div().flex_none().text_color(k.added).child(format!("+{}", f.added)))
                            .child(div().flex_none().text_color(k.removed).child(format!("−{}", f.removed))),
                    );
                }
                s = s.child(list);
            }
            let who = review_session(d);
            let review = button("board-detail-review", t("打开会话回看", "Open Session Review"), false, who.is_some(), &k).relative().children(rects::recorder(RectId::BoardDetailReview));
            let review = match who {
                Some(r) => review.on_click(cx.listener(move |ws, _, window, cx| ws.board_review(pane, &r, window, cx))),
                None => review,
            };
            s.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(review)
                    .child(button("board-detail-reopen", t("重新打开", "Reopen"), false, true, &k).relative().children(rects::recorder(RectId::BoardDetailReopen)).on_click(cx.listener(move |ws, _, _, cx| ws.board_set_status(pane, id, Status::Todo, cx)))),
            )
            .into_any_element()
        }
        DetailBody::Dropped => div().id("board-detail-dropped").min_w_0().text_color(k.faint).child(t("这一站已放弃。", "This station was dropped.")).into_any_element(),
    };

    // Notes, edited in place.
    let editing = Editing::Notes(id);
    let notes_body: AnyElement = match b.field.as_ref().filter(|f| f.0 == editing) {
        Some(f) => div().relative().children(rects::recorder(RectId::BoardDetailNotes)).child(f.1.clone()).into_any_element(),
        None => {
            let current = d.notes.clone();
            let (text, color) = if d.notes.trim().is_empty() { (t("写给 Agent 的要求或已定的决定，Agent 用 gilvt board 能读到", "Requirements or decisions for the agent; agents read them with gilvt board").to_string(), k.faint) } else { (d.notes.clone(), k.text) };
            div()
                .id("board-detail-notes-text")
                .relative()
                .children(rects::recorder(RectId::BoardDetailNotes))
                .min_w_0()
                .px_2()
                .py_1()
                .rounded(px(4.))
                .bg(k.card)
                .text_color(color)
                .cursor_text()
                .hover(|s| s.border_1().border_color(k.rule))
                .child(text)
                .on_click(cx.listener(move |ws, _, window, cx| ws.board_begin_edit(pane, editing.clone(), current.clone(), window, cx)))
                .into_any_element()
        }
    };
    let mut notes = section(t("备注（Agent 可见）", "Notes (visible to agents)"), &k).id("board-detail-notes").child(notes_body);
    if let (TellAgent::One(i), DetailBody::Doing { live, .. }) = (&tell, &d.body) {
        if let Some(l) = live.get(*i) {
            let (session, target) = (l.session.clone(), l.pane);
            notes = notes.child(
                div().flex().child(
                    button("board-detail-tell-agent", t("告诉正在做的 Agent", "Tell the Working Agent"), true, true, &k)
                        .relative()
                        .children(rects::recorder(RectId::BoardDetailTellAgent))
                        .on_click(cx.listener(move |ws, _, _, cx| ws.board_tell_agent(pane, id, session.clone(), target, cx))),
                ),
            );
        }
    }

    // 经过.
    let mut history = section(t("经过", "History"), &k).id("board-detail-history");
    for (i, h) in d.history.iter().enumerate() {
        let when = crate::inspector::timeline_model::local_clock(UNIX_EPOCH + Duration::from_secs(h.at.max(0) as u64), false);
        let mut row = div().flex().flex_col().min_w_0().gap(px(2.)).text_size(px(11.5)).child(
            div()
                .flex()
                .gap(px(6.))
                .child(div().flex_none().text_color(k.faint).child(when))
                .child(div().min_w_0().text_color(k.dim).child(event_label(&h.kind))),
        );
        let mut detail = div().flex().flex_wrap().gap(px(6.)).min_w_0();
        let mut has_detail = false;
        if !h.text.is_empty() {
            has_detail = true;
            detail = detail.child(div().min_w_0().text_color(k.text).child(h.text.clone()));
        }
        if let Some(r) = &h.session {
            has_detail = true;
            let name = h.session_name.clone().unwrap_or_else(|| short(r));
            let r = r.clone();
            detail = detail.child(
                div()
                    .id(("board-detail-history-session", i))
                    .min_w_0()
                    .text_color(k.accent)
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .child(format!("· {name}"))
                    .on_click(cx.listener(move |ws, _, window, cx| ws.board_review(pane, &r, window, cx))),
            );
        }
        if has_detail {
            row = row.child(detail);
        }
        history = history.child(row);
    }

    div()
        .id(("board-detail", pane as usize))
        .relative()
        .children(rects::recorder(RectId::BoardDetail))
        .w(px(WIDTH))
        .flex_none()
        .h_full()
        .border_l_1()
        .border_color(k.rule)
        .bg(k.bg)
        .overflow_y_scroll()
        .track_scroll(&b.detail_scroll)
        .p_3()
        .flex()
        .flex_col()
        .gap_3()
        .child(head)
        .child(body)
        .child(notes)
        .child(history)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn session_card(board: PaneId, card_id: gilvt_board::CardId, n: usize, l: &LiveSession, send_notes: bool, k: &K, mono: &gpui::Font, cx: &mut Context<Workspace>) -> AnyElement {
    let target = l.pane;
    let dot = match l.mark {
        Some(m) => hsla(m.color(&crate::theme::current(cx).ui)),
        None => k.idle,
    };
    let mut card = div()
        .id(SharedString::from(format!("board-detail-session-{target}")))
        .flex()
        .flex_col()
        .gap(px(4.))
        .min_w_0()
        .p_2()
        .rounded(px(6.))
        .border_1()
        .border_color(if l.waiting { k.waiting } else { k.rule })
        .bg(if l.waiting { k.waiting_bg } else { k.card })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().flex_none().size(px(8.)).rounded_full().bg(dot))
                .child(div().min_w_0().font_weight(FontWeight::BOLD).child(l.name.clone()))
                .child(div().min_w_0().text_size(px(11.)).text_color(k.faint).child(format!("{} · {}", l.session.agent, l.location))),
        )
        .child(div().min_w_0().text_color(if l.waiting { k.waiting } else { k.dim }).child(l.status_line.clone()));
    if let Some(e) = &l.last_event {
        card = card.child(div().font(mono.clone()).text_size(px(11.)).text_color(k.dim).overflow_hidden().text_ellipsis().whitespace_nowrap().child(e.clone()));
    }
    if let Some(todo) = &l.todo {
        card = card.child(div().min_w_0().text_size(px(11.)).text_color(k.done).child(todo.clone()));
    }
    card.child(
        div()
            .flex()
            .gap_2()
            .pt_1()
            .child(button(SharedString::from(format!("board-detail-jump-{target}")), t("跳到 pane", "Go to Pane"), true, true, k).relative().children(rects::recorder(RectId::BoardDetailJump(n))).on_click(cx.listener(move |ws, _, _, cx| ws.board_jump(target, cx))))
            .child(
                button(SharedString::from(format!("board-detail-inspect-{target}")), t("过程检查器", "Process Inspector"), false, true, k)
                    .relative()
                    .children(rects::recorder(RectId::BoardDetailInspect(n)))
                    .on_click(cx.listener(move |ws, _, _, cx| ws.board_inspect(target, cx))),
            )
            .when(send_notes, |row| {
                let session = l.session.clone();
                row.child(
                    button(SharedString::from(format!("board-detail-send-notes-{target}")), t("发送备注", "Send Notes"), false, true, k)
                        .relative()
                        .children(rects::recorder(RectId::BoardDetailSendNotes(n)))
                        .on_click(cx.listener(move |ws, _, _, cx| ws.board_tell_agent(board, card_id, session.clone(), target, cx))),
                )
            }),
    )
    .into_any_element()
}
