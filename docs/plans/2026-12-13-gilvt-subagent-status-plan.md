# Subagent 状态与进展 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 主 session 等 subagents 时左栏显示「等待 N 个 subagents」（干活时附「· N 个 subagents」），右栏顶部有 subagent 汇总区，时间线里每个 subagent 有状态、进展、完整结果与改过的文件。

**Architecture:** `gilvt-agent` 的 `Timeline` 已为每个 session 在 tail 线程上解析主 transcript、subagent transcript 和 hooks。新增 `Timeline::subagents()` 从中算出账本（`Vec<Subagent>`）和 `SubagentLoad`（运行数、主 agent 是否只在等）。worker 发出 timeline 快照时把 `SubagentLoad` 一并交给主线程，主线程调用 `Registry::set_subagents` 重新判定 `Status`。hook 到达时时间线本来就会立即更新，所以 hooks 自动起到加速作用。

**Tech Stack:** Rust，gpui 0.2.2，`gilvt-agent` / `gilvt-app` / `gilvt-fake-agent` crates，GUI 用例 `tests/gui/`。

**Spec:** `docs/design/2026-12-13-gilvt-subagent-status-design.md`

## Global Constraints

- 左栏文字（中 / 英）：`● 等待 {n} 个 subagents` / `● Waiting on {n} subagents`；附加：`{原状态} · {n} 个 subagents` / `{原状态} · {n} subagents`。
- `Lost` 显示「已停止（无结果）」/「Stopped (no result)」；DebugState 取值 `lost`。
- DebugState 字段只增不改，`version` 保持 `1`。
- SSH 远端：只用主 transcript 能推出的部分（远端不读 subagent transcript，现状不变）。
- 主进程活着时不按时间判定 subagent 停止；主进程退出或 session `Ended` 后，`Running` → `Lost`。
- Codex 的 `wait` 调用（`link_background_followup` 里已识别的 `wait` 指向 subagent 时）算作等待 subagents。
- 每个用户可感知的改动在同一提交里给 `CHANGELOG.md` `## [Unreleased]` 加条目。
- 新 i18n 文字走 `crate::i18n::text(zh, en)`。

## Review Focus

1. **并行派发 3 个前台 subagents，逐个返回** → 计数 3→2→1，最后一个返回后变「思考中」，绝不在中途显示「思考中」或「空闲」。测试：Task 2 `parallel_foreground_counts_down`。
2. **后台 subagent 在主回合结束后完成** → 回合结束显示「等待 1 个」，task-notification 到达后变「空闲」，不卡「思考中」。测试：Task 2 `background_finishes_after_turn_end`。
3. **Esc 中断时有前台 subagent** → 前台的变 `Interrupted`；有后台 subagent 还在跑时状态是「等待」（spec §2 后台），后台的照旧计数，全部结束后回「空闲」。测试：Task 1 `interrupt_marks_foreground_only`、status.rs `esc_keeps_waiting_on_background_subagents`。
4. **session 结束（进程退出）时仍有 Running** → 全部 `Lost`，状态 `Ended`，不卡等待。测试：Task 3 `ended_session_marks_running_lost`。
5. **只有 hooks（transcript 还没写）时 `SubagentStart` 到达** → 已计为运行中，transcript 到达后不重复计数。测试：Task 1 `hook_then_transcript_counts_once`。

---

### Task 1: 账本 `Timeline::subagents()`

**Files:**
- Create: `crates/gilvt-agent/src/timeline/ledger.rs`
- Modify: `crates/gilvt-agent/src/timeline/model.rs`（`SubagentInfo` 加字段），`timeline/subagent.rs`（保存完整结果、background、tokens），`timeline/codex.rs`（spawn_agent 的完成 / background），`timeline/mod.rs`（`mod ledger; pub use`），`src/lib.rs`（导出）
- Test: `crates/gilvt-agent/tests/timeline_ledger.rs`

