# Subagent 状态与进展（设计）

日期：2026-12-13　分支：`feat/subagent-status`（基于 `main` 0.7.0）

## 为什么做

Claude Code 和 Codex 经常派发 subagents 做事。主 session 在等 subagents 结果时，左栏经常显示「空闲中」或「思考中」，用户无法判断它到底在干活、在等，还是真的停了。右栏检查器里 subagent 的进展和状态也显示得很不全：看不出哪个还在跑、在做哪一步、跑了多久、最后交回了什么。

成功的样子：主 session 在等 subagents 时，左栏明确写「等待 N 个 subagents」，最后一个结束后才变回「空闲中」（或主 agent 接着干活时变成「思考中」）。打开右栏，顶部一眼能看到所有 subagents 的状态；点进去能看到它的进展和产物。

## 目标

1. **状态准确**：只要还有 subagent 没结束，主 session 不显示「空闲中」，也不卡在「思考中」。Claude（前台和后台 subagents、装与没装 hooks）和 Codex（`spawn_agent`）都适用。
2. **左栏**：session 行显示「等待 N 个 subagents」。仍然一个 session 一行，不展开子行。
3. **右栏顶部汇总区**：「N 个 subagents：a 运行中 · b 已完成 · c 失败」加列表。每行有名字（描述或类型）、状态、当前步骤（如「执行中 Read foo.rs」）、已用时间、步数。点一行跳到时间线里对应的 subagent 并展开。
4. **时间线里的 subagent**：⎇ 图标区分运行中 / 已完成 / 失败 / 中断；标题行带用时、步数、token（拿得到时）。展开后看到：
   - 完整结果：它最后交回主 agent 的那段话，用 Markdown 渲染，不再只显示第一句；
   - 改过或新建的文件列表，来自它的 Edit / Write / apply_patch 调用；点文件在 gilvt 里打开。

## 非目标

- 不在左栏为每个 subagent 单独占一行。
- 不能从 gilvt 里控制 subagent（停止、重试、发消息）。
- 不显示 subagent 里的 subagent 的汇总（嵌套的照常显示在时间线里，汇总区只列主 session 直接派发的）。
- 不改 Claude / Codex 的 hooks 安装方式。
- SSH 远端 session 这次只修状态判断（主 transcript 能推出的部分）；远端 subagent transcript 的进展与汇总区留到下一步。（用户决定）

## 反目标（技术上做到了也算失败）

- 左栏和右栏对同一个 subagent 说法不一致（一边运行中，一边已完成）。
- 主 session 明明结束了，却因为某个 subagent 记录不完整，永远卡在「等待」。必须有兜底。
- 为了实时性让轮询或解析明显变慢：现有每秒一次的 agents 轮询不能因为 subagent 文件多而卡顿。

## 选定的做法：以对话记录为准（方案 A）

考虑过的三种：

| 方案 | 做法 | 取舍 |
|---|---|---|
| **A（选定）** | 从主 transcript 里未返回的 Task/Agent/`spawn_agent` 调用、后台 agent 的启动与完成通知、subagent 自己的 transcript，算出每个 subagent 的状态；状态判断和右栏共用这份数据。hooks 只用来让状态更早变化 | 覆盖 Claude 前后台、无 hooks、Codex；两栏一致。要改状态判断核心，测试多 |
| B | 用 Claude 的 `SubagentStart` / `SubagentStop` hooks 计数 | 改动小，但 Codex 和无 hooks 的 Claude 修不了 |
| C | 只修现有 bug（计数到 0 后清掉卡住的「思考中」、并行调用逐个计数） | 最快，但状态仍不看 subagents，后台 subagent 仍显示空闲 |

用户选了 A。

## 现状（origin/main）

