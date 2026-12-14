# 项目看板（Project Board）Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 全局一块项目看板：Agent 用 `gilvt board` 写入任务 / change，gilvt 以线路图展示所有项目的进展，站点详情显示正在做它的会话，compact 后把当前项目摘要注入回 Agent。

**Architecture:** 新 crate `gilvt-board`（rusqlite bundled）负责存储、项目识别、操作与文本渲染，CLI、hook、app 共用。CLI 经 `Request::Board` 交给 app（以便按 pane 记录会话），连不上 app 时直接写库。app 里看板是与「监控官」同类的 pane 视图（`PaneView::Board`），纯数据模型（线路图、详情）与 gpui 绘制分离，模型有单元测试，界面经 DebugState 验收。

**Tech Stack:** Rust 2021，rusqlite（`bundled`），gpui 0.2.2，serde_json；GUI 验收用 `tests/gui`。

**Spec:** `docs/design/2026-12-14-gilvt-project-board-design.md`（第 3 版）

## Global Constraints

- 存储：`<gilvt_agent::default_state_dir()>/board.db`（即 `~/Library/Application Support/gilvt/state/board.db`，与其他状态文件同目录；规格 §4.1 写的 `gilvt/board.db` 以此为准，Task 11 同步改规格）。
- `rusqlite = { version = "0.32", features = ["bundled"] }`，加到 `[workspace.dependencies]`；不链接系统 libsqlite3。
- 打开库：`journal_mode=WAL`、`busy_timeout=2000`；每个操作一个事务（`BEGIN IMMEDIATE`）。
- `schema_version` 当前为 `1`；库版本更高 → 只读，界面提示「看板由更新版本的 gilvt 写入」，CLI 写操作报错同一句。
- 库损坏 → 改名 `board.db.bad-<YYYYmmdd-HHMMSS>`，新建空库，界面提示一次。
- id 全局递增，任务与 change 共用；状态 `todo|doing|done|dropped`；任务状态可为 NULL（= 由 change 汇总）。
- 项目键：git 仓库 → `git rev-parse --git-common-dir` 的上一级（canonicalize）；非 git → canonicalize 后的 cwd。
- gilvt 不向任何 PTY 写入；「新建 Agent 开始做」只通过启动参数传提示。
- 启动提示原文：`继续看板 #<id>「<title>」（任务 #<tid> <task>）。先运行 \`gilvt board show <id>\` 查看要求，开始时 \`gilvt board start <id>\`，完成后 \`gilvt board done <id> --note "结论"\`。`（没有任务时省略括号部分）。
- 注入：Claude SessionStart 的 `source` ∈ {startup, resume, compact} 时输出 `{"hookSpecificOutput":{"hookEventName":"SessionStart","additionalContext":<摘要>}}`；摘要最多 15 行；配置 `[board] inject_context = true`（默认）。
- 远端（`GILVT_LINK` 已设置或 hook 配置 `remote`）：`gilvt board` 输出「远端会话暂不支持看板」，退出码 1；注入不输出。
- 快捷键 `⌘⇧B`（`cmd-shift-b`，当前未占用）；菜单「视图 → 项目看板 / Project Board」。
- 所有界面文字走 `crate::i18n::text(中文, English)`。
- DebugState 字段只增不改。
- 每个用户可感知的提交在 `CHANGELOG.md` `## [Unreleased]` 下加 Added 条目（Task 11 统一写一条，其余任务不重复）。

## Review Focus

1. **并发写**：app、两个 CLI 同时对同一张卡片 `note` / `start` → 所有备注都在，无 `database is locked` 报错（Task 2 测试 `concurrent_writers_lose_nothing`）。
2. **hook 在没有看板的环境**：库文件不存在、cwd 不是任何项目、库是更新版本 → 不建库、不输出、退出 0、<50ms（Task 5 测试 `hook_without_board_prints_nothing_and_creates_nothing`）。
3. **`add --under N -` 的输入**：空行、首尾空白、CRLF、以 `-` / `* ` / `1. ` 开头的列表行 → 去掉列表符号、跳过空行，一行一个 change（Task 3 测试 `stdin_lines_are_cleaned`）。
4. **`start` 时 pane 还没绑定会话**（精简模式、Agent 刚启动、shell 里手动运行）→ 状态照改，不记会话，不报错（Task 4 测试 `start_without_session_still_changes_status`）。
5. **同一仓库的不同路径**：worktree、`/tmp` 与 `/private/tmp`、带尾部 `/` → 同一个项目（Task 1 测试 `worktrees_and_symlinks_resolve_to_one_project`）。

---

### Task 1: `gilvt-board` crate：库的打开、迁移与项目识别