**Interfaces:**
- Produces:
  ```rust
  pub enum SubagentState { Running, Done, Failed, Interrupted, Lost }
  pub struct Subagent {
      pub id: String,               // 父调用 tool_use id / call_id
      pub agent_id: Option<String>,
      pub name: String,             // input.description，没有则类型，再没有则 "subagent"
      pub agent_type: Option<String>,
      pub background: bool,
      pub state: SubagentState,
      pub started: Option<SystemTime>,
      pub ended: Option<SystemTime>,
      pub current_step: Option<String>, // 最近一个 is_open 的子调用的 tool_label
      pub steps: usize,                 // 已结束的子调用数
      pub tokens: Option<u64>,
      pub result: Option<String>,       // 完整结果
      pub files: Vec<PathBuf>,          // Edit/Write/MultiEdit/NotebookEdit/apply_patch，去重保序
  }
  pub struct SubagentLoad { pub running: usize, pub background_running: usize, pub only_waiting: bool }
  impl Timeline {
      pub fn subagents(&self) -> Vec<Subagent>;   // 范围见下
      pub fn subagent_load(&self) -> SubagentLoad;
  }
  ```
  `SubagentInfo` 新增 `pub full_result: Option<String>`、`pub background: bool`、`pub tokens: Option<u64>`（原字段不动）。
- 范围：最近一个用户 prompt 所在回合的 spawner 调用，加更早回合中 `background && Running` 的。
- `only_waiting`：当前回合有开放调用且全部是 spawner（Claude `Agent`/`Task`、Codex `spawn_agent` 或指向 subagent 的 `wait`），或回合已结束且 `background_running > 0`。
- 状态映射：父调用 `ItemStatus::Running` 或 background 未完成 → `Running`；`Ok` → `Done`；`Failed`/`Denied` → `Failed`；`Interrupted` → `Interrupted`。background 的不随父调用结果结束，只由 task-notification / 子 transcript `end_turn` / Codex 完成记录结束。`Lost` 不在这里产生（Task 3）。

- [ ] **Step 1: 写失败测试**（用 `timeline_nested.rs` 的 `feed`/`feed_sub` 帮助函数风格，fixture 取现有 `tests/fixtures/claude/run1-full` 与 `codex/rollout-processes.jsonl`，缺的场景手写 JSONL 行）：
  - `foreground_running_then_done`：Task tool_use 后 `state == Running`、`current_step == Some("Read(foo.rs)")`；子 transcript 写一个 Read 完成后 `steps == 1`；父 tool_result 后 `Done`，`result` 为完整多行文本（不只第一句）。
  - `parallel_load`：两个 Task 开放 → `SubagentLoad { running: 2, background_running: 0, only_waiting: true }`；再开一个 Bash → `only_waiting == false`。
  - `background_survives_turn_end`：`isAsync` 结果 + `end_turn` → `background_running == 1, only_waiting == true`；`<task-notification>` 后 → `running == 0`。
  - `interrupt_marks_foreground_only`：一前台一后台，`[Request interrupted by user` → 前台 `Interrupted`，后台仍 `Running`。
  - `hook_then_transcript_counts_once`：先 `apply_hook("SubagentStart")` + 父 `PreToolUse`，`running == 1`；再喂 transcript 同一调用，仍 `running == 1`。
  - `files_are_collected`：子 transcript 里 Edit a.rs、Write b.rs、Edit a.rs → `files == [a.rs, b.rs]`。
  - `codex_spawn_and_wait`：rollout 里 `spawn_agent` + `wait` 开放 → `only_waiting == true, running == 1`；完成记录后 `Done`。
- [ ] **Step 2:** `cargo test -p gilvt-agent --test timeline_ledger` → 编译失败（未定义）。
- [ ] **Step 3:** 实现 `ledger.rs`，并在 `subagent.rs::sub_result` 里保留 `full_result`（`result` 仍是第一句），`spawner_result` 置 `background`，`count_sub_tokens` 累计到 `SubagentInfo.tokens`。
- [ ] **Step 4:** `cargo test -p gilvt-agent` 全部通过（含现有 `timeline_nested`、`timeline_codex`）。
- [ ] **Step 5:** commit `agent: a subagent ledger from the timeline`

### Task 2: `Status::Waiting` 与 `Registry::set_subagents`

**Files:**
- Modify: `crates/gilvt-agent/src/status.rs`，`crates/gilvt-agent/src/registry.rs`
- Test: `crates/gilvt-agent/tests/status.rs`，`tests/registry.rs`

