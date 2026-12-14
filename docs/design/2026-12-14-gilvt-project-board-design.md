# 项目看板（Project Board）设计

日期：2026-12-14　状态：设计待批准（已过实现者检查；§4.3、§4.4、§7.1 中标注的为设计者自定）

## 1. 为什么要做

一个任务往往由多个 Agent 会话接力完成，一个长任务也会被一个会话拆成多个 change。拆分计划只活在某个会话的上下文里：几次 compact、加上对第一个 change 的反复沟通之后，后面的 change 是什么，用户和 Agent 都忘了，历史也很难找回。现有的 TODO（M3b）只属于单个会话，compact 后就丢失。

gilvt 需要一个**跨会话、不被 compact 冲掉**的项目进展视图：任务拆成了哪些 change、各自做到哪、由哪个会话做的、当时定了什么。

## 2. 目标 / 非目标 / 反目标

**目标**
- 每个项目（git 仓库）一块看板，有自己的界面空间；用户可以直接增删改、拖动卡片。
- Agent 通过 `gilvt board` 命令行把拆分结果写成卡片，开始 / 完成时更新状态；卡片自动关联发起命令的会话。
- 卡片能跳回关联会话（pane 或历史会话回看），找回当时的讨论。
- compact 之后、新会话开始时，Agent 能拿到看板摘要，知道「接下来要做什么」。

**非目标（v1）**
- SSH 远端 pane 里的会话使用看板（命令给出明确提示，见 §8）。
- 多人协作、同步到 GitHub Issues / Meego 等外部系统。
- gilvt 自己从会话记录推断卡片。

**反目标（做到了也算失败）**
- 看板被 Agent 刷成几十张琐碎卡片（每个工具调用一张）——卡片粒度是 change，不是 TODO。
- gilvt 向 Agent TUI 写入按键或替 Agent 发消息（沿用 M3a 原则）。
- 看板文件格式脆弱，用户手改一下就坏、或 Agent 直接编辑文件把它写坏。

## 3. 方案选择（Approaches）

讨论过三种「Agent 如何写看板」：

1. **`gilvt board` 命令行**（**选定**）：复用现有 CLI、`GILVT_SOCKET` IPC 和 `GILVT_PANE_ID`，会话归属准确；Claude / Codex 通用；以后可在外面包一层 MCP。代价：Agent 把它当普通 shell 命令，需要约定 + 上下文注入来让它「记得用」。
2. **MCP server**：工具更原生，但 Claude / Codex 各要配置，会话归属要另外传。
3. **Agent 直接编辑文件**：最简单，但格式易坏、会话关联靠 Agent 自觉。

看板的主人是用户（手动看板，方案 C），Agent 只是帮手：用户选择「看板 + Agent 工具」，工具形式选命令行。

## 4. 数据模型与存储

### 4.1 项目与位置
- 项目 = git 仓库。所有 worktree 共用一块看板：位置是 `git rev-parse --git-common-dir` 的上一级（主工作区根）下的 `.gilvt/board.md`。不在 git 仓库里时，命令报错「不在 git 仓库中」，界面不提供看板。
- 文件在仓库里，是否提交由用户决定（gilvt 不改 `.gitignore`）。

### 4.2 卡片
两层：**任务**（Task）下挂若干 **change**；也允许不属于任何任务的独立 change。

| 字段 | 说明 |
|------|------|
| `id` | 项目内递增短号 `#12`，任务和 change 共用编号空间 |
| `title` | 一行 |
| `status` | `todo` / `doing` / `done` / `dropped` |
| `parent` | 所属任务 id（仅 change） |
| `notes` | 自由文本：要做什么、定了什么、为什么 |
| `sessions` | 关联会话列表：`agent`（claude/codex）+ 会话 ID + 关联方式（created / started / done / manual）+ 时间 |
| `order` | 同一列内的顺序（拖动改变） |
| `updated` | 最后修改时间 |

任务的状态由其 change 汇总显示（N/M 完成），也可手动设为 done / dropped。

### 4.3 文件格式（v1 语法，定稿）
人可读的 Markdown，gilvt 是规范写入者（每次整文件按规范格式重写），同时容忍用户手改：

```markdown
<!-- gilvt board v1 — 由 gilvt 维护，可以手改，保持每行格式即可 -->
# 看板

## [~] #3 项目看板
  > 任务自己的备注
  @ claude 9f2c1a7e-…(完整 ID) created 2026-12-14T10:02

- [x] #4 数据模型与 board.md 读写
  > 2026-12-14 11:40 done: 选了单文件 Markdown
  @ claude 9f2c1a7e-… started 2026-12-14T10:05
  @ claude 9f2c1a7e-… done 2026-12-14T11:40
- [~] #5 gilvt board 命令行
- [ ] #6 看板界面
- [-] #7 MCP 包装

## 未分组
- [ ] #9 修 drop 提示
```

