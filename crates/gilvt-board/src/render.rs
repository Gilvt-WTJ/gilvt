//! Plain-text and JSON renderings of the board, for the CLI, the SessionStart hook and export.

use crate::query::{task_status, CardDetail, CardView, EventView, NoteUpdate, ProjectView, Snapshot, TaskView};
use crate::timefmt::local_iso_minute;
use crate::{Applied, Board, BoardError, CardId, Op, Status};
use std::collections::HashMap;
use serde_json::{json, Value};
use std::path::Path;

/// Past this many cards `list --all-projects --all` falls back to open items only.
const MAX_FULL_LISTING: usize = 500;

fn label(s: Status) -> &'static str {
    match s {
        Status::Doing => "进行中  ",
        Status::Todo => "待做    ",
        Status::Done => "完成    ",
        Status::Dropped => "放弃    ",
    }
}

fn tag(s: Status) -> &'static str {
    match s {
        Status::Doing => "进行中",
        Status::Todo => "待做",
        Status::Done => "完成",
        Status::Dropped => "放弃",
    }
}

fn is_open(c: &CardView) -> bool {
    matches!(c.status, Some(Status::Todo | Status::Doing))
}

fn counts(t: &TaskView) -> (usize, usize) {
    let live = t.changes.iter().filter(|c| c.status != Some(Status::Dropped));
    (live.clone().filter(|c| c.status == Some(Status::Done)).count(), live.count())
}

struct Selected<'a> {
    project: &'a ProjectView,
    tasks: Vec<(&'a TaskView, Vec<&'a CardView>)>,
    loose: Vec<&'a CardView>,
    /// The listing was cut to open items because the board is large.
    trimmed: bool,
}

/// What a listing shows: `project` (or all), finished things only with `all`.
fn select<'a>(snap: &'a Snapshot, project: Option<&Path>, all: bool) -> Vec<Selected<'a>> {
    let total: usize =
        snap.projects.iter().map(|p| p.tasks.iter().map(|t| 1 + t.changes.len()).sum::<usize>() + p.loose.len()).sum();
    let trimmed = all && project.is_none() && total > MAX_FULL_LISTING;
    let all = all && !trimmed;
    snap.projects
        .iter()
        .filter(|p| project.is_none_or(|d| p.path == d))
        .filter_map(|p| {
            let tasks: Vec<_> = p
                .tasks
                .iter()
                .filter(|t| all || !matches!(task_status(t), Status::Done | Status::Dropped))
                .map(|t| (t, t.changes.iter().filter(|c| all || is_open(c)).collect::<Vec<_>>()))
                .collect();
            let loose: Vec<_> = p.loose.iter().filter(|c| all || is_open(c)).collect();
            (!tasks.is_empty() || !loose.is_empty()).then_some(Selected { project: p, tasks, loose, trimmed })
        })
        .collect()
}

pub fn list_text(snap: &Snapshot, project: Option<&Path>, all: bool) -> String {
    let selected = select(snap, project, all);
    if selected.is_empty() {
        return "没有未完成的事项\n".into();
    }
    let mut out = String::new();
    for s in &selected {
        if project.is_none() {
            out.push_str(&format!("项目 {}{}\n", s.project.name, if s.project.missing { "（目录不存在）" } else { "" }));
        }
        for (t, changes) in &s.tasks {
            let (done, total) = counts(t);
            let state = match task_status(t) {
                Status::Done => " [完成]",
                Status::Dropped => " [放弃]",
                _ => "",
            };
            out.push_str(&format!("任务 #{} {} {done}/{total}{state}\n", t.card.id, t.card.title));
            for c in changes {
                out.push_str(&format!("  {}#{} {}\n", label(c.status.unwrap_or(Status::Todo)), c.id, c.title));
            }
        }
        if !s.loose.is_empty() {
            out.push_str("未分组\n");
            for c in &s.loose {
                out.push_str(&format!("  {}#{} {}\n", label(c.status.unwrap_or(Status::Todo)), c.id, c.title));
            }
        }
    }
    if selected.iter().any(|s| s.trimmed) {
        out.push_str(&format!("（卡片超过 {MAX_FULL_LISTING} 张，只列出未完成的）\n"));
    }
    out
}

