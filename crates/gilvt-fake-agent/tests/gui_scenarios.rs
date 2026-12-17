//! Anti-drift for the scenarios the GUI acceptance cases use (`tests/gui/cases/H`, `…/I`): like
//! `scenarios.rs`, each runs headless and what it produced goes through gilvt-agent's registry, timeline
//! and history parsers. Also pins the single source of truth: `crates/gilvt-fake-agent/scenarios/*.toml`
//! are the built-ins, and `tests/gui/scenarios/` holds only symlinks to them.

mod common;

use std::path::Path;

use common::{run, Opts, Run};
use gilvt_agent::{Item, ItemStatus, PlanState, TurnOutcome};
use gilvt_fake_agent::engine::Scripted;
use gilvt_fake_agent::keys::Key;
use gilvt_fake_agent::scenario::{Scenario, BUILTIN};

fn builtin(name: &str) -> Scenario {
    Scenario::builtin(name).unwrap()
}

/// The tool items of turn `turn`.
fn tool_items(r: &Run, turn: usize) -> Vec<gilvt_agent::ToolItem> {
    r.timeline().turns()[turn]
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Tool(t) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

fn names_and_statuses(items: &[gilvt_agent::ToolItem]) -> Vec<(&str, ItemStatus)> {
    items.iter().map(|t| (t.tool.as_str(), t.status.clone())).collect()
}

fn ends_idle(r: &Run) {
    let s = r.statuses();
    assert_eq!(&s[s.len() - 2..], &["idle".to_string(), "ended".to_string()][..], "{s:?}");
}

#[test]
fn timeline_has_edits_a_failure_with_its_error_lines_and_a_long_reply() {
    let r = run(&builtin("timeline"), vec![], Opts::default());
    ends_idle(&r);
    let items = tool_items(&r, 0);
    assert_eq!(
        names_and_statuses(&items),
        [
            ("Read", ItemStatus::Ok),
            ("Edit", ItemStatus::Ok),
            ("Write", ItemStatus::Ok),
            ("Bash", ItemStatus::Ok),
            ("Bash", ItemStatus::Failed { exit: Some(101) }),
            ("Bash", ItemStatus::Ok),
        ]
    );
    assert_eq!(items[1].lines, Some((2, 1)), "Edit: +2 −1");
    assert_eq!(items[2].lines, Some((1, 0)), "Write: +1");
    // H10's judge lists these: the marked lines, not the last three.
    assert_eq!(
        items[4].error_excerpt,
        [
            "Error: cannot find value `greeting` in this scope",
            "test tests::greets ... FAILED",
            "test result: FAILED. 1 passed; 1 failed; 0 ignored",
        ]
    );
    // H5: the thinking row the filters hide and 「全部」 brings back, before the first tool.
    match r.timeline().turns()[0].items.first() {
        Some(Item::Thinking { secs, text }) => {
            assert_eq!(text, &["Read README.md first, then edit it and run the tests."]);
            assert!(secs.is_some_and(|s| s >= 0.7), "{secs:?}: timed from the prompt record");
        }
        other => panic!("first item: {other:?}"),
    }
    assert_eq!(r.timeline().turns()[0].outcome, TurnOutcome::Done);
    assert!(r.text().contains("line 100: end of the long reply"));
    assert!(r.hooks().iter().any(|(e, p)| e == "PreToolUse" && p["tool_input"]["command"] == "echo early"), "anchored by a hook");
}

#[test]
fn timeline_codex_replaces_the_plan_and_counts_the_patch() {
    let r = run(&builtin("timeline-codex"), vec![], Opts::default());
    ends_idle(&r);
    let items = tool_items(&r, 0);
    let work: Vec<_> = items.iter().filter(|t| t.tool != "update_plan").collect();
    assert_eq!(work.iter().map(|t| t.tool.as_str()).collect::<Vec<_>>(), ["exec_command", "apply_patch", "exec_command"]);
    assert!(work.iter().all(|t| t.status == ItemStatus::Ok));
    assert_eq!(work[1].lines, Some((3, 1)), "apply_patch: +3 −1");
    let tl = r.timeline();
    let plan: Vec<(&str, PlanState)> = tl.plan().iter().map(|p| (p.text.as_str(), p.state)).collect();
    assert_eq!(plan, [("读代码", PlanState::Done), ("改代码", PlanState::Done), ("跑测试", PlanState::Done)]);
}

#[test]
fn timeline_live_runs_52_numbered_bash_calls_in_order() {
    let r = run(&builtin("timeline-live"), vec![], Opts::default());
    ends_idle(&r);
    let items = tool_items(&r, 0);
    assert_eq!(items.len(), 52);
    assert!(items.iter().all(|t| t.tool == "Bash" && t.status == ItemStatus::Ok));
    assert_eq!(items[0].detail.input[0].1, "echo step 01");
    assert_eq!(items[51].detail.input[0].1, "echo step 52");
}

#[test]
fn long_tool_runs_or_is_interrupted() {
    let r = run(&builtin("long-tool"), vec![], Opts::default());
    assert!(r.statuses().contains(&"tool:Bash(sleep 30)".to_string()), "{:?}", r.statuses());
    ends_idle(&r);
    let esc = run(&builtin("long-tool"), vec![Scripted::During(Key::Esc)], Opts::default());
    assert_eq!(esc.timeline().turns()[0].outcome, TurnOutcome::Interrupted);
    assert_eq!(names_and_statuses(&tool_items(&esc, 0)), [("Bash", ItemStatus::Interrupted)]);
}

#[test]
fn think_long_is_thinking_until_its_reply() {
    let r = run(&builtin("think-long"), vec![], Opts::default());
    let s = r.statuses();
    assert!(s.contains(&"thinking".to_string()), "gilvt sees 思考中 after the submitted prompt: {s:?}");
    ends_idle(&r);
    let tl = r.timeline();
    assert_eq!(tl.turns()[0].prompt, "Think for a while");
}

#[test]
fn long_title_has_a_long_prompt_and_a_long_command() {
    let r = run(&builtin("long-title"), vec![], Opts::default());
    assert!(r.statuses().iter().any(|s| s.starts_with("tool:Bash(cargo test")), "{:?}", r.statuses());
    ends_idle(&r);
    assert!(r.timeline().turns()[0].prompt.chars().count() > 100, "the title has to overflow a 240 px row");
}

#[test]
fn three_turns_one_failed() {
    let r = run(&builtin("three-turns"), vec![], Opts::default());
    let tl = r.timeline();
    let turns: Vec<(&str, &TurnOutcome)> = tl.turns().iter().map(|t| (t.prompt.as_str(), &t.outcome)).collect();
    assert_eq!(
        turns,
        [
            ("第一轮：列出文件", &TurnOutcome::Done),
            ("第二轮：拉取依赖", &TurnOutcome::Failed { message: "Network connection lost".into() }),
            ("第三轮：跑测试", &TurnOutcome::Done),
        ]
    );
    ends_idle(&r);
}

#[test]
fn monitor_slow_is_three_turns_with_a_slow_first_tool() {
    let scenario = builtin("monitor-slow");
    let r = run(&scenario, vec![], Opts::default());
    let tl = r.timeline();
    let turns: Vec<(&str, &TurnOutcome)> = tl.turns().iter().map(|t| (t.prompt.as_str(), &t.outcome)).collect();
    assert_eq!(
        turns,
        [
            ("第一轮：列出文件", &TurnOutcome::Done),
            ("第二轮：拉取依赖", &TurnOutcome::Failed { message: "Network connection lost".into() }),
            ("第三轮：跑测试", &TurnOutcome::Done),
        ]
    );
    ends_idle(&r);
    let first_tool = scenario.steps.iter().find_map(|s| match s {
        gilvt_fake_agent::scenario::Step::Tool(t) => Some(t.ms),
        _ => None,
    });
    assert!(first_tool.is_some_and(|ms| ms >= 3000), "running for several 1 s ticks: {first_tool:?}");
}

#[test]
fn monitor_slow_en_is_one_english_turn_with_a_slow_tool() {
    let scenario = builtin("monitor-slow-en");
    let r = run(&scenario, vec![], Opts::default());
    let tl = r.timeline();
    let turns: Vec<(&str, &TurnOutcome)> = tl.turns().iter().map(|t| (t.prompt.as_str(), &t.outcome)).collect();
    assert_eq!(turns, [("List the files slowly", &TurnOutcome::Done)]);
    assert!(tl.turns()[0].prompt.is_ascii(), "S8 asserts no Chinese outside user content, and the prompt names the session");
    ends_idle(&r);
    let first_tool = scenario.steps.iter().find_map(|s| match s {
        gilvt_fake_agent::scenario::Step::Tool(t) => Some(t.ms),
        _ => None,
    });
    assert!(first_tool.is_some_and(|ms| ms >= 3000), "running for several 1 s ticks: {first_tool:?}");
}

#[test]
fn lite_mixed_has_no_hooks_and_every_row_kind() {
    let k = vec![Scripted::Key(Key::Char('n')), Scripted::During(Key::Esc)];
    let r = run(&builtin("lite-mixed"), k, Opts::default());
    assert!(r.hooks().is_empty());
    let first = tool_items(&r, 0);
    assert_eq!(
        names_and_statuses(&first),
        [("Bash", ItemStatus::Ok), ("Bash", ItemStatus::Failed { exit: Some(101) }), ("Bash", ItemStatus::Denied)]
    );
    assert!(first.iter().all(|t| t.anchor.is_none()), "no hooks, no anchors");
    let tl = r.timeline();
    assert_eq!(tl.turns()[0].outcome, TurnOutcome::Done, "skip_tool continues the turn");
    assert_eq!(tl.turns()[1].outcome, TurnOutcome::Interrupted);
    // Transcript only: Claude records an Esc'd call like a rejection, so gilvt shows 已拒绝 (yellow, like
    // 已中断); with hooks the same call is Interrupted (`long_tool_runs_or_is_interrupted`).
    assert_eq!(names_and_statuses(&tool_items(&r, 1)), [("Bash", ItemStatus::Denied)]);
}

#[test]
fn todo_states_shows_all_three_then_completes() {
    let r = run(&builtin("todo-states"), vec![], Opts::default());
    assert!(r.text().contains("写测试") && r.text().contains("更新文档"));
    let tl = r.timeline();
    assert_eq!(tl.plan().len(), 3);
    assert!(tl.plan().iter().all(|p| p.state == PlanState::Done));
    ends_idle(&r);
}

#[test]
fn history_seeds_are_listed_with_two_turns() {
    let c = run(&builtin("hist-claude"), vec![], Opts { prompt: Some("i1 首条提示词".into()), ..Opts::default() });
    let e = gilvt_agent::parse_claude_session(&c.transcript).expect("listed");
    assert_eq!((e.turns, e.first_prompt.as_str(), e.session_id.as_str()), (2, "i1 首条提示词", c.session_id.as_str()));
    let x = run(&builtin("hist-codex"), vec![], Opts::default());
    let e = gilvt_agent::parse_codex_rollout(&x.transcript).expect("listed");
    assert_eq!((e.turns, e.first_prompt.as_str()), (2, "历史会话：检查测试"));
    assert_eq!(e.cwd, x.cwd);
    // Answered with no keys at all (a headless seed ends at the first thing that waits for one).
    assert_eq!((c.code, x.code), (0, 0));
}

fn read(r: &Run, name: &str) -> Option<String> {
    std::fs::read_to_string(r.cwd.join(name)).ok()
}

#[test]
fn artifacts_basic_writes_two_files_and_passes_a_test() {
    let r = run(&builtin("artifacts-basic"), vec![], Opts::default());
    ends_idle(&r);
    assert_eq!(read(&r, "hello.txt").as_deref(), Some("hello\n"));
    assert_eq!(read(&r, "README.md").as_deref(), Some("# Demo\n\nHello!\n"));
    let tl = r.timeline();
    assert_eq!(tl.turns()[0].reply, "Added hello.txt and updated README.md.");
    let items = tool_items(&r, 0);
    assert_eq!(names_and_statuses(&items), [("Write", ItemStatus::Ok), ("Edit", ItemStatus::Ok), ("Bash", ItemStatus::Ok)]);
}

#[test]
fn artifacts_turns_has_three_turns_and_rewrites_a_txt() {
    let r = run(&builtin("artifacts-turns"), vec![], Opts::default());
    ends_idle(&r);
    let tl = r.timeline();
    assert_eq!(tl.turns().len(), 3);
    assert_eq!(
        names_and_statuses(&tool_items(&r, 0)),
        [("Write", ItemStatus::Ok), ("Bash", ItemStatus::Failed { exit: Some(101) })]
    );
    assert!(tool_items(&r, 1).is_empty(), "turn 2 only replies");
    assert_eq!(tl.turns()[1].reply, "I changed a.txt and the test run failed.");
    assert_eq!(names_and_statuses(&tool_items(&r, 2)), [("Write", ItemStatus::Ok)]);
    assert_eq!(read(&r, "a.txt").as_deref(), Some("turn three\n"), "the last write wins");
}

#[test]
fn artifacts_followups_is_one_task_over_three_turns() {
    let r = run(&builtin("artifacts-followups"), vec![], Opts::default());
    ends_idle(&r);
    let tl = r.timeline();
    assert_eq!(tl.turns().len(), 3);
    for i in 0..3 {
        assert_eq!(names_and_statuses(&tool_items(&r, i)), [("Write", ItemStatus::Ok)], "turn {i}");
    }
    assert_eq!(read(&r, "a.txt").as_deref(), Some("one\ntwo\n"), "the second turn rewrites a.txt");
    assert_eq!(read(&r, "b.txt").as_deref(), Some("bee\n"));
}

#[test]
fn artifacts_many_writes_ten_files_in_one_turn() {
    let r = run(&builtin("artifacts-many"), vec![], Opts::default());
    ends_idle(&r);
    assert_eq!(r.timeline().turns().len(), 1);
    for i in 1..=10 {
        assert_eq!(read(&r, &format!("f{i:02}.txt")).as_deref(), Some("x\n"), "f{i:02}.txt");
    }
}

#[test]
fn artifacts_running_writes_before_a_thirty_second_tool() {
    let mut scenario = builtin("artifacts-running");
    // Esc would interrupt the thinking wait (which gives gilvt time for its `before` snapshot in the GUI);
    // headless there is nothing to wait for, so drop it and let Esc land on the long tool.
    scenario.steps.retain(|s| !matches!(s, gilvt_fake_agent::scenario::Step::Thinking { .. }));
    let r = run(&scenario, vec![Scripted::During(Key::Esc)], Opts::default());
    assert_eq!(read(&r, "live.txt").as_deref(), Some("live\n"), "written when the tool starts");
    assert_eq!(r.timeline().turns()[0].outcome, TurnOutcome::Interrupted, "still running when Esc came");
}

#[test]
fn one_source_of_truth_for_scenarios() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("scenarios");
    let gui_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/gui/scenarios");
    let names = |dir: &Path| {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter_map(|e| e.file_name().to_str()?.strip_suffix(".toml").map(str::to_string))
            .collect();
        v.sort();
        v
    };
    let mut builtins: Vec<String> = BUILTIN.iter().map(|(n, _)| n.to_string()).collect();
    builtins.sort();
    assert_eq!(names(&crate_dir), builtins, "every scenarios/*.toml is a built-in and vice versa");
    assert_eq!(names(&gui_dir), builtins, "tests/gui/scenarios lists exactly the built-ins");
    for name in &builtins {
        let link = gui_dir.join(format!("{name}.toml"));
        let target = std::fs::read_link(&link).unwrap_or_else(|_| panic!("{} must be a symlink", link.display()));
        assert_eq!(target, Path::new("../../../crates/gilvt-fake-agent/scenarios").join(format!("{name}.toml")));
    }
}