**Interfaces:**
- Consumes: `SubagentLoad`（Task 1）
- Produces:
  ```rust
  Status::Waiting { subagents: usize }      // is_running() 返回 true
  Session.subagents_running: usize          // 任何状态下的运行数（左栏附加计数用）
  impl Registry { pub fn set_subagents(&mut self, key: &SessionKey, load: SubagentLoad, pane_visible: bool, now: Instant) -> Vec<Change>; }
  ```
- 规则（写成 `status.rs` 里的 `fn settle_subagents(s: &mut Session, load: SubagentLoad, pane_visible: bool, now: Instant)`，`set_subagents` 和每次 `transition` 之后都调用，用最近一次的 load）：
  1. `needs_you()`、`Error`、`Ended` → 不动，只更新计数。
  2. `load.only_waiting && load.running > 0` → `Waiting { subagents: load.running }`。
  3. 当前是 `Waiting` 且条件 2 不再成立：回合仍开（`turn_started.is_some()` 且没收到 TurnEnd）→ `Thinking`；否则走 `turn_end` 的收尾（`Idle`、`last_turn`、`unseen_done = !pane_visible`）。
  4. `background_tasks = load.background_running`（不再由 `Stop` 数组或 `SubagentStop` 决定；`TurnEnd{background_tasks}` 的值仅在 load 尚为 0 时临时取 max）。
  5. `ToolEnd` 不再在还有其他开放调用时直接 `resume`：由规则 2/3 决定。
- 删除 `SubagentStop` 的递减逻辑。

- [ ] **Step 1: 失败测试**：
  - `parallel_foreground_counts_down`：load `{3,0,true}` → `Waiting{3}`；`{2,0,true}` → `Waiting{2}`；`{0,0,false}` 且回合未结束 → `Thinking`。
  - `background_finishes_after_turn_end`：`TurnEnd{0}` 时 load `{1,1,true}` → `Waiting{1}`；load `{0,0,false}` → `Idle`，`unseen_done` 按 `pane_visible`。
  - `working_while_background_runs`：`Tool{Bash(ls)}` 且 load `{2,2,false}` → 状态仍 `Tool`，`subagents_running == 2`。
  - `approval_beats_waiting`：`NeedsApproval` 时 load `{1,0,true}` → 仍 `NeedsApproval`。
  - 更新现有 `claude_run_with_a_background_agent`：不再期望停在 `Thinking`，期望 `Waiting{1}` → `Idle`。
- [ ] **Step 2:** `cargo test -p gilvt-agent --test status --test registry` → FAIL。
- [ ] **Step 3:** 实现。
- [ ] **Step 4:** `cargo test -p gilvt-agent` 通过。
- [ ] **Step 5:** commit `agent: waiting on subagents is a status`

### Task 3: 把账本接到主线程

**Files:**
- Modify: `crates/gilvt-app/src/agents/timelines.rs`（`TimelineView` 加 `subagents: Vec<Subagent>`、`load: SubagentLoad`），`agents/worker.rs`（`snapshot` 时填），`agents/mod.rs`（处理 `Out::Timeline` 时调用 `registry.set_subagents`；session 非 live 时把视图里 `Running` 改 `Lost`）
- Test: `crates/gilvt-app/src/agents/worker_tests.rs`，`agents/state.rs` 的测试

**Interfaces:**
- Consumes: `Timeline::subagents/subagent_load`（Task 1），`Registry::set_subagents`（Task 2）
- Produces: `Agents::subagents(&self, key: &SessionKey) -> Vec<Subagent>`（已按 live 状态做过 `Lost` 映射；运行中在前按 `started` 升序，其余按 `ended` 降序）

- [ ] **Step 1: 失败测试**：`snapshot_carries_the_ledger`（worker 喂一个开放 Task，快照 `load.running == 1`）；`ended_session_marks_running_lost`（session `Ended` 后 `Agents::subagents` 全为 `Lost`，状态 `Ended`）；`restart_rebuilds_from_transcript`（新 worker 读同一 transcript，主进程活着 → `Running`）。
- [ ] **Step 2:** `cargo test -p gilvt-app agents::` → FAIL。
- [ ] **Step 3:** 实现。
- [ ] **Step 4:** 通过。
- [ ] **Step 5:** commit `app: the subagent ledger reaches the registry`

