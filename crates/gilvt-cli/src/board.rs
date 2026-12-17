//! `gilvt board …`: the project board on the command line. Reads open the database read-only and never go
//! through the app; writes go to the app when `GILVT_SOCKET` is set (so they are attributed to the pane's agent
//! session and the open board refreshes), else straight to the database.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use gilvt_board::{applied_text, export_markdown, list_json, list_text, show_text, Board, BoardError, CardId, Op, Status};
use gilvt_ipc::{Request, Response, ENV_PANE, ENV_SOCKET};

const ENV_LINK: &str = "GILVT_LINK";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cmd {
    List { all: bool, all_projects: bool, json: bool },
    Show { id: CardId, json: bool },
    Next { json: bool },
    Export { project: Option<String> },
    Write(Op),
    /// `rm-project <dir>`: the directory is resolved to a project id when run, so parsing stays free of the database.
    RemoveProject { dir: PathBuf },
    Help,
}

pub const HELP: &str = "\
用法：gilvt board <命令>
  list [--all] [--all-projects] [--json]   列出未完成的事项（--all 含已完成，--all-projects 含其他项目）
  show <id> [--json]                       一张卡片的详情
  next [--json]                            下一个该做的 change
  export [--project <目录>]                导出 Markdown（默认全部项目）
  add [--task] [--under <任务id>] [--note <备注>] <标题>   添加；标题为 - 时从标准输入读，一行一个
  start <id>                               开始（进行中）
  done <id> [--note <结论> | --note -]     完成（--note - 从标准输入读多行结论）
  drop <id> [--note <原因> | --note -]     放弃（--note - 从标准输入读多行原因）
  reopen <id>                              重新打开（待做）
  note <id> <文字>                         追加备注
  rename <id> <标题>                       改标题
  move <id> [--under <任务id>] [--before <id>]   移动（不带 --under 为未分组 / 任务层）
  rm <id> [--all]                          删除（任务下的 change 变为未分组；--all 连同任务下的 change 一起删）
  rm-project <目录>                        把项目及其全部卡片从看板移除
  link <id>                                把当前会话关联到这张卡片
  name <名字>                              给当前目录的项目起名（1–40 字符；用户改过的名字不会被覆盖）
把下面这段加到 CLAUDE.md / AGENTS.md，Agent 就会用看板记录进展：
拆分多步任务时，用 `gilvt board add --task \"<任务>\"` 建任务，再用 `gilvt board add --under <任务id> -`（标准输入一行一个）记下每个 change。
开始某个 change 前运行 `gilvt board start <id>`。
完成后用 `gilvt board done <id> --note -` 从标准输入写结论，分四段：做了什么 / 关键决定（及原因） / 怎么验证的 / 遗留问题。
不确定接下来做什么时运行 `gilvt board next`。
";

/// Standard-input lines as card titles: CRLF and surrounding blanks dropped, one leading list marker (`-`, `*`
/// or `1.` followed by a space) removed, empty lines skipped.
fn clean_lines(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let rest = if let Some(r) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
                r
            } else {
                let digits = line.chars().take_while(char::is_ascii_digit).count();
                match line[digits..].strip_prefix(". ") {
                    Some(r) if digits > 0 => r,
                    _ => line,
                }
            };
            let rest = rest.trim();
            (!rest.is_empty()).then(|| rest.to_string())
        })
        .collect()
}

fn parse_id(s: &str) -> Result<CardId, String> {
    s.trim_start_matches('#').parse().map_err(|_| format!("不是卡片编号：{s}"))
}

/// Splits `args` into positionals and the value of each flag in `valued`; `bools` are plain switches. A bare `-`
/// is a positional (standard input).
struct Flags {
    positional: Vec<String>,
    values: Vec<(String, String)>,
    switches: Vec<String>,
}

