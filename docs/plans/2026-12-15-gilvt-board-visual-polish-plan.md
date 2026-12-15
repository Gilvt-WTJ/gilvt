# 看板视觉优化与删除入口 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 线路图站点用状态色、两行标题和更宽间距；右键菜单与详情面板换新样式；任务 / 站 / 项目都有显眼的删除入口，删除可在 5 秒内撤销。

**Architecture:** 数据层在 `gilvt-board` 加两个 Op（DeleteTree、DeleteProject），CLI 跟着扩展；GUI 在 `crates/gilvt-app/src/board/`（view.rs、detail_view.rs、mod.rs）和 `workspace/board.rs` 里改渲染与交互；撤销在 UI 层实现为「延迟提交」，不改表结构。

**Tech Stack:** Rust、gpui 0.2.2、rusqlite（bundled）。

**Spec:** `docs/design/2026-12-15-gilvt-board-visual-polish-design.md`

## Global Constraints

- 站宽 140px，站间距 24px；标题最多 2 行，超出「…」，悬停 tooltip 显示全文。
- 状态色固定：done = `ui.done.ring` 实心 + ✓（26px）；doing = `ui.accent` 环 + 呼吸光（30px，站淡蓝底 alpha 0.08）；todo = `ui.text_3` 空心（26px）；dropped = `ui.text_4` 空心 + ×、标题删除线（26px）。轨道保留项目色，alpha 0.55。
- 撤销窗口 5 秒；pane 关闭或应用退出时立即提交待删除项。
- 不改表结构、不升 `schema_version`。
- DebugState 字段只增不改，写进 `docs/debug-state.md`。
- 所有界面文字走 `crate::i18n::text(zh, en)`。
- 用户可感知的改动在同一提交里加 CHANGELOG `[Unreleased]` 条目。
- board 相关测试需 `--features gilvt-client/board`。

## Review Focus

- 删除正被会话「进行中」的站：撤销窗口内会话 hook 写入同一卡片 → 提交时卡片仍应被删除，不报错。
- 撤销窗口内又删除第二个对象：两个都应待提交，第一个立即提交，提示切换到第二个（只保留一个撤销槽）。
- 选中的站被删除：`selected` 清空，详情面板关闭；撤销后不自动重新选中。
- 删除项目后筛选器正指向该项目：`filter` 回到 `null`。
- 只读看板（`read_only_newer`）：所有删除入口不显示。

---

### Task 1: 数据层 DeleteTree / DeleteProject 与 CLI

**Files:**
- Modify: `crates/gilvt-board/src/ops.rs`（Op 枚举与 apply）、`crates/gilvt-board/src/render.rs`（结果文字）
- Modify: `crates/gilvt-cli/src/board.rs`（`rm --all`、`rm-project`）
- Test: `crates/gilvt-board/src/ops_tests.rs`、`crates/gilvt-board/src/render_tests.rs`、`crates/gilvt-cli/src/board_tests.rs`

**Interfaces:**
- Produces: `Op::DeleteTree { id: CardId }`、`Op::DeleteProject { project: ProjectId }`（serde 风格与现有变体一致）。

- [ ] **Step 1: 失败测试**
  - `delete_tree_removes_task_and_its_changes`：任务 t 下两站 a、b，加 events；apply DeleteTree{t} 后 t、a、b 都 NotFound，events / card_sessions 无残留，其他任务不受影响。
  - `delete_tree_on_a_change_deletes_just_it`。
  - `delete_project_removes_everything`：项目两任务若干站；apply 后快照无该项目，其他项目完好，再 apply 返回 `Invalid`。
  - render：`已删除 #5 及其 2 个站`、`已从看板移除项目「gilvt」`。
  - CLI：`p("rm 6 --all") == Cmd::Write(Op::DeleteTree{id:6})`；`rm-project <dir>` 解析为按目录解析出的项目 id（用现有 `resolve_project_dir`；不存在的项目报错）。
- [ ] **Step 2: 运行确认失败** `cargo test -p gilvt-board -p gilvt-cli`
- [ ] **Step 3: 实现**（一个 IMMEDIATE 事务内删 card_sessions → events → cards → projects）
- [ ] **Step 4: 运行确认通过**
- [ ] **Step 5: 提交**（CHANGELOG Added：CLI `rm --all`、`rm-project`）

### Task 2: 线路图站点状态色、排版与任务进度条

**Files:**
- Modify: `crates/gilvt-app/src/board/view.rs`（`station`、`line_row`、常量）、`crates/gilvt-app/src/board/line_model.rs`（如需每线 doing 计数）
- Modify: `crates/gilvt-app/src/debug_state/`（站 `color_role`）、`docs/debug-state.md`
- Test: `crates/gilvt-app/src/board/line_model_tests.rs`

**Interfaces:**
- Produces: `fn status_color(s: Status, ui: &UiColors) -> Hsla`（view.rs，后续任务的菜单圆点复用）；`Line.doing: usize`。

