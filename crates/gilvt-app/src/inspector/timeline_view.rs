//! Draws the timeline's list items (mockup m3b-part3.html): the title with the filters, tool rows (▸ on
//! hover, icon, summary, time; error lines under a failure; the expanded detail), thinking rows, subagent
//! children behind a purple rule, 「↩ …」, 「另有 N 条」 and the history turns. Items are built inside the
//! list's render callback (only visible ones), so every handler talks to the `Workspace` through a weak
//! handle. Nothing here writes to a PTY.

use std::path::PathBuf;
use std::time::SystemTime;

use gpui::{
    div, prelude::*, px, relative, AnyElement, ClickEvent, Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, HighlightStyle,
    InteractiveText, SharedString, StyledText, UnderlineStyle, WeakEntity,
};

use super::colors::Colors;
use super::timeline_model::{detail_text, full_result_key, summary, DetailLine, Entry, Filter, Ink, Row, RowKind, SubagentRow, ToolRow};
use crate::monitor::chat_md::{self, LineKind};
use gilvt_agent::SubagentState;
use crate::debug_state::rects::{self, RectId};
use crate::workspace::Workspace;

/// Monospace text (error lines, details). Explicit fallbacks, the terminal's (`fallback_fonts`): without them
/// gpui 0.2.2 shapes Chinese with a system fallback but draws the glyph ids from Menlo (「复制」 came out
/// as 「突推」).
pub(crate) fn mono_font(fallbacks: &[String]) -> Font {
    Font {
        family: "Menlo".into(),
        features: FontFeatures::default(),
        fallbacks: Some(FontFallbacks::from_fonts(fallbacks.to_vec())),
        weight: FontWeight::NORMAL,
        style: FontStyle::Normal,
    }
}

/// The proportional UI font, for labels inside monospace blocks.
const UI_FONT: &str = ".SystemUIFont";

/// What every item needs.
pub(super) struct Ctx {
    pub k: Colors,
    pub ws: WeakEntity<Workspace>,
    pub now: SystemTime,
    /// The session's cwd (relative file names in rows resolve against it).
    pub cwd: Option<PathBuf>,
    /// See [`mono_font`].
    pub mono: Font,
}

/// The color of `ink` (shared with the subagent summary).
pub(super) fn ink_color(k: &Colors, ink: Ink) -> gpui::Hsla {
    match ink {
        Ink::Text => k.text,
        Ink::Running => k.blue,
        Ink::Failed => k.red,
        Ink::Warn => k.yellow,
        Ink::Subagent => k.purple,
        Ink::Muted => k.muted,
    }
}

impl Ctx {
    fn ink(&self, ink: Ink) -> gpui::Hsla {
        ink_color(&self.k, ink)
    }

    /// A click handler running `f` on the workspace.
    fn on_ws(&self, f: impl Fn(&mut Workspace, &ClickEvent, &mut gpui::Window, &mut gpui::Context<Workspace>) + 'static) -> impl Fn(&ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
        let ws = self.ws.clone();
        move |e, window, cx| {
            let _ = ws.update(cx, |ws, cx| f(ws, e, window, cx));
        }
    }
}

/// Item `ix` (not the head).
pub(super) fn entry(e: &Entry, ix: usize, cx: &Ctx) -> AnyElement {
    match e {
        Entry::Head => div().into_any_element(),
        Entry::Title { turn, filter, started } => title(*turn, *filter, started.as_deref(), ix, cx),
        Entry::Row(row) => row_item(row, ix, cx),
        Entry::Note(note) => {
            div().relative().children(rects::recorder(RectId::TimelineRow(ix))).px(px(6.)).py(px(6.)).text_color(cx.k.muted).child(*note).into_any_element()
        }
        Entry::History { index, label, open, .. } => {
            let index = *index;
            div()
                .id(("tl-hist", ix))
                .relative()
                .children(rects::recorder(RectId::TimelineRow(ix)))
                .mt(px(4.))
                .px(px(4.))
                .py(px(4.))
                .border_t_1()
                .border_dashed()
                .border_color(cx.k.dash)
                .text_color(cx.k.hist)
                .cursor_pointer()
                .hover(|s| s.bg(cx.k.row_hover))
                .truncate()
                .child(format!("{} {label}", if *open { "▾" } else { "▸" }))
                .on_click(cx.on_ws(move |ws, _, _, cx| ws.toggle_timeline_turn(index, cx)))
                .into_any_element()
        }
    }
}