**Files:**
- Create: `crates/gilvt-board/Cargo.toml`, `crates/gilvt-board/src/lib.rs`, `src/db.rs`, `src/project.rs`, `src/types.rs`
- Test: `crates/gilvt-board/src/db_tests.rs`, `src/project_tests.rs`
- Modify: `Cargo.toml`（workspace members、`[workspace.dependencies]` 加 `rusqlite`、`gilvt-board`）

**Interfaces:**
- Produces:
  - `pub type CardId = i64; pub type ProjectId = i64;`
  - `pub enum Status { Todo, Doing, Done, Dropped }`（`as_str`/`parse`，小写）
  - `pub enum Kind { Task, Change }`
  - `pub struct SessionRef { pub agent: String, pub session_id: String }`
  - `pub enum Access { ReadWrite, ReadOnlyNewer }`
  - `pub struct Board { /* conn */ }` 与 `impl Board { pub fn open(path: &Path) -> Result<(Board, Opened), BoardError>; pub fn open_existing_read_only(path: &Path) -> Result<Option<Board>, BoardError>; pub fn access(&self) -> Access; pub fn data_version(&self) -> Result<i64, BoardError>; }`
  - `pub enum Opened { Fresh, Existing, Recovered { moved_to: PathBuf } }`
  - `pub enum BoardError { NewerVersion, NotFound(CardId), Invalid(String), Sql(String), Io(String) }`，`Display` 为一行中文（`NewerVersion` → 「看板由更新版本的 gilvt 写入」）
  - `pub fn default_path() -> PathBuf`（`gilvt_agent::default_state_dir().join("board.db")`）
  - `pub fn resolve_project_dir(cwd: &Path) -> PathBuf`

- [ ] **Step 1: 写失败的测试**
  - `fresh_db_has_schema_v1`：`open` 临时路径 → `Opened::Fresh`，`meta.schema_version == "1"`，五张表存在（`meta, projects, cards, events, card_sessions`，列见规格 §4.3），`PRAGMA journal_mode == "wal"`。
  - `reopen_is_existing`：第二次 `open` → `Opened::Existing`。
  - `newer_schema_opens_read_only`：把 `schema_version` 改成 `2` → `access() == ReadOnlyNewer`。
  - `corrupt_file_is_moved_aside`：路径写入 `b"not a database"` → `Opened::Recovered { moved_to }`，`moved_to` 文件名以 `board.db.bad-` 开头且内容未变，新库可用。
  - `open_existing_read_only_missing_is_none`：不存在的路径 → `Ok(None)`，且不创建文件。
  - `worktrees_and_symlinks_resolve_to_one_project`：临时 git 仓库 + `git worktree add` + 通过 `/tmp` 软链路径与尾部 `/` 访问 → 三者 `resolve_project_dir` 相等，等于主工作区根的 canonical 路径；非 git 目录 → 自身 canonical 路径。
- [ ] **Step 2:** `cargo test -p gilvt-board` → 编译失败 / FAIL。
- [ ] **Step 3: 实现。** 迁移函数 `fn migrate(conn) -> Result<Access>` 按 `schema_version` 逐级执行（v0→v1 建表、建索引 `card_sessions(agent, session_id)`、`cards(project_id, parent_id, "order")`）。损坏判断：`open` 或 `PRAGMA quick_check` 返回 `SQLITE_NOTADB`/`CORRUPT` 时改名。`resolve_project_dir` 调 `git -C <cwd> rev-parse --path-format=absolute --git-common-dir`（失败 → cwd），取上一级并 canonicalize。
- [ ] **Step 4:** `cargo test -p gilvt-board` → PASS。
- [ ] **Step 5: 提交** `feat(board): gilvt-board crate with SQLite schema and project resolution`

### Task 2: 看板操作、查询与文本渲染

**Files:**
- Create: `crates/gilvt-board/src/ops.rs`, `src/query.rs`, `src/render.rs`
- Test: `crates/gilvt-board/src/ops_tests.rs`, `src/render_tests.rs`

