//! The done station's recap (spec 2026-12-16): the prompts, files and conclusion of the station's own time
//! window. Pure: the sessions' task cards and the net-diff closure come in as arguments.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gilvt_board::{CardDetail, SessionRef};

use crate::inspector::artifacts_model::{ArtCard, CardRange, DiffFn, FileRow, SAME_TURN_SLACK_MS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub from: SystemTime,
    pub to: SystemTime,
}

/// The station's own time: from its last `started` event (else its first non-`created` session link) to its
/// last `done` event. None while either end is unknown (a station that never started or is not done).
pub fn station_window(d: &CardDetail) -> Option<Window> {
    let at = |s: i64| UNIX_EPOCH + Duration::from_secs(s.max(0) as u64);
    let from = d
        .events
        .iter()
        .rev()
        .find(|e| e.kind == "started")
        .map(|e| e.at)
        .or_else(|| d.card.sessions.iter().filter(|l| l.role != "created").map(|l| l.at).min())?;
    let to = d.events.iter().rev().find(|e| e.kind == "done").map(|e| e.at)?;
    (to >= from).then(|| Window { from: at(from), to: at(to) })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecapPrompt {
    pub at: SystemTime,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecapFile {
    pub path: String,
    pub abs: PathBuf,
    pub added: u32,
    pub removed: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecapOutput {
    Files { files: Vec<RecapFile>, range: Option<CardRange>, counts_hidden: bool },
    Computing,
    WholeSession(Vec<RecapFile>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub took: Option<Duration>,
    pub sessions: usize,
    pub commits: Vec<String>,
    pub files: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recap {
    pub prompts: Vec<RecapPrompt>,
    pub output: RecapOutput,
    pub conclusion: Option<String>,
    pub facts: Facts,
}

fn recap_file(f: &FileRow) -> RecapFile {
    RecapFile { path: f.path.clone(), abs: f.abs.clone(), added: f.added, removed: f.removed }
}

/// Files by path, later cards' rows replacing earlier ones.
fn union(cards: &[&ArtCard]) -> Vec<RecapFile> {
    let mut by: BTreeMap<String, RecapFile> = BTreeMap::new();
    for f in cards.iter().flat_map(|c| &c.files) {
        by.insert(f.path.clone(), recap_file(f));
    }
    by.into_values().collect()
}

/// What one session's cards in the window changed: a single card as measured, several as their net diff.
fn session_output(cards: &[&ArtCard], diff: DiffFn) -> RecapOutput {
    if let [c] = cards {
        if c.computing {
            return RecapOutput::Computing;
        }
        return RecapOutput::Files {
            files: c.files.iter().map(recap_file).collect(),
            range: c.range.clone(),
            counts_hidden: c.range.is_none() || c.counts_hidden,
        };
    }
    let (first, last) = (cards.first().and_then(|c| c.range.as_ref()), cards.last().and_then(|c| c.range.as_ref()));
    let same_repo = cards.iter().all(|c| c.range.as_ref().is_some_and(|r| Some(&r.repo_root) == first.map(|f| &f.repo_root)));
    let (Some(first), Some(last), true) = (first, last, same_repo) else {
        return RecapOutput::Files { files: union(cards), range: None, counts_hidden: true };
    };
    let net = CardRange { repo_root: first.repo_root.clone(), before: first.before.clone(), after: last.after.clone(), label: "本站".into(), scope: "这一站" };
    match diff(&net) {
        None => RecapOutput::Computing,
        Some(Ok(changes)) => {
            let files = changes
                .iter()
                .map(|c| RecapFile { path: c.path.clone(), abs: net.repo_root.join(&c.path), added: c.added, removed: c.removed })
                .collect();
            RecapOutput::Files { files, range: Some(net), counts_hidden: false }
        }
        Some(Err(_)) => RecapOutput::Files { files: union(cards), range: None, counts_hidden: true },
    }
}

/// Several sessions' outputs in one list: the same path sums its counts; no single range spans them.
fn merge(outputs: Vec<RecapOutput>) -> RecapOutput {
    let mut single = None;
    let mut by: BTreeMap<String, RecapFile> = BTreeMap::new();
    let mut hidden = false;
    let count = outputs.len();
    for o in outputs {
        match o {
            RecapOutput::Computing => return RecapOutput::Computing,
            RecapOutput::WholeSession(_) => unreachable!("sessions are never whole"),
            RecapOutput::Files { files, range, counts_hidden } => {
                hidden |= counts_hidden;
                for f in &files {
                    by.entry(f.path.clone())
                        .and_modify(|e| {
                            e.added += f.added;
                            e.removed += f.removed;
                        })
                        .or_insert_with(|| f.clone());
                }
                single = Some(RecapOutput::Files { files, range, counts_hidden });
            }
        }
    }
    match (count, single) {
        (1, Some(one)) => one,
        _ => RecapOutput::Files { files: by.into_values().collect(), range: None, counts_hidden: hidden },
    }
}

/// `cards` are the linked sessions' task cards, oldest first; `commits` ("abc1234 subject") pass through to the facts.
pub fn build_recap(d: &CardDetail, cards: &[(SessionRef, Vec<ArtCard>)], diff: DiffFn, commits: &[String]) -> Recap {
    let window = station_window(d);
    let slack = Duration::from_millis(SAME_TURN_SLACK_MS);
    // The board's times are whole seconds, the cards' milliseconds: a card that started before the end of the
    // `started` second may be the turn that ran `gilvt board start` (it began just before), but only the latest
    // such card is — an earlier one is the previous station's turn. Cards from the next second on, up to the
    // `done` second, are this station's follow-ups.
    fn pick<'a>(cs: &'a [ArtCard], window: Option<Window>, slack: Duration) -> Vec<&'a ArtCard> {
        let Some(w) = window else { return cs.iter().collect() };
        let lead_from = w.from.checked_sub(slack).unwrap_or(UNIX_EPOCH);
        let body_from = w.from + Duration::from_secs(1);
        let lead = cs.iter().filter(|c| c.started_at.is_some_and(|at| at >= lead_from && at < body_from)).max_by_key(|c| c.started_at);
        lead.into_iter().chain(cs.iter().filter(|c| c.started_at.is_some_and(|at| at >= body_from && at <= w.to))).collect()
    }
    let picked: Vec<Vec<&ArtCard>> = cards
        .iter()
        .map(|(_, cs)| {
            let mut v = pick(cs, window, slack);
            v.sort_by_key(|c| c.started_at);
            v
        })
        .filter(|v| !v.is_empty())
        .collect();

    let mut prompts: Vec<RecapPrompt> = Vec::new();
    for c in picked.iter().flatten() {
        let at = c.started_at.unwrap_or(UNIX_EPOCH);
        for text in std::iter::once(&c.prompt).chain(&c.follow_up_prompts).filter(|t| !t.trim().is_empty()) {
            prompts.push(RecapPrompt { at, text: text.clone() });
        }
    }
    prompts.sort_by_key(|p| p.at);

    let output = if window.is_none() {
        let all: Vec<&ArtCard> = picked.iter().flatten().copied().collect();
        RecapOutput::WholeSession(union(&all))
    } else {
        merge(picked.iter().map(|cs| session_output(cs, diff)).collect())
    };
    let files = match &output {
        RecapOutput::Files { files, .. } | RecapOutput::WholeSession(files) => files.len(),
        RecapOutput::Computing => 0,
    };

    let mut linked: Vec<&SessionRef> = Vec::new();
    for l in d.card.sessions.iter().filter(|l| l.role != "created") {
        if !linked.contains(&&l.session) {
            linked.push(&l.session);
        }
    }
    let took = window.and_then(|w| w.to.duration_since(w.from).ok());
    Recap {
        prompts,
        output,
        conclusion: d.conclusion.clone(),
        facts: Facts { took, sessions: linked.len(), commits: commits.to_vec(), files },
    }
}

/// An inline style in a conclusion line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Bold,
    Code,
}

/// `line` without its `**bold**` / `` `code` `` markers, with the byte ranges they covered (an unclosed marker
/// stays as typed). The panel's own small Markdown: the app's renderer is the full preview's.
pub fn inline_marks(line: &str) -> (String, Vec<(std::ops::Range<usize>, Mark)>) {
    let (mut out, mut marks, mut rest) = (String::new(), Vec::new(), line);
    loop {
        let next = [("`", Mark::Code), ("**", Mark::Bold)].into_iter().filter_map(|(m, k)| rest.find(m).map(|i| (i, m, k))).min_by_key(|x| x.0);
        let Some((i, m, kind)) = next else { break };
        let after = &rest[i + m.len()..];
        let Some(end) = after.find(m).filter(|e| *e > 0) else { break };
        out.push_str(&rest[..i]);
        let start = out.len();
        out.push_str(&after[..end]);
        marks.push((start..out.len(), kind));
        rest = &after[end + m.len()..];
    }
    out.push_str(rest);
    (out, marks)
}

/// A list line's marker (「•」 for `- ` / `* `, `n.` for a numbered item) and its text.
pub fn list_item(line: &str) -> Option<(String, &str)> {
    if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
        return Some(("•".into(), rest));
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let rest = line[digits..].strip_prefix(". ").filter(|_| digits > 0)?;
    Some((line[..digits + 1].to_string(), rest))
}

/// Whether a prompt is longer than two lines `width` px wide at 12px (an estimate: wide characters 12px,
/// others 7px), so the panel clamps it and shows the 「展开」 cue.
pub fn prompt_clamped(text: &str, width: f32) -> bool {
    let lines: usize = text
        .lines()
        .map(|l| {
            let w: f32 = l.chars().map(|c| if (c as u32) < 0x1100 { 7. } else { 12. }).sum();
            ((w / width).ceil() as usize).max(1)
        })
        .sum();
    lines > 2
}
