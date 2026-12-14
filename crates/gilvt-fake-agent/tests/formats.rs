//! The fake's hook payloads and records against the recorded fixtures of gilvt-agent: every payload has
//! the fields the real CLI always sends for that event, and none it never sends; every record type the
//! fake writes exists in the fixtures and uses only fields seen there.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use common::{fixture_lines, fixtures, keys, keys_of, run, Opts, Run};
use gilvt_agent::{SubagentLoad, SubagentState, Timeline, TurnOutcome};
use gilvt_fake_agent::engine::Scripted;
use gilvt_fake_agent::keys::Key;
use gilvt_fake_agent::recorder::Trace;
use gilvt_fake_agent::scenario::Scenario;
use serde_json::Value;

/// Events no fixture recorded; their payloads follow the parsers (`gilvt-agent/src/{claude,codex}.rs`).
const CLAUDE_UNRECORDED: [&str; 2] = ["PostToolUseFailure", "StopFailure"];
const CODEX_UNRECORDED: [&str; 1] = ["PermissionRequest"];

/// A `thinking` step for both agents (no built-in Codex scenario has one).
const THINKING: &str = "[[step]]\nprompt = \"think\"\n[[step]]\nthinking = \"Plan it\"\nms = 10\n[[step]]\nreply = \"done\"\n[[step]]\nidle = true";

/// Every built-in run of `agent`, with keys that reach every branch (answers, rejections), and [`THINKING`].
fn runs(codex: bool) -> Vec<Run> {
    let cases: &[(&str, &[Key])] = if codex {
        &[
            ("codex-basic", &[]),
            ("codex-approve", &[Key::Enter]),
            ("codex-approve", &[Key::Esc]),
            ("timeline-codex", &[]),
            ("hist-codex", &[]),
            ("codex-subagents", &[]),
        ]
    } else {
        &[
            ("default", &[]),
            ("ask-question", &[Key::Enter]),
            ("ask-question", &[Key::Esc]),
            ("approve-bash", &[Key::Char('y')]),
            ("approve-bash", &[Key::Char('n')]),
            ("edit-files", &[]),
            ("todo", &[]),
            ("api-error", &[]),
            ("lite", &[]),
            ("timeline", &[]),
            ("long-tool", &[]),
            ("three-turns", &[]),
            ("lite-mixed", &[Key::Char('n')]),
            ("todo-states", &[]),
            ("hist-claude", &[]),
            ("subagents-parallel", &[]),
            ("subagents-background", &[]),
        ]
    };
    let thinking = Scenario::parse("thinking", &format!("agent = \"{}\"\n{THINKING}", if codex { "codex" } else { "claude" })).unwrap();
    cases
        .iter()
        .map(|(name, k)| (Scenario::builtin(name).unwrap(), k.to_vec()))
        .chain([(thinking, Vec::new())])
        .map(|(s, k)| run(&s, keys(k), Opts { prompt: Some("go".into()), ..Opts::default() }))
        .collect()
}

/// Fixture hook payloads by event (Notification: by `Notification/<type>`).
fn fixture_hooks(agent: &str) -> BTreeMap<String, Vec<Value>> {
    let mut by: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for p in fixture_lines(&fixtures().join(agent), &|n| n.starts_with("hooks-")) {
        by.entry(hook_kind(&p)).or_default().push(p);
    }
    by
}

fn hook_kind(p: &Value) -> String {
    let event = p["hook_event_name"].as_str().unwrap_or("").to_string();
    match p["notification_type"].as_str() {
        Some(t) if event == "Notification" => format!("{event}/{t}"),
        _ => event,
    }
}

fn union_and_intersection(values: &[Value]) -> (BTreeSet<String>, BTreeSet<String>) {
    let sets: Vec<BTreeSet<String>> = values.iter().map(keys_of).collect();
    let union = sets.iter().flatten().cloned().collect();
    let inter = sets.iter().skip(1).fold(sets[0].clone(), |acc, s| acc.intersection(s).cloned().collect());
    (union, inter)
}

