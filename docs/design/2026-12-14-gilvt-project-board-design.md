# 项目看板（Project Board）设计

日期：2026-12-14　状态：设计待批准（第 3 版：全局一块看板 + 线路图视图 + SQLite 存储）
样稿：https://claude.ai/artifact/8W9gAYNUSGTBvWM7fwmZs4（方案 A）

## 1. 为什么要做

一个任务往往由多个 Agent 会话接力完成，一个长任务也会被一个会话拆成多个 change。拆分计划只活在某个会话的上下文里：几次 compact、加上对第一个 change 的反复沟通之后，后面的 change 是什么，用户和 Agent 都忘了，历史也很难找回。现有的 TODO（M3b）只属于单个会话，compact 后就丢失。

gilvt 需要一个**跨会话、跨项目、不被 compact 冲掉**的进展视图：每个项目有哪些任务、每个任务拆成了哪些 change、各自做到哪、正由哪个会话在做、当时定了什么。

## 2. 目标 / 非目标 / 反目标

**目标**
- 全局**一块**看板，里面按项目跟踪所有项目的进展；用户可以直接增删改、拖动。
- Agent 通过 `gilvt board` 命令行把拆分结果写成卡片，开始 / 完成时更新状态；卡片自动关联发起命令的会话。
- 以「线路图」展示：每个任务一条线，每个 change 一个站，还没做的站一直摆在眼前。
- 点站点看详情：正在做它的会话及其实时状态、备注 / 结论、经过、改动文件；能跳回会话、能一键新建 Agent 开始做。
- compact 之后、新会话开始时，Agent 能拿到当前项目的看板摘要。

**非目标（v1）**
- SSH 远端 pane 里的会话使用看板（命令给出明确提示，见 §9）。
- 多人协作、同步到 GitHub Issues / Meego 等外部系统。
- gilvt 自己从会话记录推断卡片。
- 方案 B（项目指挥台）的折叠视图：留作后续。

**反目标（做到了也算失败）**
- 看板被 Agent 刷成几十张琐碎卡片（每个工具调用一张）——卡片粒度是 change，不是 TODO。
- gilvt 向 Agent TUI 写入按键或替 Agent 发消息（沿用 M3a 原则；「新建 Agent 开始做」只通过启动参数传提示，见 §8.3）。
- 看板数据丢失或损坏：并发写丢更新、升级后旧数据读不出、库损坏时静默清空。

## 3. 方案选择（Approaches）

**Agent 如何写看板**（用户选 1）：
1. `gilvt board` 命令行——复用 CLI、`GILVT_SOCKET` IPC 和 `GILVT_PANE_ID`，会话归属准确，Claude / Codex 通用，以后可包一层 MCP。
2. MCP server——更原生，但两种 Agent 各要配置，会话归属要另传。
3. Agent 直接编辑文件——格式易坏、会话关联靠自觉。

**看板的范围**：最初设计是每个仓库一块看板；用户否决（「感觉奇怪」），改为全局一块、项目作为维度。

**展示形式**（用户选 A）：
- **A 线路图**：任务 = 线，change = 站。最直接地解决「忘了后面要做什么」；代价是长线需横向滚动、改状态不如看板列拖动直接。
- B 项目指挥台：每项目一块带进度环的面板，扫一眼看全局，但完整计划要点进去才看到。留作 A 的折叠状态（后续）。
- C 现在 / 接下来 / 以后：跨项目注意力流，但看不出单个任务还差哪几步，且需用户维护全局优先级。

## 4. 数据模型与存储

### 4.1 位置与项目
- 看板数据：`~/Library/Application Support/gilvt/state/board.db`（SQLite，WAL 模式，与其他状态文件同在 `state/`，不进仓库）。
  - *实现偏差*：最初写的是 `gilvt/board.db`；实现放进 `state/`，与 `workspace.json` 等状态文件同目录。
- **项目** = 一个目录：在 git 仓库里时是主工作区根（`git rev-parse --git-common-dir` 的上一级，所有 worktree 归到同一个项目）；不在 git 仓库里时就是 cwd。
- 项目名默认取目录名，可在界面里改名；目录被移走时项目保留，标「目录不存在」。

### 4.2 为什么是 SQLite
最初是单个 Markdown 文件（放在仓库里时可提交、可手改）。改成全局一块看板后这些好处消失，而单文件的代价随历史增长：每次改状态都要整份重写、容错解析复杂、「某会话关联了哪些卡片」「项目进度」等查询都要全量解析。SQLite 提供事务、WAL 并发、按行增量写和索引查询。