### Task 4: 左栏与其他状态消费者

**Files:**
- Modify: `crates/gilvt-app/src/sidebar/model.rs:237-275`（`status_line`、排序 :200、:282），`workspace/marks.rs:37`，`monitor/model.rs:516`，`inspector/model.rs:200,272`，`CHANGELOG.md`
- Test: `crates/gilvt-app/src/sidebar/model_tests.rs`（或现有测试文件），`workspace/marks.rs` 测试

- [ ] **Step 1: 失败测试**：`Waiting{3}` → `(Tone::Running, "● 等待 3 个 subagents")`；`Thinking` + `subagents_running == 2` → `"● 思考中 · 2 个 subagents"`；`Tool{Bash(ls)}` + 2 → `"● 执行中 · Bash(ls) · 2 个 subagents"`；英文对应；旧的「后台任务运行中」分支删除（由 Waiting / 附加计数取代）。
- [ ] **Step 2:** 运行 → FAIL。
- [ ] **Step 3:** 实现；`background_tasks > 0` 的判断改为 `status.is_running()`（Waiting 已包含）。
- [ ] **Step 4:** `cargo test -p gilvt-app` 通过。
- [ ] **Step 5:** CHANGELOG `### Fixed`：「主 session 等待 subagents 时左栏不再显示空闲或一直思考中，改为『等待 N 个 subagents』；干活时附带正在运行的 subagent 数。」commit `sidebar: waiting on N subagents`

### Task 5: 时间线里的 subagent

**Files:**
- Modify: `crates/gilvt-app/src/inspector/timeline_model.rs:133-160,462-467`，`inspector/timeline_view.rs:150-170`，`CHANGELOG.md`
- Test: `crates/gilvt-app/src/inspector/timeline_model_tests.rs`

**Interfaces:**
- Consumes: `SubagentInfo.{full_result, background, tokens}`、`ToolItem.children`
- Produces: 行模型 `SubagentRow { state: SubagentState, header_meta: String /* "1m12s · 14 步 · 23k tokens" */, result: Option<String>, files: Vec<PathBuf> }`，供 Task 7 导出 rect。

- [ ] **Step 1: 失败测试**：图标按 4+1 种状态不同；`header_meta` 格式（无 tokens 时省略该段）；展开后结果为完整文本，超过 20 行时 `collapsed == true`；`files` 顺序。
- [ ] **Step 2:** FAIL。
- [ ] **Step 3:** 实现。结果用 `gilvt-markdown` 渲染；文件点击走现有「在 gilvt 中打开」的路径（与 artifacts 面板相同的打开入口）。
- [ ] **Step 4:** 通过。
- [ ] **Step 5:** CHANGELOG `### Added`。commit `inspector: subagent progress, result and files`

### Task 6: 右栏顶部汇总区

**Files:**
- Create: `crates/gilvt-app/src/inspector/subagents_model.rs`，`inspector/subagents_view.rs`
- Modify: `inspector/view.rs`（放在现有内容之上），`inspector/mod.rs`，`CHANGELOG.md`
- Test: `crates/gilvt-app/src/inspector/subagents_model_tests.rs`

**Interfaces:**
- Consumes: `Agents::subagents`（Task 3）
- Produces: `SummaryModel { title: String /* "Subagents 3 个 · 2 运行中 · 1 已完成" */, running: Vec<SummaryRow>, finished: Vec<SummaryRow>, finished_expanded: bool }`，`SummaryRow { id, name, state, step_text, elapsed, steps }`；点击行调用时间线的「滚到并展开 id」。

- [ ] **Step 1: 失败测试**：无 subagent → 模型为 `None`（不画）；3 个（2 运行 1 完成）→ 标题文字、运行中排序、完成项默认折叠；`Lost` 计入标题「1 已停止」。
- [ ] **Step 2:** FAIL。
- [ ] **Step 3:** 实现模型与视图；时间线新增 `reveal(tool_use_id)`（滚动 + 展开）。
- [ ] **Step 4:** 通过；`cargo run` 手动看一眼排版。
- [ ] **Step 5:** commit `inspector: a subagent summary on top`

### Task 7: DebugState