#[test]
fn remote_approval_waits_for_an_answer_then_ends_the_turn() {
    let r = run(&builtin("remote-approval"), common::keys([Key::Char('y')]), Opts::default());
    let s = r.statuses();
    assert!(s.contains(&"approval:Bash(make -C /tmp check)".to_string()), "{s:?}");
    ends_idle(&r);
    assert_eq!(r.timeline().turns()[0].outcome, TurnOutcome::Done);
    let no = run(&builtin("remote-approval"), common::keys([Key::Esc]), Opts::default());
    assert_eq!(no.timeline().turns()[0].outcome, TurnOutcome::Interrupted);
}

#[test]
fn hidden_cursor_hides_then_restores_the_cursor() {
    let s = builtin("hidden-cursor");
    assert!(s.hide_cursor);
    let typed = [Key::Paste("@/tmp/x.md ".into()), Key::CtrlU, Key::Char('/'), Key::Char('e'), Key::Char('x'), Key::Char('i'), Key::Char('t'), Key::Enter];
    let r = run(&s, common::keys(typed), Opts::default());
    let out = &r.screen;
    let hide = out.find("\x1b[?25l").expect("hides the cursor");
    let show = out.rfind("\x1b[?25h").expect("shows it again on exit");
    assert!(hide < show, "{out:?}");
    assert!(out.find("@/tmp/x.md").map_or(true, |p| hide < p && p < show), "{out:?}");
    ends_idle(&r);
}