impl Flags {
    fn new(args: &[String], valued: &[&str], bools: &[&str]) -> Result<Flags, String> {
        let mut f = Flags { positional: vec![], values: vec![], switches: vec![] };
        let mut it = args.iter();
        while let Some(a) = it.next() {
            if valued.contains(&a.as_str()) {
                let v = it.next().ok_or_else(|| format!("{a} 需要一个值"))?;
                f.values.push((a.clone(), v.clone()));
            } else if bools.contains(&a.as_str()) {
                f.switches.push(a.clone());
            } else if a.starts_with("--") {
                return Err(format!("未知选项 {a}"));
            } else {
                f.positional.push(a.clone());
            }
        }
        Ok(f)
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.values.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    fn has(&self, name: &str) -> bool {
        self.switches.iter().any(|s| s == name)
    }

    fn id_arg(&self, name: &str) -> Result<Option<CardId>, String> {
        self.value(name).map(parse_id).transpose()
    }

    /// The single card id a command takes, then the rest of the positionals.
    fn id_and_rest(&self, what: &str) -> Result<(CardId, &[String]), String> {
        let first = self.positional.first().ok_or_else(|| format!("{what} 需要卡片编号"))?;
        Ok((parse_id(first)?, &self.positional[1..]))
    }
}

/// `project_dir` is where `add` puts new cards (the caller's resolved project).
pub fn parse(args: &[String], mut stdin: impl Read, project_dir: &Path) -> Result<Cmd, String> {
    let Some((name, rest)) = args.split_first() else { return Ok(Cmd::List { all: false, all_projects: false, json: false }) };
    let status = |rest: &[String], status, stdin: &mut dyn Read| -> Result<Cmd, String> {
        let f = Flags::new(rest, &["--note"], &[])?;
        let (id, extra) = f.id_and_rest(name)?;
        if !extra.is_empty() {
            return Err(format!("多余的参数：{}", extra.join(" ")));
        }
        let note = match f.value("--note") {
            Some("-") => {
                let mut text = String::new();
                stdin.read_to_string(&mut text).map_err(|e| format!("读取标准输入：{e}"))?;
                let text = text.trim();
                if text.is_empty() {
                    return Err("结论为空".into());
                }
                Some(text.to_string())
            }
            other => other.map(str::to_string),
        };
        Ok(Cmd::Write(Op::SetStatus { id, status, note, by_user: false }))
    };
    match name.as_str() {
        "--help" | "-h" | "help" => Ok(Cmd::Help),
        "list" | "ls" => {
            let f = Flags::new(rest, &[], &["--all", "--all-projects", "--json"])?;
            if !f.positional.is_empty() {
                return Err(format!("多余的参数：{}", f.positional.join(" ")));
            }
            Ok(Cmd::List { all: f.has("--all"), all_projects: f.has("--all-projects"), json: f.has("--json") })
        }
        "show" => {
            let f = Flags::new(rest, &[], &["--json"])?;
            let (id, extra) = f.id_and_rest("show")?;
            if !extra.is_empty() {
                return Err(format!("多余的参数：{}", extra.join(" ")));
            }
            Ok(Cmd::Show { id, json: f.has("--json") })
        }
        "next" => {
            let f = Flags::new(rest, &[], &["--json"])?;
            Ok(Cmd::Next { json: f.has("--json") })
        }
        "export" => {
            let f = Flags::new(rest, &["--project"], &[])?;
            Ok(Cmd::Export { project: f.value("--project").map(str::to_string) })
        }
        "add" => {
            let f = Flags::new(rest, &["--under", "--note"], &["--task"])?;
            let parent = f.id_arg("--under")?;
            let task = f.has("--task");
            if task && parent.is_some() {
                return Err("--task 不能与 --under 同用：任务不能放在别的任务下面".into());
            }
            if f.positional.is_empty() {
                return Err("add 需要标题".into());
            }
            let project_dir = project_dir.to_path_buf();
            if f.positional == ["-"] {
                if task {
                    return Err("--task 不能从标准输入读取".into());
                }
                let mut text = String::new();
                stdin.read_to_string(&mut text).map_err(|e| format!("读取标准输入：{e}"))?;
                let titles = clean_lines(&text);
                if titles.is_empty() {
                    return Err("标准输入里没有标题".into());
                }
                if f.value("--note").is_some() {
                    return Err("--note 不能与标准输入同用".into());
                }
                return Ok(Cmd::Write(Op::AddMany { project_dir, parent, titles }));
            }
            let note = f.value("--note").map(str::to_string);
            Ok(Cmd::Write(Op::Add { project_dir, title: f.positional.join(" "), parent, task, note }))
        }
        "start" => status(rest, Status::Doing, &mut stdin),
        "done" => status(rest, Status::Done, &mut stdin),
        "drop" => status(rest, Status::Dropped, &mut stdin),
        "reopen" => status(rest, Status::Todo, &mut stdin),
        "note" | "rename" => {
            let f = Flags::new(rest, &[], &[])?;
            let (id, words) = f.id_and_rest(name)?;
            if words.is_empty() {
                return Err(format!("{name} 需要文字"));
            }
            let text = words.join(" ");
            Ok(Cmd::Write(if name == "note" { Op::Note { id, text } } else { Op::Rename { id, title: text } }))
        }
        "move" | "mv" => {
            let f = Flags::new(rest, &["--under", "--before"], &[])?;
            let (id, extra) = f.id_and_rest("move")?;
            if !extra.is_empty() {
                return Err(format!("多余的参数：{}", extra.join(" ")));
            }
            Ok(Cmd::Write(Op::Move { id, parent: f.id_arg("--under")?, before: f.id_arg("--before")? }))
        }
        "rm" | "delete" => {
            let f = Flags::new(rest, &[], &["--all"])?;
            let (id, extra) = f.id_and_rest("rm")?;
            if !extra.is_empty() {
                return Err(format!("多余的参数：{}", extra.join(" ")));
            }
            Ok(Cmd::Write(if f.has("--all") { Op::DeleteTree { id } } else { Op::Delete { id } }))
        }
        "rm-project" => {
            let f = Flags::new(rest, &[], &[])?;
            match f.positional.as_slice() {
                [dir] => Ok(Cmd::RemoveProject { dir: PathBuf::from(dir) }),
                [] => Err("rm-project 需要项目目录".into()),
                [_, extra @ ..] => Err(format!("多余的参数：{}", extra.join(" "))),
            }
        }
        "name" => {
            let f = Flags::new(rest, &[], &[])?;
            if f.positional.is_empty() {
                return Err("name 需要项目名".into());
            }
            Ok(Cmd::Write(Op::NameProject { project_dir: project_dir.to_path_buf(), name: f.positional.join(" ") }))
        }
        "link" => {
            let f = Flags::new(rest, &[], &[])?;
            let (id, extra) = f.id_and_rest("link")?;
            if !extra.is_empty() {
                return Err(format!("多余的参数：{}", extra.join(" ")));
            }
            Ok(Cmd::Write(Op::Link { id }))
        }
        other => Err(format!("未知命令 {other}")),
    }
}

/// What `gilvt board` runs against; tests build one instead of touching the process environment.
pub struct Env {
    pub link: bool,
    pub socket: Option<PathBuf>,
    pub pane: Option<u64>,
    pub cwd: PathBuf,
    pub db: PathBuf,
}

impl Env {
    fn from_process() -> Result<Env, String> {
        Ok(Env {
            link: std::env::var_os(ENV_LINK).is_some(),
            socket: std::env::var_os(ENV_SOCKET).map(PathBuf::from),
            pane: std::env::var(ENV_PANE).ok().and_then(|p| p.parse().ok()),
            cwd: std::env::current_dir().map_err(|e| format!("current directory: {e}"))?,
            db: gilvt_board::default_path(),
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    pub code: u8,
    pub out: String,
    pub err: String,
}

impl Outcome {
    fn ok(out: String) -> Outcome {
        Outcome { code: 0, out, err: String::new() }
    }
    fn fail(err: impl std::fmt::Display) -> Outcome {
        Outcome { code: 1, out: String::new(), err: format!("{err}\n") }
    }
    fn usage(err: impl std::fmt::Display) -> Outcome {
        Outcome { code: 2, out: String::new(), err: format!("gilvt board: {err}\n（gilvt board --help 查看用法）\n") }
    }
}

pub fn run(args: &[String]) -> ExitCode {
    let outcome = match Env::from_process() {
        Ok(env) => execute(args, std::io::stdin(), &env),
        Err(e) => Outcome::fail(format!("gilvt: {e}")),
    };
    print!("{}", outcome.out);
    eprint!("{}", outcome.err);
    ExitCode::from(outcome.code)
}

fn board_error(e: BoardError) -> Outcome {
    match e {
        BoardError::NotFound(id) => Outcome::fail(format!("#{id} 不存在；gilvt board list --all-projects 查看全部")),
        other => Outcome::fail(other),
    }
}

const EMPTY_BOARD: &str = "看板是空的。用 gilvt board add 添加\n";

pub fn execute(args: &[String], stdin: impl Read, env: &Env) -> Outcome {
    if env.link {
        return Outcome::fail("远端会话暂不支持看板");
    }
    let project_dir = gilvt_board::resolve_project_dir(&env.cwd);
    let cmd = match parse(args, stdin, &project_dir) {
        Ok(c) => c,
        Err(e) => return Outcome::usage(e),
    };
    match cmd {
        Cmd::Help => Outcome::ok(HELP.to_string()),
        Cmd::Write(op) => write(&op, env),
        Cmd::RemoveProject { dir } => remove_project(&dir, env),
        read => match Board::open_existing_read_only(&env.db) {
            Ok(board) => read_cmd(read, board, &project_dir),
            Err(e) => board_error(e),
        },
    }
}

fn read_cmd(cmd: Cmd, board: Option<Board>, project_dir: &Path) -> Outcome {
    let Some(board) = board else {
        return match cmd {
            Cmd::Show { id, .. } => board_error(BoardError::NotFound(id)),
            Cmd::List { json: true, .. } => Outcome::ok("{\"projects\":[]}\n".into()),
            _ => Outcome::ok(EMPTY_BOARD.into()),
        };
    };
    let result = match cmd {
        Cmd::List { all, all_projects, json } => board.snapshot().map(|snap| {
            let project = (!all_projects).then_some(project_dir);
            if json {
                format!("{}\n", list_json(&snap, project, all))
            } else {
                list_text(&snap, project, all)
            }
        }),
        Cmd::Show { id, json } => board.card_detail(id).map(|d| {
            if json {
                let v = serde_json::json!({
                    "card": d.card, "project": d.project, "task": d.task.map(|(id, title)| serde_json::json!({"id": id, "title": title})),
                    "position": [d.position.0, d.position.1], "events": d.events, "conclusion": d.conclusion,
                });
                format!("{v}\n")
            } else {
                show_text(&d)
            }
        }),
        Cmd::Next { json } => board.next(project_dir).and_then(|next| match next {
            None if json => Ok("null\n".to_string()),
            None => Ok("没有待做的事项\n".to_string()),
            Some(id) => board.card_detail(id).map(|d| {
                if json {
                    format!("{}\n", serde_json::to_string(&d.card).unwrap_or_default())
                } else {
                    show_text(&d)
                }
            }),
        }),
        Cmd::Export { project } => {
            let dir = project.map(|p| gilvt_board::resolve_project_dir(Path::new(&p)));
            export_markdown(&board, dir.as_deref())
        }
        Cmd::Write(_) | Cmd::RemoveProject { .. } | Cmd::Help => unreachable!("handled by execute"),
    };
    match result {
        Ok(text) => Outcome::ok(text),
        Err(e) => board_error(e),
    }
}

/// Finds the board project for `dir` (as `gilvt board` would resolve it) and deletes it.
fn remove_project(dir: &Path, env: &Env) -> Outcome {
    let dir = gilvt_board::resolve_project_dir(&env.cwd.join(dir));
    let found = match Board::open_existing_read_only(&env.db) {
        Ok(Some(board)) => board.snapshot().map(|snap| snap.projects.iter().find(|p| p.path == dir).map(|p| p.id)),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    };
    match found {
        Ok(Some(project)) => write(&Op::DeleteProject { project }, env),
        Ok(None) => Outcome::fail(format!("看板上没有项目 {}；gilvt board list --all-projects 查看全部", dir.display())),
        Err(e) => board_error(e),
    }
}

fn write(op: &Op, env: &Env) -> Outcome {
    if let Some(socket) = &env.socket {
        let req = Request::Board { pane: env.pane, cwd: env.cwd.clone(), op: serde_json::to_value(op).unwrap_or_default() };
        match gilvt_ipc::send(socket, &req) {
            Ok(Response::Tool { text, is_error: false }) => return Outcome::ok(format!("{text}\n")),
            Ok(Response::Tool { text, is_error: true }) | Ok(Response::Error { message: text }) => return Outcome::fail(text),
            Ok(_) => return Outcome::fail("gilvt: unexpected reply from the gilvt app"),
            // Only "nobody is listening" falls back: after a timeout the app may already have applied the write.
            Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused) => {}
            Err(e) => return Outcome::fail(format!("gilvt: {e}")),
        }
    }
    let (mut board, _) = match Board::open(&env.db) {
        Ok(b) => b,
        Err(e) => return board_error(e),
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    match board.apply(op, None, now) {
        Ok(applied) => Outcome::ok(format!("{}\n", applied_text(&board, op, &applied))),
        Err(e) => board_error(e),
    }
}

#[cfg(test)]
#[path = "board_tests.rs"]
mod tests;