/// 「时间线 · 第 N 轮 · 14:30:12」 (the start muted) and 全部 / Bash / 编辑 / 失败.
fn title(turn: u32, on: Filter, started: Option<&str>, ix: usize, cx: &Ctx) -> AnyElement {
    let k = &cx.k;
    let chips = Filter::ALL.into_iter().enumerate().map(|(n, f)| {
        let active = f == on;
        div()
            .id(f.label())
            .relative()
            .children(rects::recorder(RectId::TimelineChip(n)))
            .px(px(8.))
            .py(px(1.))
            .rounded(px(10.))
            .text_size(px(11.))
            .bg(if active { k.chip_on } else { k.chip })
            .text_color(if active { k.chip_text_on } else { k.chip_text })
            .cursor_pointer()
            .child(f.label())
            .on_click(cx.on_ws(move |ws, _, _, cx| ws.set_timeline_filter(f, cx)))
    });
    div()
        .child(
            div()
                .relative()
                .children(rects::recorder(RectId::TimelineRow(ix)))
                .mt(px(10.))
                .mb(px(4.))
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .flex()
                .items_baseline()
                .text_color(k.head)
                .child(
                    if crate::i18n::current() == crate::i18n::Language::English {
                        format!("Timeline · Turn {turn}")
                    } else {
                        format!("时间线 · 第 {turn} 轮")
                    },
                )
                .children(started.map(|t| {
                    div()
                        .font_weight(FontWeight::NORMAL)
                        .text_color(k.dur)
                        .child(format!("\u{a0}·\u{a0}{t}"))
                })),
        )
        .child(
            div()
                .flex()
                .gap(px(4.))
                .mt(px(2.))
                .mb(px(6.))
                .children(chips),
        )
        .into_any_element()
}

/// A row, indented behind a purple rule inside a subagent, or under an expanded history turn.
fn row_item(row: &Row, ix: usize, cx: &Ctx) -> AnyElement {
    let body = match &row.kind {
        RowKind::Tool(t) => tool(row, t, ix, cx),
        RowKind::Thinking { secs, expandable, text } => thinking(row, secs.as_deref(), *expandable, text.as_deref(), ix, cx),
        RowKind::Returned(result) => line("↩", result.clone(), cx.k.muted, ix),
        RowKind::Truncated(n) => line(
            "…",
            if crate::i18n::current() == crate::i18n::Language::English {
                format!("{n} more")
            } else {
                format!("另有 {n} 条")
            },
            cx.k.muted,
            ix,
        ),
        RowKind::Empty(note) => line("", (*note).to_string(), cx.k.muted, ix),
    };
    let body = if row.sub { div().ml(px(10.)).pl(px(6.)).border_l_2().border_color(cx.k.rule).child(body).into_any_element() } else { body };
    if row.history {
        div().ml(px(12.)).child(body).into_any_element()
    } else {
        body
    }
}

/// A plain row (no chevron): icon + text, both in `color`.
fn line(icon: &'static str, text: String, color: gpui::Hsla, ix: usize) -> AnyElement {
    div()
        .relative()
        .children(rects::recorder(RectId::TimelineRow(ix)))
        .flex()
        .gap(px(6.))
        .px(px(4.))
        .py(px(3.))
        .child(div().w(px(12.)).flex_none())
        .child(div().w(px(16.)).flex_none().flex().justify_center().child(icon))
        .child(div().flex_1().min_w(px(0.)).truncate().child(text))
        .text_color(color)
        .into_any_element()
}