pub fn list_json(snap: &Snapshot, project: Option<&Path>, all: bool) -> Value {
    let selected = select(snap, project, all);
    let projects: Vec<Value> = selected
        .iter()
        .map(|s| {
            let tasks: Vec<Value> = s
                .tasks
                .iter()
                .map(|(t, changes)| {
                    let (done, total) = counts(t);
                    json!({
                        "id": t.card.id,
                        "title": t.card.title,
                        "status": task_status(t),
                        "notes": t.card.notes,
                        "done": done,
                        "total": total,
                        "changes": changes,
                    })
                })
                .collect();
            json!({
                "id": s.project.id,
                "name": s.project.name,
                "path": s.project.path,
                "missing": s.project.missing,
                "tasks": tasks,
                "loose": s.loose,
            })
        })
        .collect();
    json!({ "projects": projects })
}

pub fn show_text(d: &CardDetail) -> String {
    let c = &d.card;
    let mut out = format!("#{} {}", c.id, c.title);
    if let Some(s) = c.status {
        out.push_str(&format!(" [{}]", tag(s)));
    }
    out.push('\n');
    out.push_str(&format!("项目 {}", d.project.name));
    if let Some((id, title)) = &d.task {
        out.push_str(&format!(" › 任务 #{id} {title}"));
    }
    out.push_str(&format!(" · 第 {}/{} 站\n", d.position.0, d.position.1));
    if !c.notes.is_empty() {
        out.push_str("备注:\n");
        for line in c.notes.lines() {
            out.push_str(&format!("  {line}\n"));
        }
    }
    if let Some(conclusion) = &d.conclusion {
        out.push_str(&format!("结论: {conclusion}\n"));
    }
    if !d.events.is_empty() {
        out.push_str("经过:\n");
        for e in &d.events {
            out.push_str(&format!("  {} {}", local_iso_minute(e.at), e.kind));
            if let Some(s) = &e.session {
                out.push_str(&format!(" {} {}", s.agent, s.session_id));
            }
            if !e.text.is_empty() {
                out.push_str(&format!(" {}", e.text));
            }
            out.push('\n');
        }
    }
    if !c.sessions.is_empty() {
        out.push_str("会话:\n");
        for l in &c.sessions {
            out.push_str(&format!("  {} {} {}\n", l.session.agent, l.session.session_id, l.role));
        }
    }
    out
}

const HINTS: [&str; 4] = [
    "开始一个 change 前 `gilvt board start <id>`，",
    "做完 `gilvt board done <id> --note -` 从标准输入写结论，",
    "分四段：做了什么 / 关键决定（及原因） / 怎么验证的 / 遗留问题；",
    "新拆出的 change 用 `gilvt board add --under <任务id>`。",
];

/// The SessionStart usage hint for a project with nothing open on the board.
pub fn onboarding_hint(project: &Path) -> String {
    let name = project.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| project.display().to_string());
    format!(
        "[gilvt 项目看板 · {name}] 这个项目在看板上还没有未完成的事项。\n\
         拆分多步任务时，用 `gilvt board add --task \"<任务>\"` 建任务，再用 `gilvt board add --under <任务id> -`（标准输入一行一个）记下每个 change；\n\
         开始前 `gilvt board start <id>`，做完 `gilvt board done <id> --note -` 从标准输入写结论，分四段：做了什么 / 关键决定（及原因） / 怎么验证的 / 遗留问题。单步的小改动不用记。"
    )
}

/// The SessionStart sentence asking the agent to name a project whose name still comes from the README or the
/// directory (spec §4).
pub fn naming_hint(current: &str) -> String {
    format!("这个项目在看板上的名字还是「{current}」。看完 README 后，用 `gilvt board name \"<2–6 个词的项目名>\"` 给它起一个让人一眼看懂的名字。")
}

/// The SessionStart reminder: doing items first, then todo, `max_lines` lines in all (header and an overflow
/// line included) followed by the usage hints. `None` when the project is off the board or has nothing open.
pub fn summary(snap: &Snapshot, project: &Path, max_lines: usize) -> Option<String> {
    summary_with_seen(snap, project, max_lines).map(|(text, _)| text)
}

