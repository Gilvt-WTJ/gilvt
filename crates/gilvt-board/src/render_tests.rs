use crate::ops_tests::{add_change, add_task, new_board, proj};
use crate::{applied_text, export_markdown, list_json, list_text, show_text, summary, summary_with_seen, Op, SessionRef, Status};

fn set(b: &mut crate::Board, id: i64, status: Status) {
    b.apply(&Op::SetStatus { id, status, note: None, by_user: false }, None, 10).unwrap();
}

#[test]
fn list_text_shape() {
    let (_d, mut b) = new_board();
    let t = add_task(&mut b, "项目看板");
    let c1 = add_change(&mut b, Some(t), "gilvt board 数据层");
    let c2 = add_change(&mut b, Some(t), "gilvt board 命令行");
    add_change(&mut b, Some(t), "看板界面");
    set(&mut b, c1, Status::Done);
    set(&mut b, c2, Status::Doing);
    add_change(&mut b, None, "零散事项");
    let snap = b.snapshot().unwrap();
    let text = list_text(&snap, Some(&proj()), false);
    let want = format!(
        "任务 #{t} 项目看板 1/3\n  进行中  #{c2} gilvt board 命令行\n  待做    #{} 看板界面\n未分组\n  待做    #{} 零散事项\n",
        c2 + 1,
        c2 + 2
    );
    assert_eq!(text, want);
    let all = list_text(&snap, Some(&proj()), true);
    assert!(all.contains(&format!("  完成    #{c1} gilvt board 数据层\n")));
    assert_eq!(list_text(&snap, Some(std::path::Path::new("/nope")), false), "没有未完成的事项\n");
}

#[test]
fn list_text_hides_finished_tasks_and_labels_projects() {
    let (_d, mut b) = new_board();
    let t = add_task(&mut b, "done task");
    let c = add_change(&mut b, Some(t), "c");
    set(&mut b, c, Status::Done);
    let snap = b.snapshot().unwrap();
    assert_eq!(list_text(&snap, None, false), "没有未完成的事项\n");
    let all = list_text(&snap, None, true);
    assert!(all.starts_with("项目 proj-a（目录不存在）\n任务 #1 done task 1/1 [完成]\n"), "{all}");
}

#[test]
fn list_all_projects_over_500_lists_open_only() {
    let (_d, mut b) = new_board();
    let t = add_task(&mut b, "big");
    let titles: Vec<String> = (0..500).map(|i| format!("c{i}")).collect();
    b.apply(&Op::AddMany { project_dir: proj(), parent: Some(t), titles }, None, 1).unwrap();
    set(&mut b, t + 1, Status::Done);
    let snap = b.snapshot().unwrap();
    assert!(list_text(&snap, Some(&proj()), true).contains("c0"));
    let all_projects = list_text(&snap, None, true);
    assert!(!all_projects.contains("  完成"));
    assert!(all_projects.ends_with("（卡片超过 500 张，只列出未完成的）\n"));
    let v = list_json(&snap, None, true);
    assert_eq!(v["projects"][0]["tasks"][0]["changes"].as_array().unwrap().len(), 499);
}

#[test]
fn summary_caps_at_max_lines_and_none_when_empty() {
    let (_d, mut b) = new_board();
    assert_eq!(summary(&b.snapshot().unwrap(), &proj(), 15), None);
    let t = add_task(&mut b, "任务");
    let titles: Vec<String> = (0..20).map(|i| format!("c{i}")).collect();
    b.apply(&Op::AddMany { project_dir: proj(), parent: Some(t), titles }, None, 1).unwrap();
    set(&mut b, t + 20, Status::Doing);
    let s = summary(&b.snapshot().unwrap(), &proj(), 15).unwrap();
    let lines: Vec<&str> = s.lines().collect();
    assert_eq!(lines[0], "[gilvt 项目看板 · proj-a]");
    assert_eq!(lines[1], format!("  进行中  #{} c19（#{t} 任务）", t + 20));
    let hints = &lines[lines.len() - 4..];
    assert_eq!(
        hints,
        [
            "开始一个 change 前 `gilvt board start <id>`，",
            "做完 `gilvt board done <id> --note -` 从标准输入写结论，",
            "分四段：做了什么 / 关键决定（及原因） / 怎么验证的 / 遗留问题；",
            "新拆出的 change 用 `gilvt board add --under <任务id>`。"
        ]
    );
    let body = &lines[..lines.len() - 4];
    assert_eq!(body.len(), 15);
    // 20 open items; header + 13 shown + the overflow line = 15, 7 hidden.
    assert_eq!(*body.last().unwrap(), "… 另有 7 项，运行 gilvt board list 查看");
    // Everything done: nothing to remind about.
    for i in 1..=20 {
        set(&mut b, t + i, Status::Done);
    }
    assert_eq!(summary(&b.snapshot().unwrap(), &proj(), 15), None);
}