/// A `gilvt` for the board scenarios. Reads (`list --json`, `next --json`) answer with what the real renderer
/// (`gilvt_board::list_json`, the card serialization `gilvt board next --json` prints) produces over a real
/// board in the state the scenario has reached, so a format change in gilvt-board breaks the test instead of the
/// scenario's `python3` parsing silently. Writes are logged as `cwd|args|stdin` and advance the stage.
fn stub_gilvt(dir: &Path, project: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    use gilvt_board::{Board, Op, Status};
    let (mut board, _) = Board::open(&dir.join("board.db")).unwrap();
    let state = dir.join("state");
    std::fs::create_dir_all(&state).unwrap();
    let dump = |board: &Board, stage: usize| {
        let snap = board.snapshot().unwrap();
        std::fs::write(state.join(format!("list-{stage}.json")), format!("{}\n", gilvt_board::list_json(&snap, Some(project), false))).unwrap();
        let next = board.next(project).unwrap().map(|id| serde_json::to_string(&board.card_detail(id).unwrap().card).unwrap());
        std::fs::write(state.join(format!("next-{stage}.json")), format!("{}\n", next.unwrap_or_else(|| "null".into()))).unwrap();
    };
    let project_dir = project.to_path_buf();
    dump(&board, 0);
    let task = board.apply(&Op::Add { project_dir: project_dir.clone(), title: "Board demo".into(), parent: None, task: true, note: None }, None, 1).unwrap().ids[0];
    dump(&board, 1);
    let titles = ["Data model", "CLI", "UI"].map(String::from).to_vec();
    let first = board.apply(&Op::AddMany { project_dir, parent: Some(task), titles }, None, 2).unwrap().ids[0];
    dump(&board, 2);
    board.apply(&Op::SetStatus { id: first, status: Status::Doing, note: None, by_user: false }, None, 3).unwrap();
    dump(&board, 3);
    let (bin, log) = (dir.join("gilvt-stub"), dir.join("calls.log"));
    let script = format!(
        r##"#!/bin/sh
state='{state}'
stage=$(cat "$state/stage" 2>/dev/null || echo 0)
in=""
case "$*" in *" -") in=$(cat | tr '\n' '/');; esac
case "$2" in
  list|next|show)
    echo "$PWD|$*|$in" >> '{log}'
    case "$*" in *--json*) cat "$state/$2-$stage.json";; *) echo "#$3 Data model";; esac;;
  *) echo "$PWD|$*|$in" >> '{log}'; echo $((stage + 1)) > "$state/stage"; echo "ok";;