**依赖**：`rusqlite`，开启 `bundled` 特性——SQLite 源码编译进 gilvt 的二进制，**用户机器上不需要安装 sqlite**，安装包和自动更新流程不变。代价：二进制约增大 1 MB；首次编译多出约十几秒的 C 编译。不链接 macOS 系统的 `libsqlite3`，避免随系统版本变化。

### 4.3 表结构（schema v1）

| 表 | 列 |
|----|----|
| `meta` | `key`, `value`（含 `schema_version`） |
| `projects` | `id`, `path`（唯一）, `name`, `color`, `order`, `created_at` |
| `cards` | `id`（全局递增，任务与 change 共用）, `project_id`, `parent_id`（change 所属任务；NULL = 任务或未分组）, `kind`（task/change）, `title`, `status`（todo/doing/done/dropped；任务可为 NULL = 由 change 汇总）, `notes`（「要做什么 / 定了什么」）, `order`, `created_at`, `updated_at` |
| `events` | `id`, `card_id`, `at`, `kind`（created/started/done/dropped/reopened/note/moved/renamed）, `text`, `agent`, `session_id` |
| `card_sessions` | `card_id`, `agent`, `session_id`, `role`（created/started/done/manual）, `at`；索引 `(agent, session_id)` |

- 详情面板的「经过」= 该卡片的 `events`；「结论」= 最后一条 done 事件的 `text`，没有则取 `notes`。
- 删除卡片是真删除（连同事件），界面需确认。

### 4.4 并发与迁移
- 打开时设 `journal_mode=WAL`、`busy_timeout=2000`。每个写者（app、连不上 app 的 CLI、另一个 gilvt 实例）每次操作一个事务；不再需要自己的锁文件。
- CLI 能通过 `GILVT_SOCKET` 连上 app 时交给 app 做（为了记录会话归属）；连不上就自己开库直写，不记会话。
- 注入 hook 以只读方式打开（`SQLITE_OPEN_READONLY`），只做一次查询。
- app 通过 `PRAGMA data_version` 轮询（或写后通知）发现其他写者的修改并刷新界面。
- `schema_version` 递增迁移；遇到比自己新的版本时只读打开并在界面提示「看板由更新版本的 gilvt 写入」，不降级写入。
- 数据库打不开 / 损坏时：改名为 `board.db.bad-<时间>`，新建空库，界面提示一次；不静默丢弃。

### 4.5 导出
`gilvt board export [--project <路径或名字>]` 输出人可读的 Markdown（项目 → `## [状态] #id 任务` → `- [状态] #id change`，下挂 `> ` 备注 / 经过与 `@ ` 会话），用于查看全文、备份或提交到某个仓库。v1 不提供导入，不支持手改数据库。

## 5. `gilvt board` 命令行

面向 Agent：输出短、稳定；默认人读格式，`--json` 机器格式。默认作用于**当前项目**（由 cwd 按 §4.1 推出）。

```
gilvt board                      # = list：当前项目未完成的任务和 change
gilvt board list [--all] [--all-projects] [--json]
gilvt board show <id>            # 卡片全文：备注、经过、关联会话
gilvt board add <title> [--under <任务id>] [--task] [--note <text>]
gilvt board add --under <id> -   # 从 stdin 读多行，一行一个 change（拆分时一次写入）
gilvt board start <id>           # → doing，关联当前会话
gilvt board done <id> [--note <text>]
gilvt board drop <id> [--note <text>]
gilvt board note <id> <text>     # 追加备注（带时间戳）
gilvt board next                 # 当前项目最靠前的可开工 change 及其任务上下文
gilvt board export [--project <p>] # 导出 Markdown
```

- `add` 不带 `--under` 时加到当前项目的「未分组」；当前项目不存在时自动创建。
- id 跨项目唯一，`start/done/show` 等可以操作其他项目的卡片。
- `start` / `done` 对任务 id 同样可用：设任务的手动状态并关联会话。
- 会话归属：CLI 把 `GILVT_PANE_ID` 带给 app，app 用该 pane 当前绑定的 Agent 会话（M3a）记到卡片上；没有 Agent 会话时不记。
- 新增 IPC 请求 `Request::Board { pane, cwd, op }`，回应沿用 `Response::Tool { text, is_error }`。
- 出错退出码非 0，消息一行，说清怎么改。

## 6. 让 Agent 记得用：上下文注入