规则：
- `## [状态] #id 标题` 是任务；任务的状态标记可省略（省略 = 由 change 汇总）。`## 未分组` 是保留标题，下面是独立 change，始终写在最后。
- `- [状态] #id 标题` 是 change，属于它上方最近的任务。状态标记：`[ ]` todo、`[~]` doing、`[x]` done、`[-]` dropped。
- 卡片下缩进两格的行：`> ` 开头是备注（多行各自一行；状态变更历史作为带时间戳的备注行追加）；`@ ` 开头是会话关联：`@ <agent> <完整会话 ID> <created|started|done|manual> <本地 ISO 时间>`。
- `order` 就是行的先后；`updated` 不写入文件（界面取最后一条 `@`/备注时间）。
- 下一个 id = 文件中最大 id + 1。
- 无法识别的行保留在原位（挂在上方最近的卡片后），界面顶部提示「第 N 行无法识别」，写回时原样保留。
- 文件头注释里的 `v1` 是格式版本；以后改格式要升级并兼容读取 v1。

### 4.4 并发
- 写者可能有多个（app、连不上 app 的 CLI、另一个 gilvt 实例），所以**每个写者**——包括 app——写入时都持有 `.gilvt/board.lock`（flock），在锁内重新读文件、应用这一次操作、写临时文件后原子 rename。操作是「对某个 id 的增量」（设状态、追加备注、插入卡片），不是整份覆盖，所以不会丢掉别人刚写的内容。
- CLI 能通过 `GILVT_SOCKET` 连上 app 时交给 app 做（为了记录会话归属）；连不上（不在 gilvt 中、socket 失效）就自己加锁直写，不记会话。不另找 app。
- 看板界面没有「未保存」状态：每次编辑立即作为一次增量写入。
- app 监听文件变化（用户手改、git checkout、其他写者）并重新加载；自己写入引起的事件忽略。

## 5. `gilvt board` 命令行

面向 Agent 设计：输出短、稳定、可解析；默认人读格式，`--json` 机器格式。

```
gilvt board                      # = list：未完成的任务和 change，带 id 与状态
gilvt board list [--all] [--json]
gilvt board show <id>            # 卡片全文：notes、关联会话
gilvt board add <title> [--under <任务id>] [--task] [--note <text>]
gilvt board add --under <id> -   # 从 stdin 读多行，一行一个 change（拆分时一次写入）
gilvt board start <id>           # → doing，关联当前会话
gilvt board done <id> [--note <text>]
gilvt board drop <id> [--note <text>]
gilvt board note <id> <text>     # 追加备注（带时间戳）
gilvt board next                 # 最靠前的 todo change 及其任务上下文
```

- 会话归属：在 gilvt pane 内运行时，CLI 把 `GILVT_PANE_ID` 带给 app，app 用该 pane 当前绑定的 Agent 会话（M3a 已知）记到卡片的 `sessions`；没有 Agent 会话时不记。app 未运行或不在 gilvt 中时照常读写文件，不记会话。
- 项目由 CLI 的 cwd 决定（§4.1）。
- 新增 IPC 请求 `Request::Board { pane, cwd, op }`，回应沿用 `Response::Tool { text, is_error }` 风格。
- 出错退出码非 0，消息一行，说清怎么改（如「#9 不存在；`gilvt board list --all` 查看全部」）。

## 6. 让 Agent 记得用：上下文注入

- **SessionStart 注入**：gilvt 已为 Claude / Codex 注入 hooks。新增一个**同步**的 SessionStart 上下文 hook（与现有 fire-and-forget 的状态 hook 分开），在 `startup` / `resume` / `compact`（Claude 的 `source`）时输出该项目看板的简短摘要（进行中 + 未开始的 change，最多 ~15 行）和一句用法提示，作为 `additionalContext`。看板为空或不在仓库里时不输出。compact 之后这一条正好把「后面要做什么」补回上下文。
- 该 hook 必须快（只读文件、不经 app，<50ms），失败时不输出、返回 0。
- Codex 的 SessionStart 是否支持注入上下文、字段名是什么，以 fixture 为准；不支持则 Codex 只靠约定。
- **约定片段**：`gilvt board --help` 末尾附一段可粘贴到 `CLAUDE.md` / `AGENTS.md` 的说明（「拆分多步任务时用 `gilvt board add --under` 记录每个 change；开始某个 change 先 `start`，做完 `done --note` 写下结论」）。gilvt 不自动改用户的 CLAUDE.md。
- 配置 `[board] inject_context = true`（默认开）可关闭注入。