**Interfaces:**
- Consumes: Task 1 的 `Board`、类型。
- Produces:
  - `pub enum Op { Add { project_dir: PathBuf, title: String, parent: Option<CardId>, task: bool, note: Option<String> }, AddMany { project_dir: PathBuf, parent: Option<CardId>, titles: Vec<String> }, SetStatus { id: CardId, status: Status, note: Option<String> }, Note { id: CardId, text: String }, SetNotes { id: CardId, text: String }, Rename { id: CardId, title: String }, Move { id: CardId, parent: Option<CardId>, before: Option<CardId> }, Delete { id: CardId }, Link { id: CardId }, RenameProject { project: ProjectId, name: String } }`（`Serialize/Deserialize`，`tag = "op"`，用于 IPC）
  - `impl Board { pub fn apply(&mut self, op: &Op, by: Option<&SessionRef>, now: DateTime) -> Result<Applied, BoardError> }`；`pub struct Applied { pub ids: Vec<CardId>, pub project: ProjectId }`
  - 查询：`pub fn snapshot(&self) -> Result<Snapshot, BoardError>`；`pub struct Snapshot { pub projects: Vec<ProjectView> }`，`ProjectView { id, name, path, color, missing: bool, tasks: Vec<TaskView>, loose: Vec<CardView> }`，`TaskView { card: CardView, changes: Vec<CardView> }`，`CardView { id, kind, title, status: Option<Status>, notes, sessions: Vec<LinkView>, updated_at }`，`LinkView { session: SessionRef, role: String, at }`
  - `pub fn card_detail(&self, id: CardId) -> Result<CardDetail, BoardError>`；`CardDetail { card: CardView, project: ProjectView 的名称与路径, task: Option<(CardId, String)>, position: (usize, usize), events: Vec<EventView>, conclusion: Option<String> }`
  - `pub fn cards_for_session(&self, s: &SessionRef) -> Result<Vec<CardId>, BoardError>`
  - `pub fn next(&self, project_dir: &Path) -> Result<Option<CardId>, BoardError>`
  - `pub fn progress(&self, project_dir: &Path) -> Result<Option<(usize, usize)>, BoardError>`（完成 change 数 / 未放弃 change 总数）
  - render：`pub fn list_text(snap: &Snapshot, project: Option<&Path>, all: bool) -> String`、`pub fn show_text(d: &CardDetail) -> String`、`pub fn summary(snap: &Snapshot, project: &Path, max_lines: usize) -> Option<String>`、`pub fn export_markdown(snap: &Snapshot, project: Option<&Path>) -> String`、`pub fn list_json(..) -> serde_json::Value`
- 规则（来自规格）：
  - `Add` 无 `parent` → 项目「未分组」；项目不存在则以目录名创建；`task = true` 时 `parent` 必须为 None。
  - `SetStatus` 写 `events`（kind = started/done/dropped/reopened），`note` 存入事件 `text`；`by` 非空时写 `card_sessions`（role = started/done）。任务 id 同样适用。
  - `Add`/`AddMany` 的 `by` 写 role = created。`Link` 写 role = manual。
  - `conclusion` = 最后一条 done 事件的 `text`，否则 `notes`，都为空则 None。
  - `list --all-projects` 在卡片总数 > 500 时只列未完成的（测试 `list_all_projects_over_500_lists_open_only`）。
  - `next`：当前项目按任务顺序、站顺序，第一个 `todo` 的 change（跳过 done/dropped 任务下的）。

- [ ] **Step 1: 写失败的测试**（`ops_tests.rs`）
  - `add_many_creates_ordered_changes_under_task`：建任务 → `AddMany` 3 个 → snapshot 中顺序与输入一致，id 连续。
  - `add_without_parent_goes_to_loose`。
  - `set_status_records_event_and_link`：`SetStatus{Doing}` with `by` → events 一条 started，`card_sessions` 一条 started。
  - `conclusion_prefers_last_done_note`。
  - `move_changes_parent_and_order`：`Move{parent: other task, before: Some(x)}` → 出现在 x 前。
  - `delete_removes_events`。
  - `next_skips_done_tasks_and_non_todo`。
  - `read_only_board_refuses_writes`：`ReadOnlyNewer` 时 `apply` → `Err(NewerVersion)`。
  - `concurrent_writers_lose_nothing`：同一路径开 3 个 `Board`（3 线程），每个对同一卡片 `Note` 50 次 → 事件数 150，无错误。
- [ ] **Step 2: 写失败的渲染测试**（`render_tests.rs`）
  - `list_text_shape`：期望文本逐行断言，例如 `任务 #3 项目看板 2/5`、`  进行中  #5 gilvt board 命令行`、`  待做    #6 看板界面`、末尾 `未分组` 节。
  - `summary_caps_at_max_lines_and_none_when_empty`：15 行上限（超出时最后一行 `… 另有 N 项，运行 gilvt board list 查看`）；项目没有未完成项 → None。摘要末尾三行用法提示固定为：
    ```
    开始一个 change 前 `gilvt board start <id>`，
    做完 `gilvt board done <id> --note "结论"`；
    新拆出的 change 用 `gilvt board add --under <任务id>`。
    ```
    （提示行不计入 15 行。）首行 `[gilvt 项目看板 · <项目名>]`。
  - `export_markdown_matches_spec_format`：输出含 `# 项目 <名>`、`  path: <路径>`、`## [~] #3 项目看板`、`- [x] #4 …`、`  > ` 备注、`  @ claude <id> done <时间>`、`## 未分组`。