esac
"##,
        state = state.display(),
        log = log.display()
    );
    std::fs::write(&bin, script).unwrap();
    std::fs::set_permissions(&bin, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    (bin, log)
}

fn with_stub(mut s: Scenario, stub: &Path) -> Scenario {
    for step in &mut s.steps {
        if let gilvt_fake_agent::scenario::Step::Tool(c) = step {
            if let Some(cmd) = c.input.get("command").and_then(|v| v.as_str()) {
                c.input["command"] = cmd.replace("gilvt board", &format!("{} board", stub.display())).into();
            }
        }
    }
    s
}

fn calls(log: &Path, cwd: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(log).unwrap();
    let prefix = format!("{}|", cwd.display());
    text.lines().map(|l| l.strip_prefix(&prefix).unwrap_or_else(|| panic!("ran in the session cwd: {l}")).to_string()).collect()
}

#[test]
fn board_split_creates_a_task_with_three_changes_then_starts_and_finishes_the_first() {
    let setup = common::Setup::new();
    let (stub, log) = stub_gilvt(setup.dir.path(), &setup.cwd);
    let s = with_stub(builtin("board-split"), &stub);
    let cwd = setup.cwd.clone();
    let r = common::run_in(setup, &s, vec![], Opts::default());
    ends_idle(&r);
    assert_eq!(
        calls(&log, &cwd),
        [
            "board add --task Board demo|",
            "board list --json|",
            "board add --under 1 -|Data model/CLI/UI/",
            "board next --json|",
            "board start 2|",
            "board list --json|",
            "board done 2 --note Data model done|",
        ]
        .map(String::from),
        "ids travel between steps through the shell"
    );
    assert_eq!(names_and_statuses(&tool_items(&r, 0)).iter().filter(|(_, s)| *s == ItemStatus::Ok).count(), 3);
}

