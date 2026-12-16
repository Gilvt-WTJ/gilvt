use super::*;
use std::io::Cursor;

fn args(s: &str) -> Vec<String> {
    s.split_whitespace().map(String::from).collect()
}

fn p(s: &str) -> Result<Cmd, String> {
    parse(&args(s), Cursor::new(""), Path::new("/proj"))
}

fn env(dir: &Path) -> Env {
    Env { link: false, socket: None, pane: None, cwd: dir.to_path_buf(), db: dir.join("board.db") }
}

fn exec(a: &str, env: &Env) -> Outcome {
    execute(&args(a), Cursor::new(""), env)
}

#[test]
fn parses_every_subcommand() {
    assert_eq!(p("").unwrap(), Cmd::List { all: false, all_projects: false, json: false });
    assert_eq!(p("-h").unwrap(), Cmd::Help);
    assert_eq!(p("help").unwrap(), Cmd::Help);
    assert_eq!(p("--help").unwrap(), Cmd::Help);
    assert_eq!(p("list --all --json").unwrap(), Cmd::List { all: true, all_projects: false, json: true });
    assert_eq!(p("list --all-projects").unwrap(), Cmd::List { all: false, all_projects: true, json: false });
    assert_eq!(p("show #6 --json").unwrap(), Cmd::Show { id: 6, json: true });
    assert_eq!(p("next").unwrap(), Cmd::Next { json: false });
    assert_eq!(p("export --project /x").unwrap(), Cmd::Export { project: Some("/x".into()) });
    assert_eq!(p("export").unwrap(), Cmd::Export { project: None });
    let dir = PathBuf::from("/proj");
    assert_eq!(
        p("add --task 看板 --note n").unwrap(),
        Cmd::Write(Op::Add { project_dir: dir.clone(), title: "看板".into(), parent: None, task: true, note: Some("n".into()) })
    );
    assert_eq!(
        p("add --under 3 a b").unwrap(),
        Cmd::Write(Op::Add { project_dir: dir.clone(), title: "a b".into(), parent: Some(3), task: false, note: None })
    );
    assert_eq!(p("start 6").unwrap(), Cmd::Write(Op::SetStatus { id: 6, status: Status::Doing, note: None, by_user: false }));
    assert_eq!(
        p("done 6 --note ok").unwrap(),
        Cmd::Write(Op::SetStatus { id: 6, status: Status::Done, note: Some("ok".into()), by_user: false })
    );
    assert_eq!(p("drop 6").unwrap(), Cmd::Write(Op::SetStatus { id: 6, status: Status::Dropped, note: None, by_user: false }));
    assert_eq!(p("reopen 6").unwrap(), Cmd::Write(Op::SetStatus { id: 6, status: Status::Todo, note: None, by_user: false }));
    assert_eq!(p("note 6 hello there").unwrap(), Cmd::Write(Op::Note { id: 6, text: "hello there".into() }));
    assert_eq!(p("rename 6 新名").unwrap(), Cmd::Write(Op::Rename { id: 6, title: "新名".into() }));
    assert_eq!(p("move 6 --under 3 --before 5").unwrap(), Cmd::Write(Op::Move { id: 6, parent: Some(3), before: Some(5) }));
    assert_eq!(p("rm 6").unwrap(), Cmd::Write(Op::Delete { id: 6 }));
    assert_eq!(p("rm 6 --all").unwrap(), Cmd::Write(Op::DeleteTree { id: 6 }));
    assert_eq!(p("rm-project /x").unwrap(), Cmd::RemoveProject { dir: "/x".into() });
    assert!(p("rm-project").is_err());
    assert_eq!(p("link 6").unwrap(), Cmd::Write(Op::Link { id: 6 }));
    assert_eq!(p("name Agent Box").unwrap(), Cmd::Write(Op::NameProject { project_dir: "/proj".into(), name: "Agent Box".into() }));
    assert!(p("name").is_err());
    assert!(p("bogus").is_err());
    assert!(p("start").is_err());
    assert!(p("start x").is_err());
    assert!(p("list --nope").is_err());
}

#[test]
fn stdin_lines_are_cleaned() {
    let cmd = parse(&args("add --under 3 -"), Cursor::new("- a\r\n\n  * b \n1. c\n-d\n"), Path::new("/proj")).unwrap();
    let Cmd::Write(Op::AddMany { titles, parent, .. }) = cmd else { panic!("{cmd:?}") };
    assert_eq!(titles, ["a", "b", "c", "-d"]);
    assert_eq!(parent, Some(3));
    assert!(parse(&args("add -"), Cursor::new("\n\n"), Path::new("/p")).is_err());
}

#[test]
fn done_note_from_stdin() {
    let cmd = parse(&args("done 5 --note -"), Cursor::new("做了什么\n- x\n"), Path::new("/proj")).unwrap();
    let Cmd::Write(Op::SetStatus { id, note, .. }) = cmd else { panic!("{cmd:?}") };
    assert_eq!((id, note.as_deref()), (5, Some("做了什么\n- x")));
}