- `Status`（`crates/gilvt-agent/src/status.rs`）：`Idle / Thinking / Tool / NeedsApproval / Asking / Error / Ended`，旁边有 `background_tasks` 计数，只来自 Claude `Stop` hook 的 `background_tasks` 数组。
- `SubagentStart` 不做事，`SubagentStop` 把计数减 1；减到 0 时状态停在 `Thinking`，没有事件清掉它 → 「思考中」卡住。
- Codex 和无 hooks 的 Claude，回合结束一律 `TurnEnd{background_tasks: 0}` → 后台 subagents 在跑时直接「空闲中」。
- `ToolEnd` 不分是哪个调用；并行派发多个 subagents 时第一个返回就切「思考中」。
- 时间线（`crates/gilvt-agent/src/timeline/subagent.rs`）已经能把 subagent transcript 关联到派发它的调用，识别 `isAsync`，有 `SubagentInfo{agent_id, agent_type, result, done}`。但状态判断完全不用这份数据。
- fake agent 没有 subagent 剧本。

## 设计

### 1. 一份 subagent 账本（gilvt-agent）

在 `gilvt-agent` 里新增按 session 维护的 subagent 账本：`Vec<Subagent>`，每项：

- `id`：派发调用的 tool_use id；有 agentId 时也记下；
- `name`（描述，没有就用类型）、`agent_type`；
- `background: bool`；
- `state`：`Running / Done / Failed / Interrupted / Lost`；`Lost` 显示为「已停止（无结果）」，DebugState 取值 `lost`（新增取值）；
- `started_at`、`ended_at`（来自记录里的时间戳）；
- `current_step`：最近一个还没返回的工具调用的标签，和现有 `Tool{label}` 的格式一样；
- `steps`：已完成的工具调用数；
- `tokens`：拿得到就填（Claude subagent transcript 的 usage）；
- `result`：最后交回的完整文字；
- `files`：改过 / 新建的文件路径（去重，保持首次出现的顺序）。

**数据来源（以记录为准）：**

- Claude 前台：主 transcript 里 Task/Agent 的 tool_use → `Running`；对应 tool_result → `Done`（`is_error` → `Failed`）。
- Claude 后台：tool_result 是「已在后台启动」→ 仍 `Running`；之后主 transcript 里的 task-notification（或 subagent transcript 的结束）→ `Done/Failed`。
- 进展：subagent 自己的 transcript（`subagents/agent-*.jsonl`，关联规则沿用 `timeline/subagent.rs`）。
- Codex：`spawn_agent` 调用与对应的子 rollout / `SubAgentActivity` 记录，规则沿用 `timeline/codex.rs`。
- 中断：主 session 收到 `Interrupted` 时，所有前台 `Running` → `Interrupted`。后台的不动，它们不随 Esc 停止。
- 解析复用时间线已有的关联逻辑，不另写一套。时间线与账本的关系见「留给实现者」。

**hooks 作为加速：** Claude 的 `SubagentStart` / `SubagentStop` / 带 `agent_id` 的 Pre/PostToolUse 到达时，立刻更新账本里对应项（开始、结束、当前步骤），不等 transcript 写盘。之后 transcript 的结果覆盖 hook 的推断。

### 2. 状态

`Status` 增加一个变体 `Waiting { subagents: usize }`，显示为「等待 N 个 subagents」。

- 主 agent 自己在思考或执行普通工具时，仍是 `Thinking` / `Tool`。subagent 不会把它盖掉。
- 主 agent 唯一在做的事是等 subagents 时，状态为 `Waiting{n}`，`n` = 账本里 `Running` 的数量。两种情况算「唯一在做的事」：
  - 前台：所有未返回的调用都是 subagent 调用（包括并行派发多个）；
  - 后台：回合已结束，但还有后台 subagent 在跑。
- 并行时每返回一个，`n` 减 1。全部返回后：主 agent 若接着生成 → `Thinking`；回合已结束 → `Idle`。这样修掉卡住的「思考中」。
- `NeedsApproval` / `Asking` 优先级最高，照旧。
- `is_running()` 把 `Waiting` 算作运行中：防休眠、「完成未看」等现有逻辑都把等待当成还在干活。
- `background_tasks` 字段保留（DebugState 字段只增不改），值改为由账本算出的后台 `Running` 数。不再单独读 `Stop` hook 的数组；数组只作为加速信号。
- **Codex 的 `wait`**：等待子 agent 的 `wait` 类调用算作等待 subagents，不算普通工具（`Waiting{n}`）。主回合结束时子 agent 仍在跑，按后台处理。（设计者的决定）
- **兜底**：只要主 session 的进程还活着，就不按时间判定 subagent 停止（后台 subagent 可能跑一条十几分钟的命令而不写记录）。主进程退出或 session `Ended` 后，仍是 `Running` 的一律标为 `Lost`。（设计者的决定）
- **重启 / 重新接上**：gilvt 重启后从记录重建账本。主进程还活着 → 没有完成记录的按 `Running`；主进程已不在 → `Lost`。（设计者的决定）