#[test]
fn board_continue_shows_then_starts_the_card_named_in_the_prompt() {
    let setup = common::Setup::new();
    let (stub, log) = stub_gilvt(setup.dir.path(), &setup.cwd);
    let prompt = "继续看板 #7「CLI」（任务 #1 Board demo）。先运行 `gilvt board show 7`".to_string();
    // No `@scenario:`: the prompt alone selects the scenario.
    let (scenario, rest) = gilvt_fake_agent::scenario::select(None, Some(&prompt), Path::new("/nonexistent")).unwrap();
    assert_eq!((scenario.name.as_str(), rest.as_deref()), ("board-continue", Some(prompt.as_str())));
    let s = with_stub(scenario, &stub);
    let cwd = setup.cwd.clone();
    let r = common::run_in(setup, &s, vec![], Opts { prompt: rest, ..Opts::default() });
    ends_idle(&r);
    assert_eq!(calls(&log, &cwd), ["board show 7|", "board start 7|"].map(String::from));
    assert!(r.text().contains("Started board card #7."), "{}", r.text());
    // `@scenario:` still wins, and other prompts still get `default`.
    let (named, _) = gilvt_fake_agent::scenario::select(None, Some("@scenario:todo 继续看板 #1"), Path::new("/nonexistent")).unwrap();
    assert_eq!(named.name, "todo");
    let (other, _) = gilvt_fake_agent::scenario::select(None, Some("hello"), Path::new("/nonexistent")).unwrap();
    assert_eq!(other.name, "default");
}

