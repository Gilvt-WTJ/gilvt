//! The subagent ledger: `Timeline::subagents()` / `Timeline::subagent_load()`.

mod common;

use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use common::lines;
use gilvt_agent::{AgentKind, Subagent, SubagentLoad, SubagentState, Timeline};
use serde_json::{json, Value};

fn feed(tl: &mut Timeline, records: &[Value]) {
    for r in records {
        tl.apply_transcript_line(&r.to_string());
    }
}

fn feed_sub(tl: &mut Timeline, agent_id: &str, records: &[Value]) {
    for r in records {
        tl.apply_subagent_line(agent_id, &r.to_string());
    }
}

fn prompt(text: &str) -> Value {
    json!({"type": "user", "timestamp": "2026-12-13T10:00:00.000Z", "message": {"role": "user", "content": text}})
}

fn tool_use(id: &str, name: &str, input: Value) -> Value {
    json!({"type": "assistant", "timestamp": "2026-12-13T10:00:01.000Z", "message": {
        "id": format!("msg_{id}"), "model": "claude-x", "usage": {"input_tokens": 10, "output_tokens": 5},
        "content": [{"type": "tool_use", "id": id, "name": name, "input": input}], "stop_reason": "tool_use"}})
}

fn task(id: &str, description: &str) -> Value {
    tool_use(
        id,
        "Task",
        json!({"subagent_type": "general-purpose", "description": description, "prompt": format!("do {id}")}),
    )
}