/// ▸ (on hover; ▾ while open): opens / closes the detail without jumping.
fn chevron(key: &str, open: bool, ix: usize, cx: &Ctx) -> impl IntoElement {
    let key = key.to_string();
    div()
        .id(("tl-chev", ix))
        .relative()
        .children(rects::recorder(RectId::TimelineToggle(ix)))
        .w(px(12.))
        .flex_none()
        .text_color(cx.k.hint)
        .child(if open { "▾" } else { "▸" })
        .when(!open, |d| d.invisible().group_hover("tl-row", |s| s.visible()))
        .on_click(cx.on_ws(move |ws, _, _, cx| {
            cx.stop_propagation();
            ws.toggle_timeline_row(&key, cx);
        }))
}

fn tool(row: &Row, t: &ToolRow, ix: usize, cx: &Ctx) -> AnyElement {
    let k = &cx.k;
    let s = summary(t);
    let status = s.status.clone();
    let mut highlights = Vec::new();
    let file_range = s.file.clone();
    if let Some(r) = s.file.clone() {
        let underline = UnderlineStyle { thickness: px(1.), color: Some(k.hint), wavy: false };
        highlights.push((r, HighlightStyle { underline: Some(underline), ..HighlightStyle::default() }));
    }
    if let Some(r) = s.added.clone() {
        highlights.push((r, HighlightStyle { color: Some(k.green), ..HighlightStyle::default() }));
    }
    if let Some(r) = s.removed.clone() {
        highlights.push((r, HighlightStyle { color: Some(k.red), ..HighlightStyle::default() }));
    }
    let styled = StyledText::new(SharedString::from(s.text)).with_highlights(highlights);
    // Where the file name was laid out (`gilvt debug state`), read after the text is prepainted.
    let file_rect = file_range.clone().and_then(|r| rects::text_range_recorder(RectId::TimelineFile(ix), styled.layout().clone(), r));
    let mut text = InteractiveText::new(("tl-text", ix), styled);
    // ⌘+click on the file name: Quick Look (the row's own click ignores ⌘).
    if let (Some(range), Some(raw)) = (file_range, t.file.clone()) {
        let ws = cx.ws.clone();
        let cwd = cx.cwd.clone();
        text = text.on_click(vec![range], move |_, window, cx| {
            if !window.modifiers().platform {
                return;
            }
            let _ = ws.update(cx, |ws, cx| ws.timeline_quick_look(&raw, cwd.as_deref(), window, cx));
        });
    }
    let key = row.key.clone();
    let anchor = t.anchor;
    let needles = t.needles.clone();
    let open = t.detail.is_some() || t.sub.as_ref().is_some_and(|s| s.open);
    // A subagent: 「12s… · 3 步」 while running, 「1m12s · 14 步 · 23k tokens」 after.
    let time = t.timing.label(cx.now);
    let time = match t.sub.as_ref().map(|s| s.header_meta.as_str()).filter(|m| !m.is_empty()) {
        Some(meta) if time.is_empty() => meta.to_string(),
        Some(meta) => format!("{time} · {meta}"),
        None => time,
    };
    let head = div()
        .id(("tl-row", ix))
        .relative()
        .children(rects::recorder(RectId::TimelineRow(ix)))
        .group("tl-row")
        .flex()
        .items_baseline()
        .gap(px(6.))
        .px(px(4.))
        .py(px(3.))
        .rounded(px(5.))
        .cursor_pointer()
        .hover(|s| s.bg(k.row_hover))
        .child(chevron(&row.key, open, ix, cx))
        .child(div().w(px(16.)).flex_none().flex().justify_center().text_color(cx.ink(t.icon_ink)).child(t.icon))
        .child(div().flex_1().min_w(px(0.)).truncate().text_color(cx.ink(t.ink)).child(text).children(file_rect))
        .children(status.map(|x| div().flex_none().text_color(cx.ink(t.ink)).child(x)))
        .child(div().flex_none().text_size(px(11.)).text_color(k.dur).child(time))
        .on_click(cx.on_ws(move |ws, e, window, cx| {
            if !e.modifiers().platform {
                ws.timeline_click(&key, anchor, &needles, window, cx);
            }
        }));
    let error = (!t.error.is_empty()).then(|| {
        div()
            .ml(px(38.))
            .mb(px(3.))
            .px(px(6.))
            .py(px(3.))
            .rounded(px(4.))
            .bg(k.err_bg)
            .text_color(k.err)
            .font(cx.mono.clone())
            .text_size(px(10.5))
            .line_height(relative(1.45))
            .children(t.error.iter().map(|l| div().child(l.clone())))
    });
    let detail = t.detail.as_ref().map(|lines| detail(lines, ix, cx));
    let sub = t.sub.as_ref().filter(|s| s.open).map(|s| subagent_body(&row.key, s, ix, cx));
    div().child(head).children(error).children(detail).children(sub).into_any_element()
}