## 7. 界面

### 7.1 看板标签页
看板是一种新的标签页（与终端、预览并列），每个项目最多一个：

```
┌ 看板 · gilvt ───────────────────────────────────────────────┐
│ 待做 (3)          │ 进行中 (1)          │ 完成 (5)   ▸已放弃 │
│───────────────────┼─────────────────────┼────────────────────│
│ ▾ #3 项目看板 2/5 │ ▾ #3 项目看板       │ ▾ #3 项目看板      │
│  #6 看板界面      │  #5 board 命令行    │  #4 数据模型  ✓    │
│  #7 MCP 包装      │   ● claude · 运行中 │                    │
│ ▾ (未分组)        │                     │                    │
│  #9 修 drop 提示  │                     │                    │
│ ＋ 新卡片          │                     │                    │
└──────────────────────────────────────────────────────────────┘
```

- 三列（待做 / 进行中 / 完成），已放弃折叠在右上角；列内按任务分组，组头显示进度 N/M。
- **任务不是列里的卡片，只是组头**：组头出现在它有 change 的每一列里；还没有 change 的任务显示在「待做」列。任务手动设为 done / dropped 后，整组（连同未完成的 change）只显示在「完成」/「已放弃」里，组头标明「手动完成」。任务组头可以上下拖动改变任务顺序，不能拖到别的列；改任务状态用右键菜单。
- CLI 的 `start` / `done` 对任务 id 同样可用：设任务的手动状态并关联会话。
- 拖动 change 改状态或顺序；拖到另一个任务组下改 parent。
- 卡片上显示关联会话的 Agent 状态圆点（复用 M3a 的颜色）。
- 点卡片 → 右侧详情面板：标题、备注（可编辑）、关联会话列表（每个可点：会话在某个 pane 里则聚焦该 pane；否则打开 M3d 的会话回看）、状态变更历史。
- 「＋ 新卡片」、双击标题改名、右键菜单（设状态、移到任务下、关联当前会话、删除）。删除需要确认。
- 每个项目在所有窗口中最多一个看板标签：`⌘⇧B` 时若已在某个窗口打开，则切到那个窗口和标签。看板标签随工作区快照保存与恢复（`workspace.json` 新增一种标签类型，按 P0 的规则升级快照版本并兼容读取旧版本）。
- 打开方式：`⌘⇧B`（打开 / 切到当前 pane 所在项目的看板）；左栏项目组头上的看板图标；菜单「视图 → 项目看板」。

### 7.2 与已有界面的连接
- **左栏**：按项目分组时，组头显示看板进度「2/5」。
- **检查器「过程」**：当前会话关联了 doing 的卡片时，在状态卡下方显示一行「看板 #5 board 命令行 · 任务 #3 2/5」，点击打开看板并选中该卡片。

### 7.3 DebugState
新增 `board` 节（字段只增不改，写进 `docs/debug-state.md`）：打开的看板（项目根、文件路径、解析错误数）、每列卡片（id、title、status、parent、sessions 数、`rect`）、选中卡片、详情面板 `rect`、检查器看板行 `rect`。

## 8. 边界情况
- SSH 远端 pane：v1 的 `gilvt board` 在远端运行时提示「远端会话暂不支持看板」并返回非 0；注入 hook 在远端不输出。
- 仓库被删除 / 移动：已打开的看板标签显示「看板文件不可用」。
- 同一会话 `start` 了多张卡片：允许，各自关联。
- 关联会话已被归档 / 清理（M3d）：链接仍显示，点击提示「会话记录已不存在」。
- 文件很大：v1 不做分页；>500 张卡片时 `list` 只列未完成的。

## 9. 验收（按 CLAUDE.md）
- `docs/compat-checklist.md` 新增一节（下一个空闲字母），覆盖：CLI 各子命令、会话自动关联、app 未运行时 CLI 直写、手改文件后重载、无法识别行保留、SessionStart/compact 注入、看板标签各交互、左栏进度、检查器看板行。
- 每行一个 `tests/gui/cases/<节>/<ID>.md`；需要真实 CLI 的注入行写 `真实 claude` / `真实 codex`。
- fake agent 新剧本：拆分时调用 `gilvt board add --under … -`、之后 `start` / `done`；纳入防脱节测试。
- `CHANGELOG.md` `[Unreleased]` → Added。HACKING.md 新增「项目看板」一节。

## 10. 留给实现者的决定
- 解析器 / 序列化器放在哪个 crate（建议新 crate `gilvt-board`，CLI 与 app 共用）。
- 看板标签页的具体视觉与拖动实现细节（遵循现有主题）。
- 状态变更历史存在 board.md 内还是 app state（建议 notes 里追加时间戳行，保持单文件）。
