# 看板 v2 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 看板改为竖向：顶部「正在进行」卡片、按项目的任务卡片网格（已完成站可展开、已完成任务折叠）；未读完成；项目自动命名；左栏固定入口。

**Architecture:** `gilvt-board` 升 schema v2（`projects.name_source`、`cards.unread`）并加 Op；CLI 加 `name`；SessionStart 注入加命名提示；GUI 新建纯逻辑视图模型 `board/v2_model.rs`（替代 `line_model` 的布局用途），`board/view.rs` 按它重画；左栏加入口行。

**Tech Stack:** Rust、gpui 0.2.2、rusqlite（bundled）。

**Spec:** `docs/design/2026-12-15-gilvt-board-v2-design.md`

## Global Constraints

- 列数：看板内容宽 ≥ 1200px 3 列，≥ 760px 2 列，否则 1 列。
- 「正在进行」按站最新 event 时间倒序；任务卡里有进行中站的任务排前，其余按任务 order；全部完成（不含已放弃）的任务进「已完成的任务」，默认折叠。
- 名称来源优先级：user > agent > readme > dir；agent 名只在来源 ≠ user 时生效；名字 1–40 字符（trim 后）。
- 未读：站变 done 时 unread=1，GUI 发起（`by_user: true`）时 0；离开 done 清 0；选中站详情 = 已读。
- schema_version 1 → 2；迁移：名字 ≠ 目录名的项目 `name_source='user'`，否则 `'dir'`；所有卡 `unread=0`。
- 不用 emoji；用户可见文字走 `crate::i18n::text(zh, en)`；CHANGELOG `[Unreleased]` 同提交。
- DebugState 只增不改（旧字段在新布局下仍要有值或为 null，文档注明），写进 `docs/debug-state.md`。
- board 测试需 `--features gilvt-client/board`；不要 `cargo fmt --all`。
- gpui 0.2.2：`line_clamp` 与 `text_ellipsis` 不要同时用于可能含 CJK 的文字（会 panic）。

## Review Focus

- v1 库（用户的 dev 库）打开后自动迁移到 v2，旧数据完好、看板正常显示。
- 没有任何进行中的站、没有任何项目、只有已完成任务的项目：页面不空白、不崩溃。
- 极长的中文标题（> 200 字）在卡片里换行不溢出、不崩溃。
- 筛选到某项目后该项目被删除 / 改名：筛选与显示名即时更新。
- 未读站被删除或被放弃：未读计数随之减少。

---

### Task 1: 数据层 schema v2、命名与未读 Op、CLI `name`

**Files:** `crates/gilvt-board/src/{db.rs,ops.rs,query.rs,types.rs,project.rs,render.rs}` 及其 `_tests.rs`；`crates/gilvt-cli/src/board.rs`、`board_tests.rs`；CHANGELOG。

**Interfaces — Produces:**
- `ProjectView { …, name_source: NameSource }`，`enum NameSource { User, Agent, Readme, Dir }`（serde 小写）。
- 卡片视图加 `unread: bool`、`last_event_at: i64`。
- `Op::NameProject { project_dir: PathBuf, name: String }`、`Op::MarkRead { ids: Vec<CardId> }`、`Op::MarkAllRead { project: Option<ProjectId> }`；`Op::SetStatus` 加 `#[serde(default)] by_user: bool`；`RenameProject` 设来源 user。
- `fn readme_name(dir: &Path) -> Option<String>`（project.rs）：README(.md) 首个 `# ` 行 → Cargo.toml `[package] name` → package.json `name`；截 40 字符。新项目创建时用它（有则来源 readme）。
- CLI：`gilvt board name "<名字>"`（cwd 的项目）。

- [ ] 失败测试：`migrates_v1_to_v2`（用 v1 建表 SQL 建库、插数据后 open → version 2、改过名的项目 source=user）、`agent_name_does_not_override_user`、`done_sets_unread_unless_by_user`、`reopen_clears_unread`、`mark_read_and_mark_all_read`、`readme_name_prefers_heading_then_cargo_then_package_json`、`name_is_trimmed_and_limited_to_40`、CLI `p("name Agent Box")`。
- [ ] 确认失败 → 实现 → `cargo test -p gilvt-board -p gilvt-cli` 通过，`cargo build -p gilvt-app` 通过。
- [ ] 提交（CHANGELOG Added：`gilvt board name`）。

### Task 2: SessionStart 命名提示

**Files:** `crates/gilvt-client/src/hook/board_context.rs`、`crates/gilvt-board/src/render.rs`（及测试）。

- [ ] 失败测试：来源为 readme/dir 时注入文本末尾含 `gilvt board name`，来源 agent/user 时不含；有未完成事项摘要和用法提示两条路径都覆盖。提示原文见 spec §4。
- [ ] 实现、`cargo test -p gilvt-board -p gilvt-client --features gilvt-client/board` 通过、提交（CHANGELOG Added：项目自动命名）。

### Task 3: v2 视图模型（纯逻辑）

**Files:** Create `crates/gilvt-app/src/board/v2_model.rs`、`v2_model_tests.rs`；`board/mod.rs`（UI 状态：`expanded_done: HashSet<CardId>`、`done_tasks_open: HashSet<ProjectId>`，随布局保存）。