- [ ] **Step 3:** `cargo test -p gilvt-board` → FAIL。
- [ ] **Step 4: 实现** `ops.rs`、`query.rs`、`render.rs`。`order` 用整数间隔（插入时取前后均值，冲突时整组重排）。
- [ ] **Step 5:** `cargo test -p gilvt-board` → PASS。
- [ ] **Step 6: 提交** `feat(board): operations, queries and text rendering`

### Task 3: `gilvt board` 命令行与 IPC 请求

**Files:**
- Create: `crates/gilvt-cli/src/board.rs`, `crates/gilvt-cli/src/board_tests.rs`
- Modify: `crates/gilvt-ipc/src/lib.rs`（`Request::Board`），`crates/gilvt-cli/src/main.rs`（`board` 分派，放在 `mcp` 分派旁），`crates/gilvt-cli/src/args.rs`（USAGE 加一行 `gilvt board …   项目看板（gilvt board --help）`），`crates/gilvt-cli/Cargo.toml`

**Interfaces:**
- Consumes: Task 2 的 `Op`、render 函数。
- Produces:
  - `Request::Board { pane: Option<u64>, cwd: PathBuf, op: serde_json::Value }`（`op` 为 `Op` 的 JSON；回应 `Response::Tool { text, is_error }`）。
  - `pub fn parse(args: &[String], stdin: impl Read) -> Result<Cmd, String>`；`pub enum Cmd { List { all: bool, all_projects: bool, json: bool }, Show { id, json }, Next { json }, Export { project: Option<String> }, Write(Op), Help }`
  - `pub fn run(args: &[String]) -> ExitCode`
- 行为：
  - 读命令（list/show/next/export）直接只读打开库，不经 app；库不存在时 list 输出「看板是空的。用 gilvt board add 添加」。
  - 写命令：有 `GILVT_SOCKET` → 发 `Request::Board`，打印回应 text，`is_error` → 退出 1；连接失败或无 socket → 本地 `Board::open` + `apply(by = None)`，打印同样的文本。
  - `GILVT_LINK` 已设置 → 「远端会话暂不支持看板」，退出 1。
  - 写成功输出一行，如 `#6 看板界面 → 进行中`、`已添加 #11 #12 #13 到 #3 项目看板`。
  - 错误示例：`#9 不存在；gilvt board list --all-projects 查看全部`，退出 1；用法错误退出 2。
  - `--help` 末尾附约定片段（原文）：
    ```
    把下面这段加到 CLAUDE.md / AGENTS.md，Agent 就会用看板记录进展：
    拆分多步任务时，用 `gilvt board add --task "<任务>"` 建任务，再用 `gilvt board add --under <任务id> -`（标准输入一行一个）记下每个 change。
    开始某个 change 前运行 `gilvt board start <id>`，做完运行 `gilvt board done <id> --note "<结论>"`。
    不确定接下来做什么时运行 `gilvt board next`。
    ```

- [ ] **Step 1: 写失败的测试**（`board_tests.rs`）：`parses_every_subcommand`（每个子命令到 `Cmd`）、`stdin_lines_are_cleaned`（输入 `"- a\r\n\n  * b \n1. c\n-d\n"` → `["a","b","c","-d"]`：只去掉「列表符号 + 空格」）、`task_with_under_is_rejected`、`remote_link_is_refused`、`direct_write_when_no_socket`（临时 HOME，无 `GILVT_SOCKET`，`run(["add","x"])` 后库里有卡片）、ipc 往返测试 `board_request_round_trips` 放在 `gilvt-ipc` 现有测试模块。
- [ ] **Step 2:** `cargo test -p gilvt-cli -p gilvt-ipc` → FAIL。
- [ ] **Step 3: 实现。**
- [ ] **Step 4:** `cargo test -p gilvt-cli -p gilvt-ipc` → PASS。
- [ ] **Step 5: 提交** `feat(board): gilvt board command line`

### Task 4: app 处理 `Request::Board` 与看板状态

**Files:**
- Create: `crates/gilvt-app/src/board/mod.rs`（全局 `BoardState`）、`crates/gilvt-app/src/board/requests.rs`、`crates/gilvt-app/src/board/requests_tests.rs`
- Modify: app 中分派 IPC 请求的位置（与 `Request::Monitor` 同处，`grep -n "Request::Monitor" crates/gilvt-app/src`），`crates/gilvt-app/Cargo.toml`