/// [`summary`], plus the cards it showed whose notes appear in full (not clipped, not left out): the ones a
/// session can be counted as having seen.
pub fn summary_with_seen(snap: &Snapshot, project: &Path, max_lines: usize) -> Option<(String, Vec<CardId>)> {
    let p = snap.projects.iter().find(|p| p.path == project)?;
    let mut items: Vec<(&CardView, Option<&TaskView>)> = Vec::new();
    for t in p.tasks.iter().filter(|t| !matches!(task_status(t), Status::Done | Status::Dropped)) {
        items.extend(t.changes.iter().filter(|c| is_open(c)).map(|c| (c, Some(t))));
    }
    items.extend(p.loose.iter().filter(|c| is_open(c)).map(|c| (c, None)));
    if items.is_empty() {
        return None;
    }
    items.sort_by_key(|(c, _)| c.status != Some(Status::Doing));
    let mut lines = vec![format!("[gilvt 项目看板 · {}]", p.name)];
    let room = max_lines.saturating_sub(1);
    let mut used = 0;
    let mut shown = 0;
    let mut budget = SUMMARY_NOTES_BUDGET;
    let mut full: Vec<CardId> = Vec::new();
    for (i, (c, t)) in items.iter().enumerate() {
        // Keep a line for the overflow notice while more items follow.
        let reserve = usize::from(i + 1 < items.len());
        if used + 1 + reserve > room {
            break;
        }
        let under = t.map(|t| format!("（#{} {}）", t.card.id, t.card.title)).unwrap_or_default();
        lines.push(format!("  {}#{} {}{under}", label(c.status.unwrap_or(Status::Todo)), c.id, c.title));
        used += 1;
        shown += 1;
        if c.status != Some(Status::Doing) {
            continue;
        }
        // Notes share one character budget and the line cap; whatever is cut stays unseen.
        let notes: Vec<&str> = c.notes.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
        let mut complete = notes.len() <= SUMMARY_NOTE_LINES;
        for l in notes.iter().take(SUMMARY_NOTE_LINES) {
            let n = l.chars().count();
            if used + 1 + reserve > room || budget == 0 {
                complete = false;
                break;
            }
            let take = n.min(SUMMARY_NOTE_WIDTH).min(budget);
            if take < n {
                complete = false;
            }
            lines.push(format!("      {}", clip_chars(l, take)));
            used += 1;
            budget -= take;
        }
        if complete {
            full.push(c.id);
        }
    }
    if shown < items.len() {
        lines.push(format!("… 另有 {} 项，运行 gilvt board list 查看", items.len() - shown));
    }
    lines.extend(HINTS.iter().map(|h| h.to_string()));
    Some((lines.join("\n"), full))
}

/// Characters of notes in one SessionStart summary, all cards together (same as the injection cap).
const SUMMARY_NOTES_BUDGET: usize = NOTES_UPDATE_MAX_CHARS;

/// Notes shown under a doing card in the SessionStart summary: at most this many lines, each cut to this many
/// characters.
const SUMMARY_NOTE_LINES: usize = 5;
const SUMMARY_NOTE_WIDTH: usize = 120;