#[test]
fn board_two_stations_starts_writes_and_finishes_two_cards_in_one_session() {
    let setup = common::Setup::new();
    let (stub, log) = stub_gilvt(setup.dir.path(), &setup.cwd);
    let s = with_stub(builtin("board-two-stations"), &stub);
    let cwd = setup.cwd.clone();
    // The second station's id comes from `next-station` in the cwd, as the GUI case writes it.
    std::fs::write(cwd.join("next-station"), "9\n").unwrap();
    let r = common::run_in(setup, &s, vec![], Opts { prompt: Some("继续看板 #7".into()), ..Opts::default() });
    ends_idle(&r);
    let conclusion = |file: &str, why: &str| format!("做了什么/写了 {file}/关键决定（及原因）/{why}/怎么验证的/cat {file}/遗留问题/无/");
    assert_eq!(
        calls(&log, &cwd),
        [
            "board start 7|".to_string(),
            format!("board done 7 --note -|{}", conclusion("a.txt", "只改一个文件，范围最小")),
            "board start 9|".to_string(),
            format!("board done 9 --note -|{}", conclusion("b.txt", "和第一站分开提交")),
        ],
        "both stations finish with a four-part conclusion on stdin"
    );
    let tl = r.timeline();
    assert_eq!(tl.turns().iter().map(|t| t.prompt.as_str()).collect::<Vec<_>>(), ["继续看板 #7", "接着做下一站（next-station 里的站）"]);
    assert_eq!(read(&r, "a.txt").as_deref(), Some("station one\n"));
    assert_eq!(read(&r, "b.txt").as_deref(), Some("station two\n"));
}