**Interfaces:**
- Consumes: Task 2；`Agents` 注册表按 pane 查会话（与 `workspace/monitor.rs` 的用法相同）。
- Produces:
  - `pub struct BoardState { pub snapshot: Rc<Snapshot>, pub access: Access, pub notice: Option<String>, pub version: u64 }`，gpui `Global`；`pub fn init(cx: &mut App)`（打开库、`Recovered` → `notice = 「看板数据损坏，已移到 <文件名>，新建了空看板」`、`ReadOnlyNewer` → notice 为规格原文）。
  - `pub fn apply(op: Op, pane: Option<u64>, cx: &mut App) -> Result<Applied, BoardError>`：界面和 IPC 共用；成功后刷新 snapshot、`version += 1`、通知所有窗口重绘。
  - `pub fn session_for_pane(pane: Option<u64>, cx: &App) -> Option<SessionRef>`
  - 轮询：每 1 s 比较 `data_version`，变化则重读 snapshot（其他写者）。
  - `pub fn handle_request(pane, cwd, op_json, cx) -> Response`：把相对的 `project_dir` 统一为 `resolve_project_dir(cwd)`。
- [ ] **Step 1: 写失败的测试**（纯函数部分）：`start_without_session_still_changes_status`（`session_for_pane` 返回 None 时 apply 成功、无 link）、`request_uses_cwd_project`、`bad_op_json_is_error_response`。
- [ ] **Step 2:** `cargo test -p gilvt-app board::` → FAIL。
- [ ] **Step 3: 实现。**
- [ ] **Step 4:** `cargo test -p gilvt-app board::` → PASS。
- [ ] **Step 5: 提交** `feat(board): app applies board requests with session attribution`

### Task 5: SessionStart 注入

**Files:**
- Modify: `crates/gilvt-client/src/hook/mod.rs`（`run`：转发之后，若 agent = claude、event = SessionStart，调用注入）；`crates/gilvt-client/Cargo.toml`（依赖 `gilvt-board`）；`crates/gilvt-config`（`[board] inject_context: bool`，默认 true）
- Create: `crates/gilvt-client/src/hook/board_context.rs` + 测试
- Fixture: `crates/gilvt-client/tests/fixtures/` 加 Codex SessionStart 输出格式（先用真实 codex 验证，见 Step 0）

**设计偏差（需在 Task 11 写回规格）：** 不另注册一个 hook 处理器（会改变 Codex 信任哈希与 `gilvt integrate` 的安装内容），而是由现有 `gilvt hook claude SessionStart` 在 fire-and-forget 转发**之后**同步输出摘要；转发部分行为不变。

**Interfaces:**
- Produces: `pub fn context_output(agent: &str, payload: &Value, cfg: &HookConfig, board_path: &Path, inject: bool) -> Option<String>`（返回要写到 stdout 的 JSON 行）。

- [ ] **Step 0:** 真实 codex 上确认 SessionStart hook 是否接受 `hookSpecificOutput.additionalContext`；结果写进 fixture 与本任务提交说明。不支持 → Codex 分支返回 None（只靠约定）。
- [ ] **Step 1: 写失败的测试**：`injects_for_startup_resume_compact`（payload `source` 三种 + `cwd` 指向有卡片的项目 → JSON 的 `hookSpecificOutput.hookEventName == "SessionStart"`，`additionalContext` 以 `[gilvt 项目看板 · ` 开头）、`skips_clear_source`、`hook_without_board_prints_nothing_and_creates_nothing`（库不存在 / 项目不在库里 / 库是 v2 / `inject=false` / `cfg.remote` → None，且库文件未被创建）、`summary_is_fast`（500 张卡片，`context_output` < 50 ms）。
- [ ] **Step 2:** `cargo test -p gilvt-client hook::board_context` → FAIL。
- [ ] **Step 3: 实现**（只读打开；任何错误 → None；hook 整体仍总是退出 0）。
- [ ] **Step 4:** PASS。
- [ ] **Step 5: 提交** `feat(board): inject the project's board summary at SessionStart`

### Task 6: 看板标签页与线路图模型

**Files:**
- Create: `crates/gilvt-app/src/board/line_model.rs`、`line_model_tests.rs`、`board/view.rs`、`crates/gilvt-app/src/workspace/board.rs`
- Modify: `crates/gilvt-app/src/workspace.rs`（`PaneView::Board(BoardPane)`，各 `match` 分支，标题 `◈ 看板` / `◈ Board`）、`crates/gilvt-app/src/actions.rs`（`OpenBoard`，`cmd-shift-b`，视图菜单项）、`crates/gilvt-app/src/persist/snapshot.rs`（窗口快照 `board: bool`、`board_active: bool`，`#[serde(default)]`，沿用 `monitor` 的做法，不升 `VERSION`；**规格 §7.1 的「升级快照版本」以此代替，Task 11 写回规格**）