**Files:**
- Modify: `crates/gilvt-app/src/debug_state/{collect.rs,timeline.rs,mod.rs}`，`docs/debug-state.md`
- Test: `crates/gilvt-app/src/debug_state/tests.rs`

- [ ] **Step 1: 失败测试**，断言新字段：
  - session：`status` 新取值 `waiting`；`running_subagents: n`；`subagents: [{ id, name, agent_type, background, state, current_step, steps, elapsed_ms, files }]`，`state ∈ running/done/failed/interrupted/lost`。
  - inspector：`subagent_summary: { rect, rows: [{ id, state, rect }] } | null`。
  - 时间线 subagent 项：`result_rect`、`files: [{ path, rect }]`。
- [ ] **Step 2:** FAIL → **Step 3:** 实现并写进 `docs/debug-state.md`（只增）→ **Step 4:** 通过。
- [ ] **Step 5:** commit `debug-state: subagents`

### Task 8: fake agent 剧本

**Files:**
- Modify: `crates/gilvt-fake-agent/src/scenario.rs`（新步骤 `subagent = { description, type, background, steps = [...], result, ms }`），`src/claude.rs`（写 Task tool_use、`subagents/agent-<id>.jsonl` + meta.json、async 结果与 task-notification、SubagentStart/Stop hooks），`src/codex.rs`（`spawn_agent` + `wait` + 完成记录）
- Create: `scenarios/subagents-parallel.toml`（前台 2 个并行，各 8 s、3 步，一个 Edit 文件），`scenarios/subagents-background.toml`（后台 1 个，主回合先结束，20 s 后完成），`scenarios/codex-subagents.toml`
- Test: `crates/gilvt-fake-agent/tests/formats.rs`（防脱节：生成的记录喂给 `gilvt_agent::Timeline` 得到期望账本）

- [ ] **Step 1:** 防脱节测试：三个剧本跑完后 `Timeline::subagents()` 的 state / steps / files 与剧本一致，中途快照 `subagent_load` 符合 Review Focus 1、2。
- [ ] **Step 2:** FAIL → **Step 3:** 实现（格式对齐 `gilvt-agent/tests/fixtures` 中的真实记录）→ **Step 4:** `cargo test -p gilvt-fake-agent` 通过。
- [ ] **Step 5:** commit `fake-agent: subagent scenarios`

### Task 9: 验收用例（AJ 节）

**Files:**
- Modify: `docs/compat-checklist.md`（新增 `## AJ. Subagent 状态与进展`，带「用例」列）
- Create: `tests/gui/cases/AJ/AJ1.md` … `AJ9.md`

| ID | 行 | 用例 |
|---|---|---|
| AJ1 | 并行 2 个前台 subagents 时左栏「等待 2 个 subagents」，逐个减到 1，再变思考中 / 空闲 | `subagents-parallel`，断言 `status`、`running_subagents` |
| AJ2 | 后台 subagent：主回合结束显示「等待 1 个」，完成后变空闲，不卡思考中 | `subagents-background` |
| AJ3 | 主 agent 干活时附「· N 个 subagents」 | `subagents-background` |
| AJ4 | 汇总区标题与列表、运行中排前、已完成折叠 | `subagent_summary` |
| AJ5 | 点汇总区一行，时间线滚到并展开该 subagent | 点 `rows[].rect`，断言展开 |
| AJ6 | 时间线 subagent 显示完整结果 | `result_rect` 存在，文字非第一句截断 |
| AJ7 | 点改过的文件在 gilvt 中打开 | 点 `files[].rect`，断言打开的标签 |
| AJ8 | Codex `spawn_agent` + `wait` 显示等待 | `codex-subagents` |
| AJ9 | 真实 Claude 后台 subagent 端到端 | `真实 claude（fake agent 无法覆盖真实时序）`，`requires: real-claude` |

- [ ] **Step 1:** 写清单行和 9 个用例文件（格式见 `tests/gui/README.md`）。
- [ ] **Step 2:** `tests/gui/selftest.sh` 通过；因改了 DebugState 与 fake agent，再跑 `tests/gui/selftest.sh --repeat 20`（首次失败即停并保留失败轮次）。
- [ ] **Step 3:** commit `acceptance: AJ subagent status`
