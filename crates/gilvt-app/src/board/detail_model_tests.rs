use super::*;
use gilvt_board::{CardDetail, CardView, EventView, Kind, LinkView, ProjectRef, SessionRef, Status};
use std::path::PathBuf;
use std::time::Duration;

use crate::board::recap_model::{Facts, Recap, RecapOutput};
use crate::inspector::artifacts_model::{tests_support, ArtCard, CardRange, FileRow};

fn empty_recap() -> Recap {
    Recap { prompts: Vec::new(), output: RecapOutput::WholeSession(Vec::new()), conclusion: None, facts: Facts { took: None, sessions: 0, commits: Vec::new(), files: 0 } }
}

fn sref(id: &str) -> SessionRef {
    SessionRef { agent: "claude".into(), session_id: id.into() }
}

fn link(id: &str, role: &str) -> LinkView {
    LinkView { session: sref(id), role: role.into(), at: 100 }
}

fn ev(at: i64, kind: &str, text: &str, by: Option<&str>) -> EventView {
    EventView { at, kind: kind.into(), text: text.into(), session: by.map(sref) }
}

/// Station #12 「写测试」, 2nd of 3 on task #3 「看板」 in project gilvt.
fn detail(status: Status, siblings: Vec<(i64, Status)>, sessions: Vec<LinkView>) -> CardDetail {
    let position = (siblings.iter().position(|(id, _)| *id == 12).unwrap() + 1, siblings.len());
    CardDetail {
        card: CardView { id: 12, kind: Kind::Change, title: "写测试".into(), status: Some(status), notes: "先写失败的测试".into(), sessions, updated_at: 0, unread: false, last_event_at: 0, conclusion: None, doing_since: None },
        project: ProjectRef { id: 1, name: "gilvt".into(), path: PathBuf::from("/p") },
        task: Some((3, "看板".into())),
        position,
        events: vec![ev(100, "created", "", None), ev(160, "started", "", Some("s1")), ev(400, "done", "全部通过", Some("s1"))],
        conclusion: Some("全部通过".into()),
        siblings,
        missing: false,
    }
}

fn live_one(r: &SessionRef) -> Option<LiveSession> {
    (r.session_id == "s1" || r.session_id == "s2").then(|| LiveSession {
        session: r.clone(),
        name: format!("会话 {}", r.session_id),
        pane: if r.session_id == "s1" { 7 } else { 8 },
        location: "标签 1".into(),
        status_line: "● 执行中".into(),
        waiting: r.session_id == "s2",
        mark: None,
        last_event: Some("Bash cargo test".into()),
        todo: None,
        notes_pending: false,
    })
}

fn no_cards(_: &SessionRef) -> Vec<ArtCard> {
    Vec::new()
}

fn no_diff(_: &CardRange) -> Option<Result<Vec<gilvt_snapshot::FileChange>, String>> {
    None
}

fn b(d: &CardDetail, cards: &dyn Fn(&SessionRef) -> Vec<ArtCard>) -> Detail {
    build(d, &live_one, cards, &no_diff, &[])
}

#[test]
fn doing_lists_live_sessions_and_marks_waiting() {
    let d = detail(Status::Doing, vec![(11, Status::Done), (12, Status::Doing), (13, Status::Todo)], vec![link("s1", "started"), link("s2", "started"), link("s1", "done")]);
    let out = b(&d, &no_cards);
    assert_eq!(out.title, "写测试");
    assert_eq!(out.position, (2, 3));
    assert_eq!(out.mini_line, vec![Status::Done, Status::Doing, Status::Todo]);
    assert_eq!(out.notes, "先写失败的测试");
    let DetailBody::Doing { live, gone } = &out.body else { panic!("{:?}", out.body) };
    assert_eq!(live.iter().map(|l| l.session.session_id.as_str()).collect::<Vec<_>>(), ["s1", "s2"], "each session once");
    assert_eq!(live.iter().map(|l| l.waiting).collect::<Vec<_>>(), [false, true]);
    assert!(gone.is_empty());
    assert!(out.crumb.contains("gilvt") && out.crumb.contains("#3") && out.crumb.contains("看板"), "{}", out.crumb);
}