- *实现偏差*：没有注册新的 hook。注入由已有的 `gilvt hook <agent> SessionStart` 命令在转发状态之后打印（`hookSpecificOutput.additionalContext`，见 `crates/gilvt-client/src/hook/board_context.rs`）。下面是原设计：
- 新增一个**同步**的 SessionStart 上下文 hook（与现有 fire-and-forget 状态 hook 分开），在 `startup` / `resume` / `compact` 时输出**当前项目**的看板摘要（进行中 + 待做，最多约 15 行）和一句用法提示，作为 `additionalContext`。当前项目不在看板上或为空时不输出。
- 只读打开数据库、不经 app，<50ms；失败时不输出、返回 0。
- Codex 的 SessionStart 是否支持注入、字段名，以 fixture 为准；不支持则只靠约定。
  - *结论*：codex-cli 0.177.4 的内嵌 schema 支持 SessionStart 的 `hookSpecificOutput.additionalContext`，Codex 也注入（fixture `crates/gilvt-client/tests/fixtures/codex-session-start-output.json`）。
- `gilvt board --help` 末尾附一段可粘贴到 `CLAUDE.md` / `AGENTS.md` 的约定；gilvt 不自动改这些文件。
- *用法提示*：当前目录在 git 仓库里、该项目在看板上没有未完成的事项（空看板或全部完成）时，注入「[gilvt 项目看板 · <项目名>] 这个项目在看板上还没有未完成的事项。」开头的一段用法提示（怎么用 `gilvt board add` 记事项）；非 git 目录什么也不注入。设计见 `docs/design/2026-12-14-gilvt-board-onboarding-hint-design.md`。
- 配置 `[board] inject_context = true`（默认开）。
  - *实现*：这个设置属于 app 的设置（`config.toml`，由 gilvt-app 的 `settings.rs` 解析）；`gilvt hook` 进程不经 app，直接读同一个 `config.toml` 的这一项，两边保持一致。

## 7. 界面：线路图

### 7.1 看板标签页
全局一个看板标签（所有窗口中最多一个；`⌘⇧B` 打开或切过去）。随工作区快照保存与恢复（`workspace.json` 新增一种标签类型，按 P0 的规则升级快照版本并兼容旧版本）。

- 顶部：项目筛选标签（全部 / 各项目，带项目颜色）。默认选中当前聚焦 pane 所在的项目。
- 主区：按项目分段，每个任务一条横线。线名列显示 `#id 任务名`、项目名、`完成数/总数`。
- 站点：实心 = done，发光（脉动，减少动态效果时关闭）= doing，空心淡色 = todo；dropped 默认隐藏，可在筛选里显示。站名下方小字：`#id · 正在做的 Agent`。
- 线超出宽度时横向滚动；有进行中站点的线自动滚到让它可见。
- 「未分组」的 change 作为该项目的一条灰色线。
- 交互：点站点 → 右侧详情（§7.2）；拖动站点调整顺序或拖到别的线（换任务）；右键菜单设状态、改名、删除（删除需确认）；每条线末端「＋」加站；项目段末尾「＋ 新任务」。
- 筛选项末尾有「＋ 添加项目」：打开表单（项目目录预填最近聚焦终端的 cwd 所在的项目根，可改，也可「选择文件夹…」；第一个任务的标题），⏎ 添加成任务线，Esc 取消。目录不存在 / 不是目录 / 相对路径 / 标题为空时表单内报错、不写入。空看板上的按钮同此。成功后筛选切到该项目并选中新任务。DebugState：`board.chips[kind=="add_project"]`、`board.add_project`。
- 每个项目一个颜色（自动分配，可改），任务线在项目色的基础上变化明度。

### 7.2 站点详情面板
顶部永远有：`项目 › #任务 任务名 · 第 i/N 站`、站名、一条缩略线标出当前站位置。其余按状态：

**进行中**
- 「正在做的会话」：每个关联且仍在 pane 中的会话一张卡——会话名、Agent、所在窗口/标签、状态圆点与文字（运行中 · 第 n 轮 · 时长 / 等你批准 / 空闲）、最近一条时间线事件（同 M3b 行格式）、该会话 TODO 进度与当前项。等待中的会话卡黄色描边。按钮：「跳到 pane」「过程检查器」。
- 关联会话已不在 pane 中时显示为一行「已离开 · 打开会话回看」。

**待做**
- 提示前一站是否完成，或「这是这条线上下一个可开工的站」。
- 按钮：「新建 Agent 开始做」（§8.3）、「标为进行中」。