- [ ] **Step 1: 失败测试** `line_counts_doing`：一线 3 站（done/doing/todo）→ `done==1, doing==1, total==3`；dropped 不计入 total。
- [ ] **Step 2: 确认失败**
- [ ] **Step 3: 实现** Global Constraints 中的尺寸与颜色；标题用 `line_clamp(2)`（gpui 有则用，无则固定高 32px + overflow_hidden + text_ellipsis）并加 `.tooltip`；状态小标签；左侧进度条（高 4px，绿色填充按 done/total）。DebugState 站加 `color_role`（等于状态名）。
- [ ] **Step 4: 确认通过**，`cargo build -p gilvt-app` 无警告
- [ ] **Step 5: 提交**（CHANGELOG Changed：站点改为状态色，标题两行）

### Task 3: 右键菜单与详情面板新样式

**Files:**
- Modify: `crates/gilvt-app/src/board/view.rs`（`menu_overlay`）、`crates/gilvt-app/src/board/detail_view.rs`

- [ ] **Step 1: 实现菜单**：顶部「#id 标题」灰字；状态项带 `status_color` 圆点、当前项浅底 + ✓；圆角 10、行高 30、`shadow_lg`；悬停 `k.chip` 浅底；分组分隔线；删除红色。项目菜单的「从看板移除…」在 Task 4 加，本任务只改样式。
- [ ] **Step 2: 实现详情面板**：头部面包屑 + 状态徽标；分区改为 `border_1` 圆角 8 卡片，标题 11px 灰字。现有按钮与 `RectId` 全部保留。
- [ ] **Step 3:** `cargo test -p gilvt-app --features gilvt-client/board board::` 全过（detail_model 测试不受影响）。
- [ ] **Step 4: 提交**（CHANGELOG Changed 合并进 Task 2 那条）

### Task 4: 删除入口、确认与撤销

**Files:**
- Modify: `crates/gilvt-app/src/board/mod.rs`（`BoardUi`：`confirm` 改为枚举 `Confirm { Card{id,title}, Task{id,title,n}, Project{id,name,tasks,stations} }`；`pending_delete: Option<PendingDelete { op: Op, label: String, hide: Vec<CardId>|ProjectId, deadline }>`）
- Modify: `crates/gilvt-app/src/workspace/board.rs`（`board_ask_delete_*`、`board_answer_delete(choice)`、`board_undo_delete`、`board_commit_pending`；5 秒定时器用 `cx.spawn` + `Timer::after`；pane 关闭与 `on_app_quit` 时提交）
- Modify: `crates/gilvt-app/src/board/view.rs`（站悬停 ×、任务行悬停垃圾桶、确认条三种文字与按钮、底部撤销提示、模型构建时过滤待删除项）、`detail_view.rs`（头部删除按钮）
- Modify: `crates/gilvt-app/src/debug_state/`、`docs/debug-state.md`（站 / 线 `rect_delete`、`detail.buttons.delete`、`confirm`、`undo`）
- Test: `crates/gilvt-app/src/board/` 下新 `pending_tests.rs`（纯逻辑：过滤、单槽替换）

**Interfaces:**
- Consumes: Task 1 的 `Op::DeleteTree`、`Op::DeleteProject`；Task 2 的 `status_color`。

- [ ] **Step 1: 失败测试**
  - `pending_hides_card_and_children`：模型构建时传入待删除的任务 → 该线消失；传入站 → 只少一站。
  - `second_delete_commits_the_first`：单槽替换返回被挤出的 Op。
  - `deleting_selected_clears_selection`、`deleting_filtered_project_clears_filter`。
- [ ] **Step 2: 确认失败**
- [ ] **Step 3: 实现**；只读看板不画任何删除入口。
- [ ] **Step 4: 确认通过**，全部 board 测试通过
- [ ] **Step 5: 提交**（CHANGELOG Added：悬停删除、移除项目、撤销）

### Task 5: 验收用例

**Files:**
- Modify: `docs/compat-checklist.md`（AK 节末尾追加 AK25–AK29）
- Create: `tests/gui/cases/AK/AK25.md` … `AK29.md`

- [ ] **Step 1:** 写五行与五个用例：
  - AK25 状态色：fake 数据各状态一站 → `stations[].color_role` 等于 `status`；长标题站 `rect` 宽 140。
  - AK26 悬停删除站 → 确认 → `undo` 出现 → 点撤销 → 站仍在且 `gilvt board list` 可见；再删一次等 6 秒 → list 中消失。
  - AK27 删任务两种方式：「只删任务」后站出现在未分组线；「连同站」后都消失。
  - AK28 项目右键「从看板移除…」→ 确认 → 6 秒后 `projects` 无该项目，`filter == null`。
  - AK29 详情面板删除按钮 `detail.buttons.delete` → 确认 → 详情关闭（`detail == null`）。
- [ ] **Step 2:** `tests/gui/selftest.sh` 通过（单轮；DebugState 改动需 `--repeat 20`，跑前问用户）
- [ ] **Step 3: 提交**