/// At most `n` characters (not bytes), with `…` when cut.
fn clip_chars(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    let mut out: String = s.chars().take(n.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Size limit of [`notes_update_text`], in characters.
pub const NOTES_UPDATE_MAX_CHARS: usize = 600;

/// What the UserPromptSubmit hook (and the detail panel's button) tells the agent about changed notes. At most
/// [`NOTES_UPDATE_MAX_CHARS`] characters; a cut text ends with how to read the rest.
pub fn notes_update_text(updates: &[NoteUpdate]) -> String {
    let mut lines: Vec<(CardId, String)> = Vec::new();
    for u in updates {
        lines.push((u.id, format!("#{} {}", u.id, u.title)));
        lines.extend(u.notes.lines().map(|l| (u.id, format!("  {}", l.trim_end()))));
    }
    let head = "[gilvt 项目看板] 用户更新了你正在做的站的备注：";
    let full = std::iter::once(head.to_string()).chain(lines.iter().map(|(_, l)| l.clone())).collect::<Vec<_>>().join("\n");
    if full.chars().count() <= NOTES_UPDATE_MAX_CHARS {
        return full;
    }
    let tail = |id: CardId| format!("\n…（已截断，运行 gilvt board show {id} 看全文）");
    // Room for the longest possible tail (ids are at most 19 digits).
    let room = NOTES_UPDATE_MAX_CHARS - tail(i64::MAX).chars().count();
    let mut out = head.to_string();
    let mut used = out.chars().count();
    for (id, line) in &lines {
        let len = 1 + line.chars().count();
        if used + len > room {
            let rest = room.saturating_sub(used + 1);
            if rest > 0 {
                out.push('\n');
                out.extend(line.chars().take(rest));
            }
            out.push_str(&tail(*id));
            return out;
        }
        out.push('\n');
        out.push_str(line);
        used += len;
    }
    out
}

fn mark(s: Status) -> &'static str {
    match s {
        Status::Todo => "[ ]",
        Status::Doing => "[~]",
        Status::Done => "[x]",
        Status::Dropped => "[-]",
    }
}

fn export_card(out: &mut Vec<String>, c: &CardView, events: &HashMap<CardId, Vec<EventView>>) {
    for line in c.notes.lines() {
        out.push(format!("  > {line}"));
    }
    for e in events.get(&c.id).into_iter().flatten() {
        let text = if e.text.is_empty() { String::new() } else { format!(": {}", e.text.replace('\n', " ")) };
        out.push(format!("  > {} {}{text}", local_iso_minute(e.at), e.kind));
    }
    for l in &c.sessions {
        out.push(format!("  @ {} {} {} {}", l.session.agent, l.session.session_id, l.role, local_iso_minute(l.at)));
    }
}

/// Human-readable Markdown of the whole board or one project, for reading, backup or committing.
pub fn export_markdown(board: &Board, project: Option<&Path>) -> Result<String, BoardError> {
    let (snap, events) = board.snapshot_with_events()?;
    let mut out: Vec<String> = Vec::new();
    for p in snap.projects.iter().filter(|p| project.is_none_or(|d| p.path == d)) {
        if !out.is_empty() {
            out.push(String::new());
        }
        out.push(format!("# 项目 {}", p.name));
        out.push(format!("  path: {}", p.path.display()));
        for t in &p.tasks {
            out.push(String::new());
            out.push(format!("## {} #{} {}", mark(task_status(t)), t.card.id, t.card.title));
            export_card(&mut out, &t.card, &events);
            for c in &t.changes {
                out.push(format!("- {} #{} {}", mark(c.status.unwrap_or(Status::Todo)), c.id, c.title));
                export_card(&mut out, c, &events);
            }
        }
        if !p.loose.is_empty() {
            out.push(String::new());
            out.push("## 未分组".into());
            for c in &p.loose {
                out.push(format!("- {} #{} {}", mark(c.status.unwrap_or(Status::Todo)), c.id, c.title));
                export_card(&mut out, c, &events);
            }
        }
    }
    if out.is_empty() {
        return Ok(String::new());
    }
    Ok(out.join("\n") + "\n")
}

/// The one-line success message of an applied `op`, shared by the CLI and the app so both print the same text.
/// `board` is read after the write, so a deleted card can only be named by its id.
pub fn applied_text(board: &Board, op: &Op, applied: &Applied) -> String {
    let title = |id: CardId| board.card_detail(id).map(|d| d.card.title).unwrap_or_default();
    let ids = |ids: &[CardId]| ids.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(" ");
    let first = applied.ids.first().copied().unwrap_or_default();
    match op {
        Op::Add { parent, task, .. } => {
            let what = if *task { "已添加任务" } else { "已添加" };
            let mut out = format!("{what} #{first} {}", title(first));
            if let Some(p) = parent {
                out.push_str(&format!(" 到 #{p} {}", title(*p)));
            }
            out
        }
        Op::AddMany { parent, .. } => {
            let mut out = format!("已添加 {}", ids(&applied.ids));
            if let Some(p) = parent {
                out.push_str(&format!(" 到 #{p} {}", title(*p)));
            }
            out
        }
        Op::SetStatus { status, .. } => format!("#{first} {} → {}", title(first), tag(*status)),
        Op::Note { .. } => format!("已备注 #{first} {}", title(first)),
        Op::SetNotes { .. } => format!("已更新 #{first} {} 的备注", title(first)),
        Op::Rename { .. } => format!("#{first} 已改名为 {}", title(first)),
        Op::Move { parent, .. } => match parent {
            Some(p) => format!("已移动 #{first} {} 到 #{p} {}", title(first), title(*p)),
            None => format!("已移动 #{first} {}", title(first)),
        },
        Op::Delete { .. } => format!("已删除 #{first}"),
        Op::DeleteTree { .. } => match applied.ids.len() {
            0 | 1 => format!("已删除 #{first}"),
            n => format!("已删除 #{first} 及其 {} 个站", n - 1),
        },
        Op::DeleteProject { .. } => format!("已从看板移除项目「{}」", applied.label.as_deref().unwrap_or_default()),
        Op::Link { .. } => format!("已关联 #{first} {}", title(first)),
        Op::RenameProject { name, .. } => format!("项目已改名为 {}", name.trim()),
        Op::NameProject { name, .. } => {
            let current = applied.label.as_deref().unwrap_or_default();
            if crate::project::clip_name(name).as_deref() == Some(current) {
                format!("项目已命名为「{current}」")
            } else {
                format!("项目名由用户设定为「{current}」，未更改")
            }
        }
        Op::MarkRead { .. } | Op::MarkAllRead { .. } => format!("已标为已读 {} 项", applied.ids.len()),
    }
}