#[test]
fn left_sessions_show_as_gone() {
    let d = detail(Status::Doing, vec![(12, Status::Doing)], vec![link("s2", "created"), link("s1", "started"), link("old", "started")]);
    let DetailBody::Doing { live, gone } = b(&d, &no_cards).body else { panic!() };
    assert_eq!(live.len(), 1, "the session that only created it is not listed");
    assert_eq!(gone, vec![sref("old")]);
}

#[test]
fn todo_reports_previous_open_station() {
    let d = detail(Status::Todo, vec![(10, Status::Done), (11, Status::Doing), (12, Status::Todo)], Vec::new());
    assert_eq!(b(&d, &no_cards).body, DetailBody::Todo { prev_open: Some(11), is_next: false });
}

#[test]
fn todo_first_open_is_next() {
    let d = detail(Status::Todo, vec![(10, Status::Done), (11, Status::Dropped), (12, Status::Todo), (13, Status::Todo)], Vec::new());
    assert_eq!(b(&d, &no_cards).body, DetailBody::Todo { prev_open: None, is_next: true });
}

#[test]
fn done_shows_the_station_recap() {
    let d = detail(Status::Done, vec![(12, Status::Done)], vec![link("s1", "started"), link("s9", "done")]);
    let at = |s: u64| Some(std::time::UNIX_EPOCH + Duration::from_secs(s));
    let row = |p: &str, a: u32| FileRow { path: p.into(), abs: PathBuf::from("/p").join(p), status: 'M', added: a, removed: 0, binary: false, old_path: None };
    let cards = |r: &SessionRef| match r.session_id.as_str() {
        // In the window (160..400): kept. Before it: another station's work.
        "s1" => vec![
            ArtCard { started_at: at(50), prompt: "旧的".into(), files: vec![row("old.rs", 9)], ..tests_support::card(1) },
            ArtCard { started_at: at(200), prompt: "写测试".into(), files: vec![row("a.rs", 3)], ..tests_support::card(2) },
        ],
        _ => Vec::new(),
    };
    let out = build(&d, &live_one, &cards, &no_diff, &["abc1234 test".to_string()]);
    let DetailBody::Done { recap } = &out.body else { panic!("{:?}", out.body) };
    assert_eq!(recap.prompts.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["写测试"]);
    let RecapOutput::Files { files, .. } = &recap.output else { panic!("{:?}", recap.output) };
    assert_eq!(files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["a.rs"]);
    assert_eq!(recap.conclusion.as_deref(), Some("全部通过"));
    assert_eq!(recap.facts.took, Some(Duration::from_secs(240)));
    assert_eq!(recap.facts.sessions, 2);
    assert_eq!(recap.facts.commits, ["abc1234 test"]);
    assert_eq!(out.notes, "先写失败的测试");
    // 经过: every event, with its session.
    assert_eq!(out.history.len(), 3);
    assert_eq!(out.history[1].session, Some(sref("s1")));
    assert_eq!(out.history[1].session_name.as_deref(), Some("会话 s1"), "a live session goes by its name");
    assert_eq!(out.history[0].session, None);
}

#[test]
fn start_prompt_text() {
    assert_eq!(
        start_prompt(6, "看板界面", Some((3, "项目看板"))),
        "继续看板 #6「看板界面」（任务 #3 项目看板）。先运行 `gilvt board show 6` 查看要求，开始时 `gilvt board start 6`，完成后用 `gilvt board done 6 --note -` 从标准输入写结论，分四段：做了什么 / 关键决定（及原因） / 怎么验证的 / 遗留问题。"
    );
    assert_eq!(
        start_prompt(9, "修 bug", None),
        "继续看板 #9「修 bug」。先运行 `gilvt board show 9` 查看要求，开始时 `gilvt board start 9`，完成后用 `gilvt board done 9 --note -` 从标准输入写结论，分四段：做了什么 / 关键决定（及原因） / 怎么验证的 / 遗留问题。"
    );
}