### 3. 左栏

- session 行状态文字：`● 等待 3 个 subagents`。颜色与「执行中」同一套，不用「需要你」的颜色。
- 主 agent 自己在思考 / 执行工具、同时还有 subagents 在跑时，附上个数：`● 思考中 · 2 个 subagents`、`● 执行中 Bash(...) · 2 个 subagents`。（用户决定）
- 不展开子行。

### 4. 右栏（检查器）

**顶部汇总区**（仅当本 session 有 subagents 时出现，在现有内容之上）：

```
Subagents  3 个 · 2 运行中 · 1 已完成
 ⟳ 查找调用点        执行中 Grep "fn transition"   1m12s · 14 步
 ⟳ 写测试            执行中 Edit status_tests.rs     48s · 6 步
 ✓ 读设计文档        已完成                          32s · 5 步
```

- 运行中的排前面，按开始时间排列；已完成的折叠在「已完成 N 个」下，可展开。
- 范围：从最近一次用户输入起派发的 subagents，加上之前回合派发、仍在运行或刚结束而你还没看过的后台 subagents。（设计者的决定）
- 点一行：时间线滚到对应的 subagent 并展开它。

**时间线里的 subagent：**

- 图标按状态区分：运行中 / 已完成 / 失败 / 中断。
- 标题行：`Task · <类型> · <描述>  1m12s · 14 步 · 23k tokens`。
- 展开后：
  1. 嵌套的步骤（现有）；
  2. **结果**：完整的结果文字，Markdown 渲染。超过一屏时先折叠，点「展开全部」显示全文；
  3. **改过的文件**：列表，点一个在 gilvt 的编辑器 / 查看器里打开。

### 5. DebugState（`docs/debug-state.md`，只增不改，`version` 不变）

- session 上增加 `subagents`：`[{ id, name, agent_type, background, state, current_step, steps, elapsed_ms, files }]`。
- 状态字段新增取值 `waiting`，以及 `running_subagents`（正在跑的 subagent 数，任何状态下都填）。
- 检查器增加 `subagent_summary`：`{ rect, rows: [{ id, state, rect }] }`。
- 时间线 subagent 项增加 `result_rect`、`files: [{ path, rect }]`。现有 `status` 字段已有 `running/ok/failed/interrupted`，沿用。

### 6. 测试与验收

- `gilvt-agent` 单元测试：前台单个、前台并行、后台（回合结束后仍在跑）、中断、兜底超时、Codex `spawn_agent`、无 hooks 模式、hooks 先到 transcript 后到。用真实记录做 fixture，放在 `tests/fixtures/` 下现有 subagent fixture 旁边。
- fake agent 新剧本：前台并行 2 个 subagents；后台 subagent 在主回合结束后完成；Codex `spawn_agent`。纳入防脱节测试。
- `docs/compat-checklist.md` 新增 **AJ 节**：左栏等待文字、并行逐个递减、后台完成后变空闲、汇总区内容、点击跳转、结果全文、文件点击打开。每行配 `tests/gui/cases/AJ/<ID>.md`。用真实 CLI 才能验证的行标 `真实 claude` / `真实 codex`。
- `CHANGELOG.md` `[Unreleased]`：Fixed（等待 subagents 时状态不准）、Added（subagent 汇总区、进展、结果与文件）。

## 留给实现者

- 账本放在 registry 的 session 上，还是独立模块由 registry 持有；账本和时间线共用解析代码的方式（抽出公共的关联函数，或时间线直接读账本）。
- 后台 subagent transcript 的增量读取方式：复用现有 tails，注意文件数多时的开销。
- 兜底阈值的具体值和 config 键名。
- 汇总区的具体视觉（沿用现有检查器的样式与主题色）。