**Interfaces:**
- Consumes: Task 4 `BoardState`。
- Produces:
  - `pub struct LineModel { pub filter: Option<ProjectId>, pub projects: Vec<ProjectSection> }`，`ProjectSection { id, name, color: Hsla, missing, lines: Vec<Line> }`，`Line { task: Option<CardId>, title, done: usize, total: usize, color: Hsla, stations: Vec<Station>, scroll_to: Option<usize> }`，`Station { id, title, status: Status, agents: Vec<(String, AgentDot)> }`
  - `pub fn build(snap: &Snapshot, filter: Option<ProjectId>, show_dropped: bool, live: &dyn Fn(&SessionRef) -> Option<AgentDot>) -> LineModel`
  - `Workspace::open_board(&mut self, window, cx)`：若任一窗口已有看板 pane → 激活该窗口并聚焦；否则在本窗口新建标签。默认筛选 = 当前聚焦 pane 的 `resolve_project_dir` 对应项目（不在库里 → 全部）。
  - `pub struct BoardUi { pub filter: Option<ProjectId>, pub selected: Option<CardId>, pub show_dropped: bool, pub drag: Option<DragState> }`
- 规则：
  - 「未分组」作为该项目的一条线（`task: None`，灰色），放在最后。
  - 任务 dropped 的线默认隐藏；dropped 站默认隐藏；`show_dropped` 显示。
  - `scroll_to` = 第一个 doing 站的下标。
  - 项目色：按项目 id 从主题强调色轮换；任务线在项目色上按序号调明度（±8% 步进）。
  - 站点脉动动画在「减少动态效果」开启时关闭。
  - 交互：点站选中；拖站（同线换序 / 拖到他线换任务 → `Op::Move`）；右键菜单（设状态、改名、删除〔确认〕）；线末端「＋」→ 内联输入框 → `Op::Add`；项目段末「＋ 新任务」；筛选标签；项目段标题右键「改名」（`Op::RenameProject`）；`missing` 项目标灰并显示「目录不存在」。
- [ ] **Step 1: 写失败的测试**（`line_model_tests.rs`）：`loose_changes_form_a_grey_last_line`、`dropped_hidden_by_default`、`scroll_to_first_doing`、`filter_limits_to_project`、`live_dots_from_sessions`、`snapshot_board_flags_default_false_for_old_files`（`persist/snapshot.rs` 测试模块）。
- [ ] **Step 2:** `cargo test -p gilvt-app line_model persist` → FAIL。
- [ ] **Step 3: 实现**模型、视图、`open_board`、快照保存 / 恢复。
- [ ] **Step 4:** PASS；`cargo build -p gilvt-app` 无警告。
- [ ] **Step 5: 提交** `feat(board): board tab with the line map`

### Task 7: 站点详情面板

**Files:**
- Create: `crates/gilvt-app/src/board/detail_model.rs`、`detail_model_tests.rs`、`board/detail_view.rs`
- Modify: `crates/gilvt-app/src/workspace/board.rs`（按钮动作）

**Interfaces:**
- Consumes: Task 2 `CardDetail`；`Agents` 中会话状态、轮次、最近时间线事件、TODO（M3a/M3b 现有数据）；`gilvt_agent::launch::new_agent_command`；`Workspace::run_command(Location, PathBuf, String, …)`；launcher 记住的选择（`launcher.json` 的 Prefs）。
- Produces:
  - `pub enum DetailBody { Doing { live: Vec<LiveSession>, gone: Vec<SessionRef> }, Todo { prev_open: Option<CardId>, is_next: bool }, Done { conclusion: Option<String>, took: Option<Duration>, files: Vec<FileDelta> }, Dropped }`
  - `pub struct Detail { crumb: String, title, position: (usize, usize), mini_line: Vec<Status>, notes: String, history: Vec<HistoryRow>, body: DetailBody }`
  - `pub struct LiveSession { session: SessionRef, name, pane: PaneId, location: String, status_line: String, waiting: bool, last_event: Option<String>, todo: Option<String> }`
  - `pub fn build(d: &CardDetail, live: &dyn Fn(&SessionRef) -> Option<LiveSession>, files: &dyn Fn(&SessionRef) -> Vec<FileDelta>) -> Detail`
  - `pub fn start_prompt(id: CardId, title: &str, task: Option<(CardId, &str)>) -> String`（Global Constraints 原文）
  - 动作：`跳到 pane`（focus 该 pane 的窗口与标签）、`过程检查器`（聚焦 pane 并打开检查器「过程」）、`打开会话回看`（M3d 入口）、`新建 Agent 开始做`（目录 = 项目 path；Agent / 模型 / 权限取 launcher 记住的选择；`prompt = start_prompt(..)`；`run_command(Location::NewTab, dir, new_agent_command(..))`；项目 `missing` 时禁用）、`标为进行中`、`重新打开`（→ todo）、备注就地编辑（失焦时 `Op::SetNotes`）；「经过」中的会话名可点，会话记录已被清理时提示「会话记录已不存在」。