/// Fields the interactive CLI sends with every event (`scratchpad_dir`): allowed on any event, even one only
/// recorded from another entrypoint (Claude's SessionEnd comes from the desktop app's run).
fn everywhere(agent: &str) -> BTreeSet<String> {
    let interactive = fixture_lines(&fixtures().join(agent), &|n| n == "hooks-interactive.jsonl");
    if interactive.is_empty() {
        return BTreeSet::new();
    }
    union_and_intersection(&interactive).1
}

fn check_hooks(codex: bool) {
    let (agent, unrecorded): (&str, &[&str]) = if codex { ("codex", &CODEX_UNRECORDED) } else { ("claude", &CLAUDE_UNRECORDED) };
    let recorded = fixture_hooks(agent);
    let common = everywhere(agent);
    let mut seen = BTreeSet::new();
    for r in runs(codex) {
        for (event, payload) in r.hooks() {
            assert_eq!(payload["hook_event_name"], event.as_str());
            let kind = hook_kind(&payload);
            seen.insert(kind.clone());
            let Some(fixture) = recorded.get(&kind) else {
                assert!(unrecorded.contains(&event.as_str()), "{agent} {kind}: no fixture recorded it; add it to *_UNRECORDED if intended");
                continue;
            };
            let (mut union, inter) = union_and_intersection(fixture);
            union.extend(common.iter().cloned());
            let keys = keys_of(&payload);
            let missing: Vec<_> = inter.difference(&keys).collect();
            let invented: Vec<_> = keys.difference(&union).collect();
            assert!(missing.is_empty() && invented.is_empty(), "{agent} {kind}: missing {missing:?}, not in fixtures {invented:?}");
        }
    }
    let must: &[&str] = if codex {
        &["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "PermissionRequest", "Stop", "SessionEnd"]
    } else {
        &[
            "SessionStart",
            "UserPromptSubmit",
            "PreToolUse",
            "PostToolUse",
            "PostToolUseFailure",
            "PermissionRequest",
            "Notification/permission_prompt",
            "Stop",
            "StopFailure",
            "SessionEnd",
        ]
    };
    for kind in must {
        assert!(seen.contains(*kind), "no built-in scenario sends {agent} {kind}");
    }
}

#[test]
fn claude_hook_payloads_match_the_fixtures() {
    check_hooks(false);
}

#[test]
fn codex_hook_payloads_match_the_fixtures() {
    check_hooks(true);
}

/// A record's kind: Claude `type[/subtype]`, Codex `type[/payload.type]`.
fn record_kind(r: &Value, codex: bool) -> String {
    let t = r["type"].as_str().unwrap_or("").to_string();
    let sub = if codex { r.pointer("/payload/type") } else { r.get("subtype") };
    match sub.and_then(Value::as_str) {
        Some(s) => format!("{t}/{s}"),
        None => t,
    }
}

/// Field names of a record, one level into `payload` / `message` (`payload.cwd`, `message.usage`).
fn record_keys(r: &Value) -> BTreeSet<String> {
    let mut keys = keys_of(r);
    for inner in ["payload", "message"] {
        if let Some(Value::Object(o)) = r.get(inner) {
            keys.extend(o.keys().map(|k| format!("{inner}.{k}")));
        }
    }
    keys
}

fn check_records(codex: bool) {
    let dir = if codex { "codex" } else { "claude" };
    let mut known: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for root in [fixtures().join(dir), fixtures().join(if codex { "history/home/.codex" } else { "history/home/.claude" })] {
        for r in fixture_lines(&root, &|n| !n.starts_with("hooks-")) {
            known.entry(record_kind(&r, codex)).or_default().extend(record_keys(&r));
        }
    }
    for run in runs(codex) {
        let subagent_lines = run.trace.iter().filter_map(|t| match t {
            Trace::SubagentLine { line, .. } => Some(serde_json::from_str::<Value>(line).unwrap()),
            _ => None,
        });
        for r in run.records().into_iter().chain(subagent_lines) {
            let kind = record_kind(&r, codex);
            let fields = known.get(&kind).unwrap_or_else(|| panic!("{dir}: record kind {kind} is in no fixture"));
            let invented: Vec<_> = record_keys(&r).into_iter().filter(|k| !fields.contains(k)).collect();
            assert!(invented.is_empty(), "{dir} {kind}: fields no fixture has: {invented:?}");
        }
    }
}

#[test]
fn claude_records_use_fixture_fields() {
    check_records(false);
}

#[test]
fn codex_records_use_fixture_fields() {
    check_records(true);
}

#[test]
fn claude_records_carry_what_gilvt_reads() {
    let r = run(&Scenario::builtin("ask-question").unwrap(), keys([Key::Enter]), Opts::default());
    let records = r.records();
    let mut parent: Option<Value> = None;
    for rec in &records {
        assert_eq!(rec["sessionId"], r.session_id.as_str());
        assert_eq!(rec["cwd"], r.cwd.to_str().unwrap());
        assert_eq!((rec["isSidechain"].as_bool(), rec["entrypoint"].as_str()), (Some(false), Some("cli")));
        assert!(rec["timestamp"].as_str().is_some_and(|t| t.ends_with('Z')));
        assert_eq!(rec["parentUuid"], parent.clone().unwrap_or(Value::Null), "one uuid chain");
        parent = Some(rec["uuid"].clone());
    }
    let uses: Vec<&Value> = records.iter().filter(|r| r.pointer("/message/content/0/type") == Some(&"tool_use".into())).collect();
    let results: Vec<&Value> = records.iter().filter(|r| r.pointer("/message/content/0/type") == Some(&"tool_result".into())).collect();
    assert_eq!(uses.len(), results.len());
    for (u, res) in uses.iter().zip(&results) {
        assert_eq!(u.pointer("/message/content/0/id"), res.pointer("/message/content/0/tool_use_id"), "paired");
        assert_eq!(res["sourceToolAssistantUUID"], u["uuid"]);
    }
    let reply = records.iter().rev().find(|r| r["type"] == "assistant").unwrap();
    assert!(reply.pointer("/message/usage/cache_read_input_tokens").and_then(Value::as_u64).is_some());
    assert_eq!(reply.pointer("/message/stop_reason"), Some(&"end_turn".into()));
    let ask = uses[0].pointer("/message/content/0/input/questions/0").unwrap();
    assert_eq!((ask["question"].as_str(), ask["options"][1]["label"].as_str()), (Some("Cats or dogs?"), Some("Dogs")));
}

/// Distinct `subagent_load()`s while the run's trace is replayed, in order.
fn loads(r: &Run) -> (Vec<SubagentLoad>, Timeline) {
    let mut seen: Vec<SubagentLoad> = Vec::new();
    let tl = r.replay(|tl| {
        let l = tl.subagent_load();
        if seen.last() != Some(&l) {
            seen.push(l);
        }
    });
    (seen, tl)
}

fn load(running: usize, background_running: usize, only_waiting: bool) -> SubagentLoad {
    SubagentLoad { running, background_running, only_waiting }
}

/// `want` appears in `seen` in this order (other loads may come between).
fn in_order(seen: &[SubagentLoad], want: &[SubagentLoad]) -> bool {
    let mut it = seen.iter();
    want.iter().all(|w| it.any(|s| s == w))
}

#[test]
fn parallel_subagents_count_down_in_gilvts_timeline() {
    let r = run(&Scenario::builtin("subagents-parallel").unwrap(), Vec::new(), Opts::default());
    let (seen, tl) = loads(&r);
    // Review Focus 1: both run while the parent only waits; they return one by one; never idle in between.
    assert!(in_order(&seen, &[load(2, 0, true), load(1, 0, true), load(0, 0, false)]), "{seen:?}");
    let two = seen.iter().position(|l| l.running == 2).unwrap();
    let zero = seen.iter().rposition(|l| l.running == 0 && !l.only_waiting).unwrap();
    assert!(seen[two..zero].iter().all(|l| l.only_waiting), "the parent only waits until both are back: {seen:?}");
    let subs = tl.subagents();
    let got: Vec<_> = subs.iter().map(|s| (s.name.as_str(), s.agent_type.as_deref(), s.background, s.state, s.steps)).collect();
    assert_eq!(
        got,
        [
            ("Survey the parser", Some("Explore"), false, SubagentState::Done, 3),
            ("Fix the lexer", Some("general-purpose"), false, SubagentState::Done, 3),
        ]
    );
    assert!(subs.iter().all(|s| s.agent_id.is_some() && s.current_step.is_none() && s.tokens.is_some()));
    assert_eq!(subs[0].files, Vec::<PathBuf>::new());
    assert_eq!(subs[1].files, [r.cwd.join("src/lexer.rs")]);
    assert_eq!(subs[1].result.as_deref(), Some("Fixed the off-by-one in the lexer. Tests pass."));
    assert_eq!(std::fs::read_to_string(r.cwd.join("src/lexer.rs")).unwrap(), "fn next_token() { /* fixed */ }\n");
    assert_eq!(tl.turns().len(), 1);
    assert_eq!(tl.turns()[0].outcome, TurnOutcome::Done);
}

#[test]
fn a_mid_run_subagent_shows_its_current_step() {
    let r = run(&Scenario::builtin("subagents-parallel").unwrap(), Vec::new(), Opts::default());
    let mut current = BTreeSet::new();
    r.replay(|tl| {
        for s in tl.subagents() {
            if let Some(step) = s.current_step {
                current.insert((s.name, step, s.steps));
            }
        }
    });
    assert!(current.iter().any(|(n, step, done)| n == "Fix the lexer" && step.starts_with("Edit") && *done == 1), "{current:?}");
}

#[test]
fn background_subagent_outlives_the_turn_in_gilvts_timeline() {
    let r = run(&Scenario::builtin("subagents-background").unwrap(), Vec::new(), Opts::default());
    let (seen, tl) = loads(&r);
    // Review Focus 2: the turn ends with it running (waiting on 1), then it finishes.
    assert!(in_order(&seen, &[load(1, 1, false), load(1, 1, true), load(0, 0, false)]), "{seen:?}");
    assert_eq!(tl.turns()[0].outcome, TurnOutcome::Done);
    let stop = r.hooks().into_iter().find(|(e, _)| e == "Stop").unwrap().1;
    assert_eq!(stop["background_tasks"][0]["status"], "running", "{stop}");
    let subs = tl.subagents();
    assert_eq!(subs.len(), 1);
    let s = &subs[0];
    assert_eq!((s.name.as_str(), s.background, s.state, s.steps), ("Run the full test suite", true, SubagentState::Done, 3));
    assert_eq!(s.files, [r.cwd.join("TEST-REPORT.md")]);
    assert_eq!(s.result.as_deref(), Some("All 212 tests passed. No flaky tests seen."));
    let notification = r.records().into_iter().rev().find(|rec| rec["origin"]["kind"] == "task-notification").expect("task-notification");
    assert!(notification.pointer("/message/content").and_then(Value::as_str).unwrap().starts_with("<task-notification>"));
}

#[test]
fn codex_subagents_count_down_in_gilvts_timeline() {
    let r = run(&Scenario::builtin("codex-subagents").unwrap(), Vec::new(), Opts::default());
    let (seen, tl) = loads(&r);
    assert!(in_order(&seen, &[load(2, 2, true), load(1, 1, true), load(0, 0, false)]), "{seen:?}");
    let subs = tl.subagents();
    let got: Vec<_> = subs.iter().map(|s| (s.name.as_str(), s.state)).collect();
    assert_eq!(got, [("parser_survey", SubagentState::Done), ("lexer_fix", SubagentState::Done)]);
    assert_eq!(subs[1].result.as_deref(), Some("Fixed the off-by-one in the lexer. Tests pass."));
    assert_eq!(std::fs::read_to_string(r.cwd.join("src/lexer.rs")).unwrap(), "fn next_token() { /* fixed */ }\n");
    assert_eq!(tl.turns()[0].outcome, TurnOutcome::Done);
}

#[test]
fn esc_while_waiting_interrupts_the_foreground_subagents() {
    let r = run(&Scenario::builtin("subagents-parallel").unwrap(), vec![Scripted::During(Key::Esc)], Opts::default());
    let tl = r.timeline();
    assert_eq!(tl.turns()[0].outcome, TurnOutcome::Interrupted);
    let states: Vec<_> = tl.subagents().iter().map(|s| s.state).collect();
    assert_eq!(states, [SubagentState::Interrupted, SubagentState::Interrupted]);
    assert_eq!(tl.subagent_load(), load(0, 0, false));
}