/// An open subagent's result (Markdown; its first lines with 「展开全部」 when long) and the files it changed,
/// each opening in gilvt.
fn subagent_body(key: &str, s: &SubagentRow, ix: usize, cx: &Ctx) -> AnyElement {
    let k = &cx.k;
    let result = s.result.as_deref().map(|md| {
        let lines = chat_md::lines(md).into_iter().map(|l| {
            let text: String = l.spans.iter().map(|sp| sp.text.as_str()).collect();
            let d = div().pl(px(10. * l.indent as f32));
            match l.kind {
                LineKind::Heading(_) => d.font_weight(FontWeight::SEMIBOLD).text_color(k.text).child(text),
                LineKind::Item { marker, .. } => d.flex().gap(px(4.)).child(div().flex_none().child(marker)).child(div().flex_1().min_w(px(0.)).child(text)),
                LineKind::Code => d.font(cx.mono.clone()).text_size(px(10.5)).child(if text.is_empty() { " ".to_string() } else { text }),
                LineKind::Rule => d.h(px(1.)).my(px(3.)).bg(k.dash),
                LineKind::Paragraph => d.child(text),
            }
        });
        let more = s.collapsed.then(|| {
            let full = full_result_key(key);
            div()
                .id(("tl-sub-more", ix))
                .relative()
                .children(rects::recorder(RectId::TimelineSubMore(ix)))
                .mt(px(2.))
                .text_color(k.hint)
                .cursor_pointer()
                .child(crate::i18n::text("展开全部", "Show all"))
                .on_click(cx.on_ws(move |ws, _, _, cx| {
                    cx.stop_propagation();
                    ws.toggle_timeline_row(&full, cx);
                }))
        });
        div()
            .id(("tl-sub-result", ix))
            .relative()
            .children(rects::recorder(RectId::TimelineSubResult(ix)))
            .px(px(7.))
            .py(px(5.))
            .rounded(px(5.))
            .bg(k.detail_bg)
            .text_color(k.detail)
            .text_size(px(11.5))
            .line_height(relative(1.45))
            .children(lines)
            .children(more)
    });
    let waiting = (s.result.is_none() && s.state == SubagentState::Running)
        .then(|| div().text_color(k.muted).child(crate::i18n::text("运行中，尚无结果", "Running, no result yet")));
    let files = (!s.files.is_empty()).then(|| {
        let rows = s.files.iter().enumerate().map(|(n, path)| {
            let raw = path.to_string_lossy().to_string();
            let cwd = cx.cwd.clone();
            div()
                .id(SharedString::from(format!("tl-sub-file-{ix}-{n}")))
                .relative()
                .children(rects::recorder(RectId::TimelineSubFile(ix, n)))
                .truncate()
                .text_color(k.text)
                .cursor_pointer()
                .hover(|s| s.bg(k.row_hover))
                .child(format!("✏️ {raw}"))
                .on_click(cx.on_ws(move |ws, _, window, cx| {
                    cx.stop_propagation();
                    ws.timeline_quick_look(&raw, cwd.as_deref(), window, cx);
                }))
        });
        div()
            .mt(px(4.))
            .child(div().text_size(px(11.)).text_color(k.muted).child(crate::i18n::text("改过的文件", "Changed files")))
            .children(rows)
    });
    div().ml(px(38.)).mt(px(2.)).mb(px(6.)).children(waiting).children(result).children(files).into_any_element()
}

