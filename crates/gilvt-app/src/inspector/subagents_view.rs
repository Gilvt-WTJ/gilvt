//! Draws the subagent summary (`subagents_model`) above the 「过程」 list: the title, the running rows, and the
//! finished ones under the 「已完成 N 个」 fold. A row click reveals the subagent in the timeline.

use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, SharedString};

use super::colors::Colors;
use super::subagents_model::{SummaryModel, SummaryRow};
use super::timeline_model::subagent_icon;
use super::timeline_view::ink_color;
use crate::debug_state::rects::{self, RectId};
use crate::workspace::Workspace;

pub(super) fn render(m: &SummaryModel, k: &Colors, cx: &mut Context<Workspace>) -> AnyElement {
    let mut rows: Vec<AnyElement> = m.running.iter().enumerate().map(|(ix, r)| row(r, ix, k, cx)).collect();
    if !m.finished.is_empty() {
        let chevron = if m.finished_expanded { "▾" } else { "▸" };
        rows.push(
            div()
                .id("subagent-summary-fold")
                .relative()
                .children(rects::recorder(RectId::SubagentSummaryFold))
                .py(px(2.))
                .text_size(px(11.))
                .text_color(k.muted)
                .cursor_pointer()
                .child(format!("{chevron} {}", m.finished_label()))
                .on_click(cx.listener(|ws, _, _, cx| {
                    ws.inspector_mut().subagents.toggle_finished();
                    cx.notify();
                }))
                .into_any_element(),
        );
        if m.finished_expanded {
            let base = m.running.len();
            rows.extend(m.finished.iter().enumerate().map(|(n, r)| row(r, base + n, k, cx)));
        }
    }
    div()
        .id("subagent-summary")
        .relative()
        .flex_none()
        .children(rects::recorder(RectId::SubagentSummary))
        .mx(px(10.))
        .mt(px(8.))
        .px(px(10.))
        .py(px(7.))
        .rounded(px(8.))
        .bg(k.card)
        .border_1()
        .border_color(k.card_border)
        .child(div().mb(px(3.)).truncate().font_weight(FontWeight::SEMIBOLD).text_color(k.head).child(m.title.clone()))
        .children(rows)
        .into_any_element()
}

fn row(r: &SummaryRow, ix: usize, k: &Colors, cx: &mut Context<Workspace>) -> AnyElement {
    let (icon, ink) = subagent_icon(r.state);
    let id = r.id.clone();
    div()
        .id(SharedString::from(format!("subagent-summary-row-{ix}")))
        .relative()
        .children(rects::recorder(RectId::SubagentSummaryRow(ix)))
        .flex()
        .gap(px(6.))
        .py(px(2.))
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|s| s.bg(k.tag))
        .child(div().flex_none().w(px(12.)).text_color(ink_color(k, ink)).child(icon))
        .child(div().flex_1().min_w(px(0.)).truncate().child(r.name.clone()))
        .child(div().flex_1().min_w(px(0.)).truncate().text_size(px(11.)).text_color(k.meta).child(r.step_text.clone()))
        .child(div().flex_none().text_size(px(11.)).text_color(k.muted).child(r.meta()))
        .on_click(cx.listener(move |ws, _, _, cx| {
            ws.inspector_mut().timeline.reveal(&id);
            cx.notify();
        }))
        .into_any_element()
}
