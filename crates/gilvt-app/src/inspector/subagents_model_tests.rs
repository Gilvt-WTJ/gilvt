use std::time::{Duration, UNIX_EPOCH};

use gilvt_agent::{AgentKind, ItemStatus, SubagentInfo, ToolItem, TurnOutcome};

use super::*;

fn at(s: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_000_000 + s)
}

fn sub(id: &str, name: &str, state: SubagentState, started: u64, ended: Option<u64>) -> Subagent {
    Subagent {
        id: id.into(),
        agent_id: None,
        name: name.into(),
        agent_type: None,
        background: false,
        state,
        started: Some(at(started)),
        ended: ended.map(at),
        current_step: None,
        steps: 0,
        tokens: None,
        result: None,
        files: Vec::new(),
    }
}

#[test]
fn no_subagents_draw_nothing() {
    assert_eq!(summary(&[], false, at(0)), None);
}

#[test]
fn title_rows_and_fold() {
    let mut a = sub("a", "查找调用点", SubagentState::Running, 10, None);
    a.current_step = Some("Grep(fn transition)".into());
    a.steps = 14;
    let b = sub("b", "写测试", SubagentState::Running, 5, None);
    let mut c = sub("c", "读设计文档", SubagentState::Done, 0, Some(32));
    c.steps = 5;
    let m = summary(&[a, b, c], false, at(82)).unwrap();
    assert_eq!(m.title, "Subagents 3 个 · 2 运行中 · 1 已完成");
    let ids: Vec<&str> = m.running.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["b", "a"], "running ones by start");
    assert_eq!(m.running[1].step_text, "执行中 Grep(fn transition)");
    assert_eq!(m.running[1].meta(), "1m12s · 14 步");
    assert_eq!(m.running[0].step_text, "运行中");
    assert_eq!(m.finished[0].step_text, "已完成");
    assert_eq!(m.finished[0].meta(), "32s · 5 步");
    assert!(!m.finished_expanded, "finished ones are folded by default");
    assert_eq!(m.finished_label(), "已完成 1 个");
}

#[test]
fn lost_counts_as_stopped() {
    let m = summary(&[sub("a", "x", SubagentState::Lost, 0, None), sub("b", "y", SubagentState::Failed, 0, Some(3))], true, at(9)).unwrap();
    assert_eq!(m.title, "Subagents 2 个 · 1 失败 · 1 已停止");
    let lost = m.finished.iter().find(|r| r.id == "a").unwrap();
    assert_eq!((lost.step_text.as_str(), lost.elapsed.as_deref()), ("已停止（无结果）", None));
}

fn bg_task(id: &str, done: bool) -> Item {
    bg_task_until(id, done, 1)
}

fn bg_task_until(id: &str, done: bool, ended: u64) -> Item {
    let mut t = ToolItem::new(id, "Task");
    t.status = ItemStatus::Ok;
    t.started = Some(at(0));
    t.ended = Some(at(ended));
    t.subagent = Some(SubagentInfo { agent_id: id.into(), background: true, done, ..Default::default() });
    Item::Tool(t)
}

fn turn(index: u32, items: Vec<Item>) -> Arc<Turn> {
    Arc::new(Turn { index, prompt: "p".into(), started: None, ended: None, outcome: TurnOutcome::Done, items, reply: String::new(), tokens: 0, steps: 0 })
}

#[test]
fn an_earlier_background_subagent_stays_until_seen() {
    let key = gilvt_agent::local_key(AgentKind::Claude, "s");
    let other = gilvt_agent::local_key(AgentKind::Claude, "o");
    let mut seen = Seen::default();
    let since = at(5);
    // `old` ended (at 1) before gilvt started (at 5): not listed.
    let turns = vec![turn(1, vec![bg_task("old", true), bg_task("bg", false)]), turn(2, vec![])];
    let running = Subagent::of(match &turns[0].items[1] {
        Item::Tool(t) => t,
        _ => unreachable!(),
    });
    let ids = |v: Vec<Subagent>| v.into_iter().map(|s| s.id).collect::<Vec<_>>();
    assert_eq!(ids(seen.list(&key, vec![running], &turns, since)), ["bg"]);
    // `bg` finishes: `Agents::subagents` drops it; the summary still lists it, frame after frame.
    let turns = vec![turn(1, vec![bg_task("old", true), bg_task_until("bg", true, 9)]), turn(2, vec![])];
    assert_eq!(ids(seen.list(&key, vec![], &turns, since)), ["bg"]);
    assert_eq!(ids(seen.list(&key, vec![], &turns, since)), ["bg"]);
    // Another session shown: `bg` was seen, it drops out.
    assert!(seen.list(&other, vec![], &[], since).is_empty());
    assert!(seen.list(&key, vec![], &turns, since).is_empty());
}

#[test]
fn a_never_shown_session_lists_what_finished_meanwhile() {
    let key = gilvt_agent::local_key(AgentKind::Claude, "s");
    let mut seen = Seen::default();
    let turns = vec![turn(1, vec![bg_task("bg", true)]), turn(2, vec![])];
    let listed = seen.list(&key, vec![], &turns, at(0));
    assert_eq!(listed.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["bg"], "first look: still listed");
    // One that ended before gilvt started is not.
    let mut seen = Seen::default();
    assert!(seen.list(&key, vec![], &turns, at(5)).is_empty());
}

#[test]
fn one_finished_while_not_shown_waits_for_the_user() {
    let key = gilvt_agent::local_key(AgentKind::Claude, "s");
    let mut seen = Seen::default();
    let turns = vec![turn(1, vec![]), turn(2, vec![])];
    assert!(seen.list(&key, vec![], &turns, at(0)).is_empty());
    seen.leave(); // inspector hidden
    let turns = vec![turn(1, vec![bg_task("bg", true)]), turn(2, vec![])];
    assert_eq!(seen.list(&key, vec![], &turns, at(0)).len(), 1, "finished while hidden: listed when shown again");
    seen.leave();
    assert!(seen.list(&key, vec![], &turns, at(0)).is_empty());
}