/// The expanded detail: arguments key by key, then the output; monospace, with a copy button (gpui has no
/// text selection for plain elements).
fn detail(lines: &[DetailLine], ix: usize, cx: &Ctx) -> AnyElement {
    let k = &cx.k;
    let text = detail_text(lines);
    let copy = div()
        .id(("tl-copy", ix))
        .children(rects::recorder(RectId::TimelineCopy(ix)))
        .absolute()
        .top(px(3.))
        .right(px(5.))
        .px(px(5.))
        .rounded(px(4.))
        .bg(k.chip)
        .text_color(k.chip_text)
        .font_family(UI_FONT)
        .text_size(px(10.))
        .cursor_pointer()
        .child(crate::i18n::text("复制", "Copy"))
        .on_click(cx.on_ws(move |ws, _, _, cx| {
            cx.stop_propagation();
            ws.copy_timeline_detail(text.clone(), cx);
        }));
    let body = lines.iter().map(|l| match l {
        DetailLine::Input { key, value } => div().child(format!("{key}: {value}")),
        DetailLine::More(s) => div().pl(px(12.)).child(s.clone()),
        DetailLine::Output(s) => div().text_color(k.meta).child(if s.is_empty() { " ".to_string() } else { s.clone() }),
    });
    let empty = lines.is_empty().then(|| {
        div().text_color(k.muted).child(crate::i18n::text(
            "（没有记录参数或输出）",
            "(No recorded arguments or output)",
        ))
    });
    div()
        .relative()
        .ml(px(38.))
        .mt(px(2.))
        .mb(px(6.))
        .px(px(7.))
        .py(px(5.))
        .pr(px(36.))
        .rounded(px(5.))
        .bg(k.detail_bg)
        .text_color(k.detail)
        .font(cx.mono.clone())
        .text_size(px(10.5))
        .line_height(relative(1.45))
        .children(body)
        .children(empty)
        .child(copy)
        .into_any_element()
}

/// 「✻ 思考 · 4s ▸」: collapsed by default; open shows its first 20 lines.
fn thinking(row: &Row, secs: Option<&str>, expandable: bool, text: Option<&[String]>, ix: usize, cx: &Ctx) -> AnyElement {
    let k = &cx.k;
    let label = match secs {
        Some(s) if crate::i18n::current() == crate::i18n::Language::English => {
            format!("Thinking · {s}")
        }
        Some(s) => format!("思考 · {s}"),
        None => crate::i18n::text("思考", "Thinking").to_string(),
    };
    let label = if expandable { format!("{label} {}", if text.is_some() { "▾" } else { "▸" }) } else { label };
    let key = row.key.clone();
    let head = div()
        .id(("tl-think", ix))
        .relative()
        .children(rects::recorder(RectId::TimelineRow(ix)))
        .group("tl-row")
        .flex()
        .gap(px(6.))
        .px(px(4.))
        .py(px(3.))
        .rounded(px(5.))
        .text_color(k.muted)
        .italic()
        .child(div().w(px(12.)).flex_none())
        .child(div().w(px(16.)).flex_none().flex().justify_center().child("✻"))
        .child(div().flex_1().min_w(px(0.)).truncate().child(label))
        .when(expandable, |d| {
            d.cursor_pointer().hover(|s| s.bg(k.row_hover)).on_click(cx.on_ws(move |ws, _, _, cx| ws.toggle_timeline_row(&key, cx)))
        });
    let body = text.map(|lines| {
        div()
            .ml(px(38.))
            .mb(px(6.))
            .text_size(px(11.))
            .text_color(k.meta)
            .italic()
            .children(lines.iter().map(|l| div().child(l.clone())))
    });
    div().child(head).children(body).into_any_element()
}