#[test]
fn summary_without_overflow_has_no_ellipsis() {
    let (_d, mut b) = new_board();
    add_change(&mut b, None, "only one");
    let s = summary(&b.snapshot().unwrap(), &proj(), 15).unwrap();
    assert_eq!(s.lines().count(), 1 + 1 + 4);
    assert!(!s.contains('…'));
}

#[test]
fn export_markdown_matches_spec_format() {
    let (_d, mut b) = new_board();
    let t = add_task(&mut b, "项目看板");
    b.apply(&Op::SetNotes { id: t, text: "第一行\n第二行".into() }, None, 1).unwrap();
    let c1 = add_change(&mut b, Some(t), "数据层");
    let c2 = add_change(&mut b, Some(t), "命令行");
    let sess = SessionRef { agent: "claude".into(), session_id: "abc123".into() };
    b.apply(&Op::SetNotes { id: c1, text: "用 SQLite".into() }, None, 1).unwrap();
    b.apply(&Op::SetStatus { id: c1, status: Status::Done, note: None, by_user: false }, Some(&sess), 1_800_000_000).unwrap();
    set(&mut b, c2, Status::Doing);
    add_change(&mut b, None, "零散");
    let md = export_markdown(&b, Some(&proj())).unwrap();
    let at = crate::timefmt::local_iso_minute(1_800_000_000);
    let c0 = crate::timefmt::local_iso_minute(100);
    let c10 = crate::timefmt::local_iso_minute(10);
    let want = format!(
        "# 项目 proj-a\n  path: {}\n\n## [~] #{t} 项目看板\n  > 第一行\n  > 第二行\n  > {c0} created\n- [x] #{c1} 数据层\n  > 用 SQLite\n  > {c0} created\n  > {at} done\n  @ claude abc123 done {at}\n- [~] #{c2} 命令行\n  > {c10} started\n  > {c0} created\n\n## 未分组\n- [ ] #{} 零散\n  > {c0} created\n",
        proj().display(),
        c2 + 1
    );
    assert_eq!(md, want);
    b.apply(&Op::Note { id: c2, text: "进展".into() }, None, 1_800_000_000).unwrap();
    assert!(export_markdown(&b, None).unwrap().contains(&format!("  > {at} note: 进展\n")));
    assert!(export_markdown(&b, Some(std::path::Path::new("/nope"))).unwrap().is_empty());
}

#[test]
fn show_text_has_context_notes_and_history() {
    let (_d, mut b) = new_board();
    let t = add_task(&mut b, "项目看板");
    add_change(&mut b, Some(t), "第一站");
    let c = add_change(&mut b, Some(t), "第二站");
    let sess = SessionRef { agent: "claude".into(), session_id: "abc".into() };
    b.apply(&Op::SetNotes { id: c, text: "要做的事".into() }, None, 1).unwrap();
    b.apply(&Op::SetStatus { id: c, status: Status::Done, note: Some("搞定".into()), by_user: false }, Some(&sess), 1_800_000_000).unwrap();
    let text = show_text(&b.card_detail(c).unwrap());
    let at = crate::timefmt::local_iso_minute(1_800_000_000);
    assert!(text.starts_with(&format!("#{c} 第二站 [完成]\n项目 proj-a › 任务 #{t} 项目看板 · 第 2/2 站\n")), "{text}");
    assert!(text.contains("备注:\n  要做的事\n"));
    assert!(text.contains("结论: 搞定\n"));
    assert!(text.contains(&format!("  {at} done claude abc 搞定\n")));
    assert!(text.contains("会话:\n  claude abc done\n"));
}

fn text_of(b: &mut crate::Board, op: Op) -> String {
    let applied = b.apply(&op, None, 20).unwrap();
    applied_text(b, &op, &applied)
}