#[test]
fn exec_steps_run_in_cwd_with_env() {
    let text = r#"
[[step]]
prompt = "p"
[[step]]
tool = "Bash"
input = { command = "echo \"$PWD|$CARGO_PKG_NAME|$(cat)\"" }
exec = true
stdin = "in {prompt}"
[[step]]
tool = "Bash"
input = { command = "echo out; echo err >&2; exit 3" }
exec = true
[[step]]
reply = "r"
[[step]]
idle = true
"#;
    let r = run(&Scenario::parse("exec", text).unwrap(), vec![], Opts::default());
    let items = tool_items(&r, 0);
    assert_eq!(items[0].status, ItemStatus::Ok);
    assert_eq!(items[1].status, ItemStatus::Failed { exit: Some(3) }, "a non-zero exit fails the call");
    let screen = r.text();
    let want = format!("{}|gilvt-fake-agent|in p", r.cwd.display());
    assert!(screen.contains(&format!("⎿  {}|", r.cwd.display())), "stdout is the result (the line is cut at 80): {screen}");
    assert!(screen.contains("Error: Exit code 3"), "{screen}");
    // Recorded in the transcript as the tool result.
    let transcript = std::fs::read_to_string(&r.transcript).unwrap();
    assert!(transcript.contains(&want) && transcript.contains("out\\nerr"), "stdout, then stderr of a failed call: {transcript}");
}

#[test]
fn exec_is_only_for_bash_with_a_command() {
    for bad in [
        "[[step]]\ntool = \"Read\"\nexec = true\ninput = { command = \"x\" }",
        "[[step]]\ntool = \"Bash\"\nexec = true",
        "[[step]]\ntool = \"Bash\"\nstdin = \"x\"\ninput = { command = \"x\" }",
    ] {
        assert!(Scenario::parse("bad", bad).is_err(), "{bad}");
    }
}

#[test]
fn session_start_context_is_shown() {
    let json = r#"{"hookSpecificOutput":{"hookEventName":"SessionStart","additionalContext":"看板：任务 #1 Board demo\n下一个：#2 Data model"}}"#;
    let quiet = "[[step]]\nprompt = \"p\"\n[[step]]\nreply = \"r\"\n[[step]]\nidle = true";
    for agent in ["claude", "codex"] {
        let scenario = Scenario::parse("ctx", &format!("agent = \"{agent}\"\n{quiet}")).unwrap();
        let mut setup = common::Setup::new();
        setup.hook_stdout = Some(json.to_string());
        let r = common::run_in(setup, &scenario, vec![], Opts::default());
        let screen = r.text();
        assert!(screen.contains("⎿ SessionStart 注入：看板：任务 #1 Board demo\n"), "{agent}: {screen}");
        assert!(!screen.contains("下一个"), "{agent}: only the first line is drawn");
        let transcript = std::fs::read_to_string(&r.transcript).unwrap();
        assert!(transcript.contains("下一个：#2 Data model"), "{agent}: recorded in the transcript");
        // The injected context does not disturb the session as gilvt sees it.
        ends_idle(&r);
        // A hook that prints something else (or nothing) draws nothing.
        let mut plain = common::Setup::new();
        plain.hook_stdout = Some("not json".into());
        assert!(!common::run_in(plain, &scenario, vec![], Opts::default()).text().contains("SessionStart 注入"), "{agent}");
        assert!(!run(&scenario, vec![], Opts::default()).text().contains("SessionStart 注入"), "{agent}");
    }
}

#[test]
fn prompt_submit_context_is_shown() {
    let json = r#"{"hookSpecificOutput":{"hookEventName":"UserPromptSubmit","additionalContext":"[gilvt 项目看板] 用户更新了你正在做的站的备注：\n#14 数据层\n  用 sqlite"}}"#;
    let quiet = "[[step]]\nprompt = \"p\"\n[[step]]\nreply = \"r\"\n[[step]]\nidle = true";
    for agent in ["claude", "codex"] {
        let scenario = Scenario::parse("ctx", &format!("agent = \"{agent}\"\n{quiet}")).unwrap();
        let mut setup = common::Setup::new();
        setup.hook_stdout = Some(json.to_string());
        let r = common::run_in(setup, &scenario, vec![], Opts::default());
        let screen = r.text();
        assert!(
            screen.contains("⎿ UserPromptSubmit 注入：[gilvt 项目看板] 用户更新了你正在做的站的备注：\n    #14 数据层\n      用 sqlite\n"),
            "{agent}: {screen}"
        );
        // Only the event the output names: not drawn as SessionStart's.
        assert!(!screen.contains("SessionStart 注入"), "{agent}: {screen}");
        let transcript = std::fs::read_to_string(&r.transcript).unwrap();
        assert!(transcript.contains("用 sqlite"), "{agent}: recorded in the transcript");
        ends_idle(&r);
        assert!(!run(&scenario, vec![], Opts::default()).text().contains("UserPromptSubmit 注入"), "{agent}");
    }
}