**Interfaces — Produces:**
```rust
pub struct BoardV2 { pub doing: Vec<DoingCard>, pub projects: Vec<ProjectBlock>, pub unread_total: usize, pub doing_total: usize }
pub struct DoingCard { pub station: CardId, pub task: Option<CardId>, pub project: ProjectId, pub project_name: String, pub path_short: String, pub color: Hsla, pub task_title: String, pub title: String, pub agents: Vec<(String, AgentDisplay)>, pub last_at: i64 }
pub struct ProjectBlock { pub id: ProjectId, pub name: String, pub name_source: NameSource, pub path_short: String, pub color: Hsla, pub missing: bool, pub done: usize, pub total: usize, pub doing: usize, pub tasks: Vec<TaskCard>, pub done_tasks: Vec<DoneTask> }
pub struct TaskCard { pub id: Option<CardId>, pub title: String, pub done: usize, pub total: usize, pub unread: usize, pub done_stations: Vec<StationRow>, pub open_stations: Vec<StationRow>, pub expanded: bool }
pub struct StationRow { pub id: CardId, pub title: String, pub status: Status, pub sub: String, pub unread: bool, pub agents: Vec<(String, AgentDisplay)> }
pub struct DoneTask { pub id: CardId, pub title: String, pub stations: usize, pub done_at: i64 }
pub fn build(snap: &Snapshot, filter: Filter, ui: &V2Ui, agents: &dyn Fn(CardId) -> Vec<(String, AgentDisplay)>, accents: &[Hsla]) -> BoardV2
pub enum Filter { All, Project(ProjectId), Unread }
pub fn columns(width_px: f32) -> usize
```
（未分组的站作为 `id: None` 的任务卡「未分组」。`path_short` 用 `~` 替换 HOME。已放弃的站只在「显示已放弃」时出现在 open_stations。）

- [ ] 失败测试：doing 排序、任务排序（有 doing 的在前）、全部完成任务进 done_tasks、unread 计数、Unread 筛选只留含未读的任务且 `expanded=true`、`columns(1199.)==2`/`columns(1200.)==3`/`columns(759.)==1`、空快照不 panic。
- [ ] 实现、测试通过、提交。

### Task 4: v2 看板渲染与交互

**Files:** `crates/gilvt-app/src/board/view.rs`（重写主体：顶栏、正在进行、项目段、任务卡、已完成任务；保留 menu_overlay / confirm_bar / undo / add_project_form）、`workspace/board.rs`（展开 / 折叠、竖向拖放落点）、`debug_state/`、`docs/debug-state.md`。

- [ ] 按 spec §2 渲染；卡片宽度用列数等分；所有文字可换行（不用 line_clamp+ellipsis）；点站行 / 正在进行卡 = 选中；「跳到会话」沿用现有跳转；悬停删除、右键、拖放迁到新元素上（RectId 复用 `BoardStation(id)`，新增 `BoardTaskCard`、`BoardDoneToggle`、`BoardDoingCard`、`BoardDoneTasksToggle`）。
- [ ] DebugState 新字段（spec §验收），旧的 `lines[]` 继续按任务输出（`rect` = 任务卡），`stations[].rect` = 站行。
- [ ] `cargo test -p gilvt-app --features gilvt-client/board board debug_state` 通过、build 无新警告、提交（CHANGELOG Changed：看板 v2）。

### Task 5: 未读与左栏入口

**Files:** `board/view.rs`（筛选项「新完成（未读）」、「全部标为已读」、未读点）、`workspace/board.rs`（选中即 `MarkRead`；GUI 标完成带 `by_user: true`）、`sidebar/view.rs` + `sidebar/model.rs`（顶部入口行，点击 = `open_board`，看板激活时高亮）、`debug_state/`、`docs/debug-state.md`。

- [ ] 失败测试（sidebar model）：入口计数 = doing_total / unread_total；为 0 时文字隐藏。
- [ ] 实现、测试通过、提交（CHANGELOG Added：左栏入口、未读完成）。

### Task 6: 验收用例

**Files:** `docs/compat-checklist.md`（AK30–AK35）、`tests/gui/cases/AK/AK30.md`…`AK35.md`；更新依赖横向线路的旧用例（grep `stations[` 的 rect 宽度、`lines[` 的行几何、`add_station_rects`）。

- AK30 左栏入口：显示进行中数，点击打开看板。
- AK31 正在进行：两个项目各一个 doing 站 → `doing` 两张卡，含项目名与任务名；点卡选中。
- AK32 已完成站展开 / 收起；已完成任务折叠组。
- AK33 未读：CLI `done` 一站 → 左栏与筛选项显示 1、站 `unread`；选中后清零；「全部标为已读」。
- AK34 自动命名：仓库含 README `# Demo Project` → 新项目名「Demo Project」、`name_source=="readme"`；`gilvt board name "X"` → agent；看板改名后再 `name` 不生效。
- AK35 中文长标题与窄窗：单列，标题完整换行，无崩溃。
- [ ] `tests/gui/selftest.sh` 单轮通过、提交。