#[test]
fn done_note_stdin_empty_is_an_error() {
    let e = parse(&args("done 5 --note -"), Cursor::new("  \n"), Path::new("/proj")).unwrap_err();
    assert!(e.contains("结论为空"), "{e}");
}

#[test]
fn help_names_the_four_sections() {
    assert!(HELP.contains("关键决定"));
    assert!(HELP.contains("--note -"));
}

#[test]
fn task_with_under_is_rejected() {
    let e = p("add --task --under 3 x").unwrap_err();
    assert!(e.contains("任务不能放在别的任务下面"), "{e}");
}

#[test]
fn remote_link_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = env(dir.path());
    e.link = true;
    let o = exec("add x", &e);
    assert_eq!(o.code, 1);
    assert!(o.err.contains("远端会话暂不支持看板"));
    assert!(!e.db.exists());
}

#[test]
fn direct_write_when_no_socket() {
    let dir = tempfile::tempdir().unwrap();
    let e = env(dir.path());
    assert_eq!(exec("list", &e).out, EMPTY_BOARD);
    let o = exec("add --task 项目看板", &e);
    assert_eq!((o.code, o.out.as_str()), (0, "已添加任务 #1 项目看板\n"));
    let o = execute(&args("add --under 1 -"), Cursor::new("a\nb\nc\n"), &e);
    assert_eq!(o.out, "已添加 #2 #3 #4 到 #1 项目看板\n");
    assert_eq!(exec("start 2", &e).out, "#2 a → 进行中\n");
    let (b, _) = Board::open(&e.db).unwrap();
    assert_eq!(b.snapshot().unwrap().projects[0].tasks[0].changes.len(), 3);
    let list = exec("list", &e);
    assert!(list.out.contains("进行中  #2 a"), "{}", list.out);
    let show = exec("show 2 --json", &e);
    assert!(show.out.contains("\"title\":\"a\""), "{}", show.out);
    assert!(exec("export", &e).out.contains("项目看板"));
    assert!(exec("next", &e).out.contains("#3"));
}

#[test]
fn missing_card_and_usage_errors() {
    let dir = tempfile::tempdir().unwrap();
    let e = env(dir.path());
    exec("add x", &e);
    let o = exec("show 9", &e);
    assert_eq!((o.code, o.err.as_str()), (1, "#9 不存在；gilvt board list --all-projects 查看全部\n"));
    assert_eq!(exec("done 9", &e).code, 1);
    assert_eq!(exec("done", &e).code, 2);
}

#[test]
fn unreachable_socket_falls_back_to_direct_write() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = env(dir.path());
    e.socket = Some(dir.path().join("gone.sock"));
    assert_eq!(exec("add x", &e).out, "已添加 #1 x\n");
}

#[test]
fn app_reply_is_printed_and_errors_exit_1() {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("a.sock");
    let listener = std::os::unix::net::UnixListener::bind(&sock).unwrap();
    let server = std::thread::spawn(move || {
        for reply in [Response::Tool { text: "#6 看板界面 → 进行中".into(), is_error: false }, Response::Tool { text: "boom".into(), is_error: true }] {
            let (mut s, _) = listener.accept().unwrap();
            let Request::Board { op, pane, .. } = gilvt_ipc::read_request(&s).unwrap() else { panic!() };
            assert_eq!(pane, Some(2));
            assert_eq!(op["op"], "set_status");
            gilvt_ipc::write_response(&mut s, &reply).unwrap();
        }
    });
    let mut e = env(dir.path());
    e.socket = Some(sock);
    e.pane = Some(2);
    let o = exec("start 6", &e);
    assert_eq!((o.code, o.out.as_str()), (0, "#6 看板界面 → 进行中\n"));
    let o = exec("start 6", &e);
    assert_eq!((o.code, o.err.as_str()), (1, "boom\n"));
    server.join().unwrap();
    assert!(!e.db.exists(), "the app owns the write");
}

#[test]
fn help_ends_with_the_convention_snippet() {
    assert!(HELP.ends_with("不确定接下来做什么时运行 `gilvt board next`。\n"));
    assert!(HELP.contains("把下面这段加到 CLAUDE.md / AGENTS.md，Agent 就会用看板记录进展：\n"));
}

#[test]
fn rm_all_and_rm_project_delete_from_the_board() {
    let tmp = tempfile::tempdir().unwrap();
    let e = env(tmp.path());
    assert_eq!(exec("add --task t", &e).code, 0);
    assert_eq!(exec("add --under 1 a", &e).code, 0);
    let out = exec("rm 1 --all", &e);
    assert_eq!((out.code, out.out.as_str()), (0, "已删除 #1 及其 1 个站\n"));
    assert_eq!(exec("show 2", &e).code, 1);
    assert_eq!(exec("add x", &e).code, 0);
    let out = exec(&format!("rm-project {}", tmp.path().display()), &e);
    assert_eq!(out.code, 0, "{out:?}");
    assert!(out.out.starts_with("已从看板移除项目"));
    assert_eq!(exec("show 3", &e).code, 1);
    let missing = exec("rm-project /no/such/project", &e);
    assert_eq!(missing.code, 1);
}