**已完成**
- 「结论」（最后一条 done 备注优先展示）、用时（started → done）、改动文件及增删行（来自关联会话的产物 M4a；没有则不显示）。
- 按钮：「打开会话回看」「重新打开」。

**所有状态**
- 「要做什么 / 定了什么」备注，可就地编辑。
- 「经过」：创建、开始、备注、完成，每条带时间和会话名，会话名可点。

### 7.3 与已有界面的连接
- **左栏**：按项目分组时，组头显示该项目的看板进度「4/9」，点击打开看板并筛选到该项目。
- **检查器「过程」**：当前会话关联了 doing 的卡片时，在状态卡下方显示「看板 #5 board 命令行 · 任务 #3 2/5」，点击打开看板并选中该站。

### 7.3a 布局保存
- *实现偏差*：`workspace.json` 的窗口快照用 serde 默认字段 `board` / `board_active`（与监控官的 `monitor` / `monitor_active` 相同）记看板标签，旧文件照常加载，没有升快照 `VERSION`。只有看板标签的窗口不写进文件（与监控官相同）。

### 7.4 DebugState
新增 `board` 节（字段只增不改，写进 `docs/debug-state.md`）：文件路径、解析错误数、筛选中的项目、每个项目 → 每条线（任务 id、`rect`）→ 每个站（id、title、status、关联会话数、`rect`）、选中站、详情面板 `rect` 及其按钮 `rect`、检查器看板行 `rect`、左栏进度 `rect`。

## 8. 关键行为

### 8.1 「正在做」从哪来
站点 doing 且有关联会话；会话的状态、轮次、最近事件、TODO 全部取自 M3a/M3b 已有的数据，Agent 不需额外上报。

### 8.2 跳转
「跳到 pane」聚焦该 pane 所在窗口与标签；「打开会话回看」走 M3d；均不向 PTY 写入。

### 8.3 新建 Agent 开始做
在该项目目录（git 项目为主工作区根；用户可在「新建 Agent」记住的选择里改用某个 worktree）新开一个 pane，用 `launcher.json` 记住的 Agent 与参数启动，并把一条启动提示作为**命令行参数**传入，例如：

```
继续看板 #6「看板界面」（任务 #3 项目看板）。先运行 `gilvt board show 6` 查看要求，开始时 `gilvt board start 6`，完成后 `gilvt board done 6 --note "结论"`。
```

提示走 Claude / Codex 的初始 prompt 参数，不向 TUI 写按键。站点不会自动变 doing，由 Agent 的 `start` 改变（会话归属因此准确）。

## 9. 边界情况
- SSH 远端 pane：v1 `gilvt board` 提示「远端会话暂不支持看板」并返回非 0；注入 hook 在远端不输出。
- 同一会话 `start` 了多张卡片：允许，各自关联。
- 关联会话已被归档 / 清理：链接保留，点击提示「会话记录已不存在」。
- 项目目录不存在：项目段标灰并提示，卡片仍可查看编辑；「新建 Agent 开始做」禁用。
- 卡片 >500 张：`list --all-projects` 只列未完成的。

## 10. 验收（按 CLAUDE.md）
- `docs/compat-checklist.md` 新增一节（下一个空闲字母），覆盖：CLI 各子命令与跨项目 id、项目识别（worktree 归并、非 git 目录）、会话自动关联、连不上 app 时直写、多写者并发不丢更新、schema 迁移与「更新版本写入」只读、损坏库改名重建、export 输出、SessionStart/compact 注入（只注入当前项目）、线路图渲染与筛选、站点拖动、三种状态的详情面板、跳到 pane、新建 Agent 开始做、左栏进度、检查器看板行、标签页保存恢复。
- 每行一个 `tests/gui/cases/<节>/<ID>.md`；需要真实 CLI 的注入行写 `真实 claude` / `真实 codex`。
- fake agent 新剧本：拆分时 `gilvt board add --under … -`、之后 `start` / `done`；以及「接收初始 prompt 后 start」；纳入防脱节测试。
- `CHANGELOG.md` `[Unreleased]` → Added；HACKING.md 新增「项目看板」一节（含状态文件表新增 `board.db` 及其 `-wal` / `-shm`）。

## 11. 留给实现者的决定
- 存储层的位置（建议新 crate `gilvt-board`，CLI 与 app 共用）。
- 线路图的绘制细节、项目配色算法（遵循现有主题）。
- 线很多时的纵向虚拟化。