- [ ] **Step 1: 写失败的测试**：`doing_lists_live_sessions_and_marks_waiting`、`left_sessions_show_as_gone`、`todo_reports_previous_open_station`、`todo_first_open_is_next`、`done_shows_conclusion_duration_files`、`start_prompt_text`（含任务 / 不含任务两种，逐字比较）、`start_prompt_command_quotes_prompt`（`new_agent_command` 结果中提示为一个 shell 参数）。
- [ ] **Step 2:** `cargo test -p gilvt-app detail_model` → FAIL。
- [ ] **Step 3: 实现**模型、绘制、动作。
- [ ] **Step 4:** PASS。
- [ ] **Step 5: 提交** `feat(board): station detail with live sessions and start-in-new-agent`

### Task 8: 左栏进度与检查器看板行

**Files:**
- Modify: `crates/gilvt-app/src/sidebar/model.rs` + `model_tests.rs`（项目组头加 `board_progress: Option<(usize, usize)>`，文字 `看板 4/9` / `Board 4/9`）、`sidebar/view.rs`（点击 → `open_board` 并筛选到该项目）、`crates/gilvt-app/src/inspector/model.rs` + `model_tests.rs`（状态卡下方 `board_row: Option<BoardRow>`，文字 `看板 #5 <title> · 任务 #3 2/5`）、`inspector/view.rs`（点击 → 打开看板并选中该站）

**Interfaces:**
- Consumes: `Board::progress`（经 `BoardState.snapshot` 计算，不另开库）、`cards_for_session`。
- Produces: `pub struct BoardRow { pub card: CardId, pub text: String }`；`board_row` 取当前会话关联的第一张 doing 卡片（多张时取最近 started 的）。
- [ ] **Step 1: 写失败的测试**：`project_group_shows_board_progress`、`no_progress_when_project_not_on_board`、`inspector_board_row_for_doing_card`、`no_row_when_card_done`。
- [ ] **Step 2:** FAIL。 **Step 3:** 实现。 **Step 4:** `cargo test -p gilvt-app sidebar inspector` PASS。
- [ ] **Step 5: 提交** `feat(board): board progress in the sidebar and the inspector`

### Task 9: DebugState `board`

**Files:**
- Modify: `crates/gilvt-app/src/debug_state/mod.rs`（`WindowState.board: Option<BoardDebug>`；顶层 `board_store: BoardStoreDebug`）、`collect.rs`、`rects.rs`、`tests.rs`；`docs/debug-state.md`

**Interfaces:**
- Produces（JSON 名即字段名）：
  - `board_store { path, access: "read_write"|"read_only_newer", notice: string|null, cards: number }`
  - `windows[].board { filter: string|null（项目路径）, selected: number|null, projects: [{ path, name, missing, progress: [done,total], lines: [{ task: number|null, title, rect, stations: [{ id, title, status, agents: [{agent, state}], rect }] }] }], detail: { id, kind: "doing"|"todo"|"done"|"dropped", rect, live: [{ session_id, waiting, rect_jump, rect_inspector }], buttons: { start_new_agent: rect|null, mark_doing: rect|null, reopen: rect|null, open_review: rect|null }, notes_rect } | null, add_station_rects: [{ task, rect }] }`
  - `windows[].sidebar.rows[]` 的项目组头增加 `board_progress: [done,total]|null`、`board_progress_rect`
  - `windows[].inspector.board_row: { card, text, rect } | null`
- [ ] **Step 1: 写失败的测试**（`debug_state/tests.rs`）：`board_fields_serialize_with_rects`、`board_absent_is_null`。
- [ ] **Step 2:** FAIL。 **Step 3:** 实现并写 `docs/debug-state.md`（新节「board」，`version` 不变——只增字段）。 **Step 4:** PASS。
- [ ] **Step 5: 提交** `feat(board): DebugState fields for the board`

### Task 10: fake agent 支持看板剧本

**Files:**
- Modify: `crates/gilvt-fake-agent/src/scenario.rs`（Bash 步骤新增 `exec = true`：真的用 `/bin/sh -c` 在 cwd 运行 `input.command`，继承环境，stdout 作为结果；可选 `stdin = "…"`）、`src/hooks.rs`（SessionStart 的 hook 命令捕获 stdout；含 `hookSpecificOutput.additionalContext` 时在 TUI 打印一行 `⎿ SessionStart 注入：<首行>` 并写入会话记录）、`src/args.rs`（无 `@scenario:` 的初始 prompt 以 `继续看板 #` 开头时选 `board-continue` 剧本，`{card}` 取 prompt 中的 id）
- Create: `tests/gui/scenarios/board-split.toml`（`add --task`、`add --under <id> -`（stdin 三行）、`start` 第一项、`done --note`）、`tests/gui/scenarios/board-continue.toml`（`gilvt board show {card}`、`start {card}`）；`crates/gilvt-fake-agent/scenarios/` 同名副本（按现有约定）
- Test: fake agent 现有的剧本解析 / 防脱节测试纳入两个新剧本；新增 `exec_steps_run_in_cwd_with_env`、`session_start_context_is_shown`