#[test]
fn start_prompt_command_quotes_prompt() {
    use gilvt_agent::launch::{new_agent_command, shell_quote, NewAgent};
    let prompt = start_prompt(6, "it's \"x\" $(rm)", Some((3, "t")));
    let a = NewAgent { agent: gilvt_agent::AgentKind::Claude, dir: PathBuf::from("/p"), model: None, permission: None, prompt: Some(prompt.clone()) };
    let cmd = new_agent_command("claude", &a);
    let quoted = shell_quote(&prompt);
    assert!(quoted.starts_with('\''), "{quoted}");
    assert!(cmd.ends_with(&format!("claude {quoted}")), "{cmd}");
}

fn doing_with(pending: &[bool]) -> DetailBody {
    doing_with_waiting(pending, &[])
}

/// `waiting[i]`: live session `i` shows an approval / question dialog.
fn doing_with_waiting(pending: &[bool], waiting: &[bool]) -> DetailBody {
    let live = pending
        .iter()
        .enumerate()
        .map(|(i, p)| LiveSession {
            notes_pending: *p,
            waiting: waiting.get(i).copied().unwrap_or(false),
            pane: i as u64,
            ..live_one(&sref("s1")).unwrap()
        })
        .collect();
    DetailBody::Doing { live, gone: vec![sref("gone")] }
}

#[test]
fn notes_pending_truth_table() {
    // (live sessions' pending flags, writable) -> (notes_pending, placement)
    let cases: Vec<(&[bool], bool, bool, TellAgent)> = vec![
        (&[], true, false, TellAgent::Hidden),
        (&[false], true, false, TellAgent::Hidden),
        (&[true], true, true, TellAgent::One(0)),
        (&[true], false, false, TellAgent::Hidden),
        (&[false, false], true, false, TellAgent::Hidden),
        (&[false, true], true, true, TellAgent::PerCard(vec![1])),
        (&[true, true], true, true, TellAgent::PerCard(vec![0, 1])),
        (&[true, true], false, false, TellAgent::Hidden),
    ];
    for (flags, writable, pending, place) in cases {
        let body = doing_with(flags);
        assert_eq!(notes_pending(&body, writable), pending, "{flags:?} writable={writable}");
        assert_eq!(tell_agent(&body, writable), place, "{flags:?} writable={writable}");
    }
    // A session waiting for you is never offered the notes: Return would answer its dialog.
    let waiting_cases: Vec<(&[bool], &[bool], bool, TellAgent)> = vec![
        (&[true], &[true], false, TellAgent::Hidden),
        (&[true, true], &[true, false], true, TellAgent::PerCard(vec![1])),
        (&[true, true], &[true, true], false, TellAgent::Hidden),
    ];
    for (flags, waiting, pending, place) in waiting_cases {
        let body = doing_with_waiting(flags, waiting);
        assert_eq!(notes_pending(&body, true), pending, "{flags:?} waiting={waiting:?}");
        assert_eq!(tell_agent(&body, true), place, "{flags:?} waiting={waiting:?}");
    }
    for body in [DetailBody::Todo { prev_open: None, is_next: true }, DetailBody::Dropped, DetailBody::Done { recap: empty_recap() }] {
        assert!(!notes_pending(&body, true), "no live sessions outside doing");
    }
}

#[test]
fn resume_shows_on_gone_sessions_of_a_writable_board() {
    let gone = DetailBody::Doing { live: Vec::new(), gone: vec![sref("g")] };
    assert!(show_resume(&gone, true));
    assert!(!show_resume(&gone, false), "read-only board: hidden");
    assert!(!show_resume(&DetailBody::Doing { live: Vec::new(), gone: Vec::new() }, true));
    assert!(!show_resume(&DetailBody::Dropped, true));
    // Alongside a live one the gone card still offers it.
    assert!(show_resume(&doing_with(&[false]), true));
}

#[test]
fn doing_card_resumes_the_latest_gone_session_only_without_a_live_one() {
    let linked = [sref("old"), sref("new")];
    let none = |_: &SessionRef| false;
    assert_eq!(doing_resume(&linked, &none, true), Some(&sref("new")));
    assert_eq!(doing_resume(&linked, &none, false), None, "read-only board");
    let old_live = |s: &SessionRef| s.session_id == "old";
    assert_eq!(doing_resume(&linked, &old_live, true), None, "a live session gets 跳到会话 instead");
    assert_eq!(doing_resume(&[], &none, true), None);
}