fn result(id: &str, content: &str, tool_use_result: Value) -> Value {
    json!({"type": "user", "timestamp": "2026-12-13T10:00:30.000Z", "toolUseResult": tool_use_result,
        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": content}]}})
}

fn async_launched(id: &str, agent_id: &str) -> Value {
    result(
        id,
        &format!("Async agent launched successfully.\nagentId: {agent_id}"),
        json!({"isAsync": true, "status": "async_launched", "agentId": agent_id}),
    )
}

fn end_turn(text: &str) -> Value {
    json!({"type": "assistant", "timestamp": "2026-12-13T10:00:05.000Z", "message": {
        "id": "msg_end", "model": "claude-x", "content": [{"type": "text", "text": text}], "stop_reason": "end_turn"}})
}

fn notification(agent_id: &str, id: &str) -> Value {
    json!({"type": "user", "timestamp": "2026-12-13T10:01:00.000Z", "message": {"role": "user", "content":
        format!("<task-notification>\n<task-id>{agent_id}</task-id>\n<tool-use-id>{id}</tool-use-id>\n<status>completed</status>\n<result>All done.</result>\n</task-notification>")}})
}

/// A subagent transcript record: one tool call.
fn sub_tool(id: &str, name: &str, input: Value) -> Value {
    json!({"type": "assistant", "isSidechain": true, "timestamp": "2026-12-13T10:00:02.000Z", "message": {
        "id": format!("sub_{id}"), "model": "claude-x", "usage": {"input_tokens": 100, "output_tokens": 20},
        "content": [{"type": "tool_use", "id": id, "name": name, "input": input}], "stop_reason": "tool_use"}})
}

fn sub_result(id: &str) -> Value {
    json!({"type": "user", "isSidechain": true, "timestamp": "2026-12-13T10:00:03.000Z", "parentUuid": "x",
        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": id, "content": "ok"}]}})
}

fn only(tl: &Timeline) -> Subagent {
    let subs = tl.subagents();
    assert_eq!(subs.len(), 1, "{subs:#?}");
    subs.into_iter().next().unwrap()
}

fn by_id(tl: &Timeline, id: &str) -> Subagent {
    tl.subagents()
        .into_iter()
        .find(|s| s.id == id)
        .unwrap_or_else(|| panic!("no {id}"))
}

#[test]
fn foreground_running_then_done() {
    let mut tl = Timeline::new(AgentKind::Claude);
    feed(
        &mut tl,
        &[prompt("look into it"), task("toolu_t", "Explore the code")],
    );
    tl.link_subagent("a1", "toolu_t");
    feed_sub(
        &mut tl,
        "a1",
        &[sub_tool(
            "toolu_r",
            "Read",
            json!({"file_path": "/src/foo.rs"}),
        )],
    );
    let s = only(&tl);
    assert_eq!(
        (s.name.as_str(), s.agent_type.as_deref()),
        ("Explore the code", Some("general-purpose"))
    );
    assert_eq!(s.agent_id.as_deref(), Some("a1"));
    assert!(!s.background);
    assert_eq!(s.state, SubagentState::Running);
    assert_eq!(s.current_step.as_deref(), Some("Read(foo.rs)"));
    assert_eq!(s.steps, 0);
    assert_eq!(s.tokens, Some(120));

    feed_sub(&mut tl, "a1", &[sub_result("toolu_r")]);
    let s = only(&tl);
    assert_eq!((s.steps, s.current_step.clone()), (1, None));

    let report = "Found it. The bug is in foo.\n\nDetails:\n- line 3";
    feed(
        &mut tl,
        &[result(
            "toolu_t",
            report,
            json!({"status": "completed", "agentId": "a1", "content": [{"type": "text", "text": report}]}),
        )],
    );
    let s = only(&tl);
    assert_eq!(s.state, SubagentState::Done);
    assert_eq!(s.result.as_deref(), Some(report));
    assert!(s.ended.is_some());
}

#[test]
fn parallel_load() {
    let mut tl = Timeline::new(AgentKind::Claude);
    feed(
        &mut tl,
        &[
            prompt("two at once"),
            task("toolu_1", "one"),
            task("toolu_2", "two"),
        ],
    );
    assert_eq!(
        tl.subagent_load(),
        SubagentLoad {
            running: 2,
            background_running: 0,
            only_waiting: true
        }
    );
    feed(
        &mut tl,
        &[tool_use("toolu_b", "Bash", json!({"command": "ls"}))],
    );
    let load = tl.subagent_load();
    assert_eq!((load.running, load.only_waiting), (2, false));
}

#[test]
fn background_survives_turn_end() {
    let mut tl = Timeline::new(AgentKind::Claude);
    feed(
        &mut tl,
        &[
            prompt("in the background"),
            task("toolu_bg", "Watch"),
            async_launched("toolu_bg", "abg"),
        ],
    );
    feed(&mut tl, &[end_turn("Started it.")]);
    let s = only(&tl);
    assert!(s.background);
    assert_eq!(s.state, SubagentState::Running);
    assert_eq!(
        tl.subagent_load(),
        SubagentLoad {
            running: 1,
            background_running: 1,
            only_waiting: true
        }
    );

    feed(&mut tl, &[notification("abg", "toolu_bg")]);
    let s = only(&tl);
    assert_eq!(s.state, SubagentState::Done);
    assert_eq!(s.result.as_deref(), Some("All done."));
    assert_eq!(
        tl.subagent_load(),
        SubagentLoad {
            running: 0,
            background_running: 0,
            only_waiting: false
        }
    );
    // Finished subagents of earlier turns are not listed.
    feed(&mut tl, &[prompt("next")]);
    assert!(tl.subagents().is_empty());
}

#[test]
fn background_is_listed_in_later_turns_while_running() {
    let mut tl = Timeline::new(AgentKind::Claude);
    feed(
        &mut tl,
        &[
            prompt("bg"),
            task("toolu_bg", "Watch"),
            async_launched("toolu_bg", "abg"),
            end_turn("ok"),
        ],
    );
    feed(&mut tl, &[prompt("meanwhile"), end_turn("ok")]);
    assert_eq!(only(&tl).id, "toolu_bg");
    assert_eq!(
        tl.subagent_load(),
        SubagentLoad {
            running: 1,
            background_running: 1,
            only_waiting: true
        }
    );
    feed(&mut tl, &[notification("abg", "toolu_bg")]);
    assert!(tl.subagents().is_empty());
    assert_eq!(tl.subagent_load().running, 0);
}

#[test]
fn background_ends_with_its_transcript() {
    let mut tl = Timeline::new(AgentKind::Claude);
    feed(
        &mut tl,
        &[
            prompt("bg"),
            task("toolu_bg", "Watch"),
            async_launched("toolu_bg", "abg"),
            end_turn("ok"),
        ],
    );
    feed_sub(
        &mut tl,
        "abg",
        &[
            json!({"type": "assistant", "isSidechain": true, "timestamp": "2026-12-13T10:00:09.000Z",
        "message": {"id": "sub_end", "model": "claude-x", "content": [{"type": "text", "text": "Nothing changed."}],
            "stop_reason": "end_turn"}}),
        ],
    );
    let s = only(&tl);
    assert_eq!(
        (s.state, s.result.as_deref()),
        (SubagentState::Done, Some("Nothing changed."))
    );
}

#[test]
fn interrupt_marks_foreground_only() {
    let mut tl = Timeline::new(AgentKind::Claude);
    feed(
        &mut tl,
        &[
            prompt("both"),
            task("toolu_bg", "Background"),
            async_launched("toolu_bg", "abg"),
            task("toolu_fg", "Foreground"),
            json!({"type": "user", "timestamp": "2026-12-13T10:00:20.000Z",
            "message": {"role": "user", "content": [{"type": "text", "text": "[Request interrupted by user]"}]}}),
        ],
    );
    assert_eq!(by_id(&tl, "toolu_fg").state, SubagentState::Interrupted);
    assert_eq!(by_id(&tl, "toolu_bg").state, SubagentState::Running);
}

#[test]
fn hook_then_transcript_counts_once() {
    let mut tl = Timeline::new(AgentKind::Claude);
    let at = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    tl.apply_hook("UserPromptSubmit", &json!({"prompt": "go"}), None, at);
    tl.apply_hook(
        "SubagentStart",
        &json!({"agent_id": "a1", "agent_type": "general-purpose"}),
        None,
        at,
    );
    let input =
        json!({"subagent_type": "general-purpose", "description": "Look", "prompt": "do toolu_t"});
    tl.apply_hook(
        "PreToolUse",
        &json!({"tool_use_id": "toolu_t", "tool_name": "Task", "tool_input": input}),
        None,
        at,
    );
    assert_eq!(tl.subagent_load().running, 1);
    feed(&mut tl, &[prompt("go"), task("toolu_t", "Look")]);
    assert_eq!(tl.subagent_load().running, 1);
    assert_eq!(tl.subagents().len(), 1);
}

#[test]
fn files_are_collected() {
    let mut tl = Timeline::new(AgentKind::Claude);
    feed(&mut tl, &[prompt("edit"), task("toolu_t", "Edit things")]);
    tl.link_subagent("a1", "toolu_t");
    feed_sub(
        &mut tl,
        "a1",
        &[
            sub_tool(
                "toolu_e1",
                "Edit",
                json!({"file_path": "a.rs", "old_string": "x", "new_string": "y"}),
            ),
            sub_tool(
                "toolu_w",
                "Write",
                json!({"file_path": "b.rs", "content": "z"}),
            ),
            sub_tool(
                "toolu_e2",
                "Edit",
                json!({"file_path": "a.rs", "old_string": "y", "new_string": "x"}),
            ),
            sub_tool("toolu_r", "Read", json!({"file_path": "c.rs"})),
        ],
    );
    assert_eq!(
        only(&tl).files,
        [PathBuf::from("a.rs"), PathBuf::from("b.rs")]
    );
}

#[test]
fn name_falls_back_to_type_then_subagent() {
    let mut tl = Timeline::new(AgentKind::Claude);
    feed(
        &mut tl,
        &[
            prompt("names"),
            tool_use(
                "toolu_a",
                "Task",
                json!({"subagent_type": "Explore", "prompt": "x"}),
            ),
            tool_use("toolu_b", "Agent", json!({"prompt": "y"})),
        ],
    );
    assert_eq!(by_id(&tl, "toolu_a").name, "Explore");
    assert_eq!(by_id(&tl, "toolu_b").name, "subagent");
}

#[test]
fn failed_parent_is_failed() {
    let mut tl = Timeline::new(AgentKind::Claude);
    feed(
        &mut tl,
        &[
            prompt("fail"),
            task("toolu_t", "Try"),
            json!({"type": "user", "timestamp": "2026-12-13T10:00:30.000Z",
        "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "toolu_t", "is_error": true, "content": "boom"}]}}),
        ],
    );
    assert_eq!(only(&tl).state, SubagentState::Failed);
}

#[test]
fn codex_spawn_and_wait() {
    let mut tl = Timeline::new(AgentKind::Codex);
    let rollout = lines("codex/rollout-processes.jsonl");
    for line in &rollout[..8] {
        tl.apply_transcript_line(line);
    }
    // `wait` on the spawned agent (collab `wait { ids }`), still open.
    let wait = json!({"timestamp": "2026-10-04T00:00:07.500Z", "type": "response_item", "payload": {"type": "function_call",
        "name": "wait", "namespace": "collaboration", "arguments": "{\"ids\":[\"thread-review\"],\"timeout_ms\":30000}",
        "call_id": "call_wait_agent"}});
    tl.apply_transcript_line(&wait.to_string());
    let s = only(&tl);
    assert_eq!(
        (s.id.as_str(), s.name.as_str(), s.state),
        ("call_spawn", "reviewer", SubagentState::Running)
    );
    assert_eq!(s.agent_id.as_deref(), Some("thread-review"));
    assert_eq!(
        tl.subagent_load(),
        SubagentLoad {
            running: 1,
            background_running: 1,
            only_waiting: true
        }
    );

    for line in &rollout[8..] {
        tl.apply_transcript_line(line);
    }
    assert_eq!(only(&tl).state, SubagentState::Done);
    assert_eq!(tl.subagent_load().running, 0);
}

#[test]
fn codex_real_spawn_lifecycle() {
    // Codex 2026-12 multi-agent rollout (sanitized): `spawn_agent {task_name, message}`, SubAgentActivity
    // started / completed, the child's progress and final answer as `agent_message` records to `/root`.
    let mut tl = Timeline::new(AgentKind::Codex);
    let rollout = lines("codex/rollout-subagent-real.jsonl");
    let feed_to = |tl: &mut Timeline, from: usize, to: usize| {
        for line in &rollout[from..to] {
            tl.apply_transcript_line(line);
        }
    };
    feed_to(&mut tl, 0, 5);
    let s = only(&tl);
    assert_eq!(
        (s.name.as_str(), s.state),
        ("runtime", SubagentState::Running)
    );
    assert_eq!(s.agent_id.as_deref(), Some("thread-runtime"));
    assert_eq!(
        tl.subagent_load(),
        SubagentLoad {
            running: 1,
            background_running: 1,
            only_waiting: true
        }
    );

    // The parent runs a command of its own meanwhile: not only waiting.
    feed_to(&mut tl, 5, 6);
    assert!(!tl.subagent_load().only_waiting);
    feed_to(&mut tl, 6, 9);
    assert!(
        tl.subagent_load().only_waiting,
        "back to waiting after its command"
    );
    assert_eq!(only(&tl).state, SubagentState::Running);

    feed_to(&mut tl, 9, 12);
    let s = only(&tl);
    assert_eq!(s.state, SubagentState::Done);
    assert_eq!(
        s.result.as_deref(),
        Some("Checked the guide and the tests. Nothing was run.\n\nDetails follow.")
    );
    assert_eq!(
        tl.subagent_load(),
        SubagentLoad {
            running: 0,
            background_running: 0,
            only_waiting: false
        }
    );
    feed_to(&mut tl, 12, 13);
    assert_eq!(only(&tl).state, SubagentState::Done);
}