- [ ] **Step 1:** 写失败的测试。 **Step 2:** `cargo test -p gilvt-fake-agent` FAIL。 **Step 3:** 实现与剧本。 **Step 4:** PASS。
- [ ] **Step 5: 提交** `test(fake-agent): board scenarios and exec steps`

### Task 11: 验收用例与文档

**Files:**
- Modify: `docs/compat-checklist.md`（新节 `## AK. 项目看板`，带「用例」列）、`HACKING.md`（新节「项目看板」：CLI、注入、界面、状态文件表加 `board.db`、`board.db-wal`、`board.db-shm`）、`CHANGELOG.md`（`[Unreleased]` → Added：「项目看板：`gilvt board` 命令行记录任务与 change，⌘⇧B 线路图跨项目展示进展，站点详情显示正在做的会话，compact 后自动把当前项目的看板摘要交还给 Agent」）、`docs/design/2026-12-14-gilvt-project-board-design.md`（写回三处偏差：存储路径在 `state/`、注入由现有 SessionStart 命令输出、快照用 serde 默认字段不升版本）
- Create: `tests/gui/cases/AK/AK1.md` … `AK<N>.md`

清单行（每行一个用例，`requires: sandbox`，除非注明）：

| ID | 内容 |
|----|------|
| AK1 | fake agent `board-split`：卡片出现在线路图，第一站 doing 并显示 claude 圆点；`board_store.cards` 正确 |
| AK2 | `gilvt board` 各子命令在 pane 里的输出（list / show / next / export / 错误 id 退出 1） |
| AK3 | 会话关联：AK1 中 doing 站详情 `live[0].session_id` 等于该 pane 的会话 |
| AK4 | app 未运行时 CLI 直写（`sandbox.sh` 停 app 后在外部 shell 写，重启后出现） |
| AK5 | 两个 pane 同时循环 `note` 50 次 → 详情经过 100 条 |
| AK6 | `board.db` 写成垃圾后重启 → `notice` 提示、文件被改名、空看板 |
| AK7 | `schema_version` 改成 2 后重启 → 只读提示，CLI 写报错 |
| AK8 | worktree 与主仓库归为一个项目（左栏两组进度相同） |
| AK9 | 非 git 目录 `add` → 新项目以目录名出现 |
| AK10 | SessionStart 注入（fake agent 显示「SessionStart 注入」行，内容含 `[gilvt 项目看板 · `）；`inject_context=false` 时没有 |
| AK11 | 线路图：筛选标签、未分组灰线、dropped 默认隐藏 / 显示 |
| AK12 | 拖动站点换序与换线（手动：拖动；断言 DebugState） |
| AK13 | 详情三态：doing（live、waiting 描边）、todo（is_next / 前一站未完成）、done（结论、用时） |
| AK14 | 「跳到 pane」「过程检查器」 |
| AK15 | 「新建 Agent 开始做」：新标签运行的命令含启动提示，fake agent 进入 `board-continue` 并 `start` |
| AK16 | 左栏项目进度与点击筛选 |
| AK17 | 检查器看板行与点击选中 |
| AK18 | 看板标签 ⌘⇧B 在第二个窗口按下时切回已有窗口；重启后恢复 |
| AK19 | 远端 pane 运行 `gilvt board` → 提示并退出 1（`requires: remote`） |
| AK20 | 真实 claude：compact 后 Agent 上下文含看板摘要（`真实 claude（需要真实 compact）`） |
| AK21 | 真实 codex：SessionStart 注入是否生效（`真实 codex（以 Task 5 Step 0 结论为准）`） |

- [ ] **Step 1:** 写清单节与 21 个用例文件（格式同 `tests/gui/cases/AJ/AJ1.md`；坐标一律 `rect(...)`）。
- [ ] **Step 2:** `tests/gui/selftest.sh` → 通过（每行有用例、条件可解析、rect 路径存在）。
- [ ] **Step 3:** `tests/gui/selftest.sh --repeat 20`（本计划改了 DebugState 与 fake agent）→ 20 轮全过；失败即停并保留该轮。
- [ ] **Step 4:** `cargo test` 全绿；`cargo clippy --workspace` 无新警告。
- [ ] **Step 5:** 用 `gilvt-acceptance` skill：先回归全部已有用例，再跑 AK；含拖动 / 前台的用例先征得用户同意。结论写进 checklist「记录」。
- [ ] **Step 6:** 清理（CLAUDE.md「测试完成后清理过期的 binary」）：`sandbox.sh down`、删除本轮 `CARGO_TARGET_DIR` 与 `Gilvt.app`、`df -h ~` 写进交付说明。
- [ ] **Step 7: 提交** `acceptance: AK project board`
