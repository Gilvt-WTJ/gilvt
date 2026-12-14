//! The subagent summary on top of the inspector's 「过程」 tab (subagent-status spec §4): a title counting the
//! subagents by state, the running ones (by start), and the finished ones folded under 「已完成 N 个」. Pure:
//! `subagents_view` draws it, and a click on a row reveals the subagent in the timeline.
//!
//! Scope: the subagents of the latest turn and earlier background ones still running (`Agents::subagents`),
//! plus earlier background ones that finished since the user last looked ([`Seen`]).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::SystemTime;

use gilvt_agent::{Item, SessionKey, Subagent, SubagentState, Turn};

use super::model::elapsed_label;

/// One subagent line: 「⟳ 查找调用点   执行中 Grep "fn transition"   1m12s · 14 步」.
#[derive(Clone, Debug, PartialEq)]
pub struct SummaryRow {
    /// The spawner call's tool-use id (what the timeline reveals).
    pub id: String,
    pub name: String,
    pub state: SubagentState,
    /// 「执行中 Read(foo.rs)」 while running, else the state (「已完成」, 「已停止（无结果）」, …).
    pub step_text: String,
    /// Time so far (running) or taken (finished); None when unknown.
    pub elapsed: Option<String>,
    pub steps: usize,
}

impl SummaryRow {
    /// 「1m12s · 14 步」 (parts without a value left out).
    pub fn meta(&self) -> String {
        let mut parts: Vec<String> = self.elapsed.iter().cloned().collect();
        if self.steps > 0 {
            parts.push(crate::i18n::text("{} 步", "{} steps").replace("{}", &self.steps.to_string()));
        }
        parts.join(" · ")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SummaryModel {
    /// 「Subagents 3 个 · 2 运行中 · 1 已完成」.
    pub title: String,
    /// Running ones, earliest start first.
    pub running: Vec<SummaryRow>,
    /// Finished (done / failed / interrupted / lost), latest end first.
    pub finished: Vec<SummaryRow>,
    /// The finished rows are shown (they are folded under 「已完成 N 个」 by default).
    pub finished_expanded: bool,
}

impl SummaryModel {
    /// 「已完成 N 个」 / "N finished": the fold line over the finished rows.
    pub fn finished_label(&self) -> String {
        crate::i18n::text("已完成 {} 个", "{} finished").replace("{}", &self.finished.len().to_string())
    }
}

/// How the summary and the timeline name a subagent's state.
pub fn state_label(state: SubagentState) -> &'static str {
    match state {
        SubagentState::Running => crate::i18n::text("运行中", "Running"),
        SubagentState::Done => crate::i18n::text("已完成", "Done"),
        SubagentState::Failed => crate::i18n::text("失败", "Failed"),
        SubagentState::Interrupted => crate::i18n::text("已中断", "Interrupted"),
        SubagentState::Lost => crate::i18n::text("已停止（无结果）", "Stopped (no result)"),
    }
}

/// The title's count of one state: 「2 运行中」.
fn count_label(state: SubagentState, n: usize) -> String {
    let word = match state {
        SubagentState::Running => crate::i18n::text("运行中", "running"),
        SubagentState::Done => crate::i18n::text("已完成", "done"),
        SubagentState::Failed => crate::i18n::text("失败", "failed"),
        SubagentState::Interrupted => crate::i18n::text("中断", "interrupted"),
        SubagentState::Lost => crate::i18n::text("已停止", "stopped"),
    };
    format!("{n} {word}")
}

fn row(s: &Subagent, now: SystemTime) -> SummaryRow {
    let step_text = match (s.state, &s.current_step) {
        (SubagentState::Running, Some(step)) => crate::i18n::text("执行中 {}", "Running {}").replace("{}", step),
        (state, _) => state_label(state).to_string(),
    };
    let end = match s.state {
        SubagentState::Running => Some(now),
        _ => s.ended,
    };
    let elapsed = s.started.zip(end).and_then(|(a, b)| b.duration_since(a).ok()).map(elapsed_label);
    SummaryRow { id: s.id.clone(), name: s.name.clone(), state: s.state, step_text, elapsed, steps: s.steps }
}

/// The summary of `subs` (None: no subagents, nothing drawn).
pub fn summary(subs: &[Subagent], finished_expanded: bool, now: SystemTime) -> Option<SummaryModel> {
    if subs.is_empty() {
        return None;
    }
    let mut running: Vec<&Subagent> = subs.iter().filter(|s| s.state == SubagentState::Running).collect();
    running.sort_by_key(|s| s.started);
    let mut finished: Vec<&Subagent> = subs.iter().filter(|s| s.state != SubagentState::Running).collect();
    finished.sort_by_key(|s| std::cmp::Reverse(s.ended));
    let mut title = format!("Subagents {}", crate::i18n::text("{} 个", "{}").replace("{}", &subs.len().to_string()));
    for state in [SubagentState::Running, SubagentState::Done, SubagentState::Failed, SubagentState::Interrupted, SubagentState::Lost] {
        let n = subs.iter().filter(|s| s.state == state).count();
        if n > 0 {
            title.push_str(" · ");
            title.push_str(&count_label(state, n));
        }
    }
    Some(SummaryModel {
        title,
        running: running.into_iter().map(|s| row(s, now)).collect(),
        finished: finished.into_iter().map(|s| row(s, now)).collect(),
        finished_expanded,
    })
}

/// Finished background subagents dispatched in turns before the latest one (which `Agents::subagents` no
/// longer lists).
pub fn earlier_finished_background(turns: &[Arc<Turn>]) -> Vec<Subagent> {
    let Some((_, earlier)) = turns.split_last() else {
        return Vec::new();
    };
    earlier
        .iter()
        .flat_map(|t| t.items.iter())
        .filter_map(|item| match item {
            Item::Tool(t) if t.subagent.as_ref().is_some_and(|s| s.background) => Some(Subagent::of(t)),
            _ => None,
        })
        .filter(|s| s.state != SubagentState::Running)
        .collect()
}

/// Which earlier-turn background subagents the user has seen finished, per session. One shown finished
/// while the inspector shows its session stays listed until the inspector stops showing that session (another
/// session, another tab, hidden); then it is seen and drops out.
#[derive(Default)]
pub struct Seen {
    seen: HashMap<SessionKey, HashSet<String>>,
    /// The session shown now, and the finished ones shown for it since it was shown.
    viewing: Option<(SessionKey, HashSet<String>)>,
}

impl Seen {
    /// The subagents to list for `key`, shown now: `current` (`Agents::subagents`) plus the earlier-turn
    /// background ones of `turns` that finished at or after `since` (when gilvt started: a restart does not
    /// bring back old ones) and were not seen yet, whether or not the session was shown meanwhile.
    pub fn list(&mut self, key: &SessionKey, current: Vec<Subagent>, turns: &[Arc<Turn>], since: SystemTime) -> Vec<Subagent> {
        if self.viewing.as_ref().is_none_or(|(k, _)| k != key) {
            self.leave();
            self.viewing = Some((key.clone(), HashSet::new()));
        }
        let seen = self.seen.get(key);
        let extra: Vec<Subagent> = earlier_finished_background(turns)
            .into_iter()
            .filter(|s| s.ended.is_none_or(|e| e >= since))
            .filter(|s| !seen.is_some_and(|seen| seen.contains(&s.id)) && !current.iter().any(|c| c.id == s.id))
            .collect();
        if let Some((_, shown)) = self.viewing.as_mut() {
            shown.extend(extra.iter().map(|s| s.id.clone()));
        }
        current.into_iter().chain(extra).collect()
    }

    /// The inspector no longer shows the session it showed: what was shown for it is seen.
    pub fn leave(&mut self) {
        if let Some((key, shown)) = self.viewing.take() {
            self.seen.entry(key).or_default().extend(shown);
        }
    }
}

/// When this gilvt process started (first asked for at the first window: close enough).
pub fn process_start() -> SystemTime {
    static START: std::sync::OnceLock<SystemTime> = std::sync::OnceLock::new();
    *START.get_or_init(SystemTime::now)
}

#[cfg(test)]
#[path = "subagents_model_tests.rs"]
mod tests;