#[test]
fn applied_text_messages() {
    let (_d, mut b) = new_board();
    let task = text_of(&mut b, Op::Add { project_dir: proj(), title: "项目看板".into(), parent: None, task: true, note: None });
    assert_eq!(task, "已添加任务 #1 项目看板");
    let many = text_of(&mut b, Op::AddMany { project_dir: proj(), parent: Some(1), titles: vec!["a".into(), "b".into(), "c".into()] });
    assert_eq!(many, "已添加 #2 #3 #4 到 #1 项目看板");
    let one = text_of(&mut b, Op::Add { project_dir: proj(), title: "x".into(), parent: Some(1), task: false, note: None });
    assert_eq!(one, "已添加 #5 x 到 #1 项目看板");
    assert_eq!(text_of(&mut b, Op::SetStatus { id: 2, status: Status::Doing, note: None, by_user: false }), "#2 a → 进行中");
    assert_eq!(text_of(&mut b, Op::SetStatus { id: 2, status: Status::Done, note: Some("ok".into()), by_user: false }), "#2 a → 完成");
    assert_eq!(text_of(&mut b, Op::Rename { id: 3, title: "bb".into() }), "#3 已改名为 bb");
    assert_eq!(text_of(&mut b, Op::Note { id: 3, text: "n".into() }), "已备注 #3 bb");
    assert_eq!(text_of(&mut b, Op::Delete { id: 5 }), "已删除 #5");
    assert_eq!(text_of(&mut b, Op::DeleteTree { id: 1 }), "已删除 #1 及其 3 个站");
    let project = b.snapshot().unwrap().projects[0].id;
    let name = b.snapshot().unwrap().projects[0].name.clone();
    assert_eq!(text_of(&mut b, Op::DeleteProject { project }), format!("已从看板移除项目「{name}」"));
}

#[test]
fn summary_has_doing_notes() {
    let (_d, mut b) = new_board();
    let doing = add_change(&mut b, None, "进行中的站");
    let todo = add_change(&mut b, None, "待做的站");
    set(&mut b, doing, Status::Doing);
    let long = "长".repeat(200);
    let notes = format!("第一行\n\n{long}\n三\n四\n五\n六");
    b.apply(&Op::SetNotes { id: doing, text: notes }, None, 11).unwrap();
    b.apply(&Op::SetNotes { id: todo, text: "不显示".into() }, None, 11).unwrap();
    let s = summary(&b.snapshot().unwrap(), &proj(), 15).unwrap();
    let want = format!("  进行中  #{doing} 进行中的站\n      第一行\n      {}…\n      三\n      四\n      五\n  待做    #{todo}", "长".repeat(119));
    assert!(s.contains(&want), "{s}");
    assert!(!s.contains("六") && !s.contains("不显示"), "{s}");
}

#[test]
fn summary_notes_share_budget_and_report_full_ones() {
    let (_d, mut b) = new_board();
    let a = add_change(&mut b, None, "甲");
    let c = add_change(&mut b, None, "乙");
    let short = add_change(&mut b, None, "丙");
    for id in [a, c, short] {
        set(&mut b, id, Status::Doing);
    }
    let block = vec!["字".repeat(100); 5].join("\n");
    b.apply(&Op::SetNotes { id: a, text: block.clone() }, None, 11).unwrap();
    b.apply(&Op::SetNotes { id: c, text: block }, None, 11).unwrap();
    b.apply(&Op::SetNotes { id: short, text: "短".into() }, None, 11).unwrap();
    let (s, full) = summary_with_seen(&b.snapshot().unwrap(), &proj(), 30).unwrap();
    let note_chars: usize = s.lines().filter(|l| l.starts_with("      ")).map(|l| l.trim_start().trim_end_matches('…').chars().count()).sum();
    assert!(note_chars <= 600, "{note_chars}: {s}");
    // The first card fits (500), the second is cut at 100, the third gets nothing.
    assert_eq!(full, vec![a], "{s}");
}

#[test]
fn summary_notes_count_toward_line_cap() {
    let (_d, mut b) = new_board();
    let doing = add_change(&mut b, None, "进行中");
    set(&mut b, doing, Status::Doing);
    b.apply(&Op::SetNotes { id: doing, text: "1\n2\n3\n4\n5".into() }, None, 11).unwrap();
    for i in 0..20 {
        add_change(&mut b, None, &format!("待做 {i}"));
    }
    let (s, full) = summary_with_seen(&b.snapshot().unwrap(), &proj(), 15).unwrap();
    let body = s.lines().take_while(|l| !l.starts_with("开始一个")).count();
    assert_eq!(body, 15, "{s}");
    assert!(s.contains("      5\n") && s.contains("… 另有"), "{s}");
    assert_eq!(full, vec![doing]);
    // A cap too small for all notes: shown partly, not counted as seen.
    let (s, full) = summary_with_seen(&b.snapshot().unwrap(), &proj(), 5).unwrap();
    assert_eq!(s.lines().take_while(|l| !l.starts_with("开始一个")).count(), 5, "{s}");
    assert!(full.is_empty(), "{s}");
}
