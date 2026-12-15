# 看板：未上板项目的用法提示 + 看板上添加项目（短设计）

日期：2026-12-14 · 分支：feature/project-board · 上级设计：`2026-12-14-gilvt-project-board-design.md` §6

## 为什么

SessionStart 注入目前只在「项目已有未完成卡片」时输出（摘要 + 三行用法）。新项目、或卡片已全部完成的项目什么也不注入，Agent 不知道有看板，拆任务时不会把计划记上去；而 compact 后忘掉后续 change 正发生在这一步。目标：不写 CLAUDE.md / AGENTS.md，Agent 也会在拆任务时用看板。

## 目标 / 非目标

- 目标：git 仓库里启动的 claude / codex 会话（startup / resume / compact），项目没有未完成卡片时，注入一段简短用法提示。
- 目标：在看板界面上就能把一个新仓库加进来并建第一个任务，不必先去命令行。
- 非目标：自动从 TodoWrite / update_plan 同步；会话结束时提示标记完成；按项目开关。
- 反目标：在非 git 目录（`~`、下载目录）里出现提示；为此创建 `board.db`；拖慢会话启动。

## 方案（用户已选：1）

| 方案 | 取舍 |
|---|---|
| **1. 所有 git 仓库都注入（选定）** | 零配置；每个会话约 80 token；不想用看板的仓库里 Agent 偶尔会建卡片 |
| 2. 到处都注入 | 最简单；主目录里随手提问也带上，噪音最大 |
| 3. 按项目开启（`gilvt board init` / 看板上「启用」） | 最干净；新项目仍需手动一步 |

## 行为

`context_output` 的判定顺序（已有的条件不变）：

1. `inject_context = false`、ssh 远端、非 claude / codex、`source` 不是 startup / resume / compact → 不输出（不变）。
2. 看板文件可读，且项目有未完成卡片 → 现有摘要 + 三行用法（不变）。
3. 看板是更新版本写的（只读）→ 不输出（不变）。
4. **新增**：否则（没有 `board.db`、项目不在板上、或卡片全部完成），cwd 在 git 仓库里 → 输出用法提示。不在 git 仓库里 → 不输出。
5. 任何错误 → 不输出；绝不创建 `board.db`。

git 判定复用 `gilvt-board` 的 `git rev-parse --git-common-dir`（公开为 `is_git_project(cwd) -> bool`，或让 `resolve_project_dir` 同时返回是否来自 git）；只跑一次 git。

## 提示文案

```
[gilvt 项目看板 · <项目名>] 这个项目在看板上还没有未完成的事项。
拆分多步任务时，用 `gilvt board add --task "<任务>"` 建任务，再用 `gilvt board add --under <任务id> -`（标准输入一行一个）记下每个 change；
开始前 `gilvt board start <id>`，做完 `gilvt board done <id> --note "结论"`。单步的小改动不用记。
```

项目名 = 项目目录的最后一段（与摘要标题一致）。文案放在 `gilvt-board/src/render.rs`，和 `HINTS` 同处。

## 看板上添加项目（用户追加）

现状：「＋ 新任务」和线末「＋」只出现在已有卡片的项目下；新仓库在看板上没有入口，空看板只有一行说明。

- 入口：筛选条（「全部项目」那一行）末尾的「＋ 添加项目」；空看板的说明下面也放同一个按钮。
- 点击后在看板顶部展开一个行内表单，两个输入框：
  - **项目目录**：预填当前窗口最近聚焦的终端 pane 的 cwd 所在项目（git 根，没有就是 cwd）；可以改写；旁边「选择文件夹…」打开系统文件夹选择框（`cx.prompt_for_paths`，只选目录），选中后填回输入框。
  - **第一个任务**：任务标题（看板上的一条线）。
- ⏎ 提交：目录按 `resolve_project_dir` 规整（后台线程里跑 git，不阻塞渲染），再 `Op::Add { task: true }`；Esc 取消，什么都不写。
- 校验：目录不存在 / 不是目录 → 表单里红字提示，不提交；标题为空 → 不提交。
- 项目已在看板上：照常在该项目下添加这个任务，然后筛选到这个项目、选中新任务。
- 提交后：清掉筛选或筛选到新项目，新项目区块出现，新任务的线上带「＋」可继续加 change。
- 只读看板（更新版本写的）：按钮不可用，和其它编辑入口一样提示。
- DebugState（只增）：`windows[].board.chips[kind=="add_project"]`（含 rect）、`windows[].board.add_project`（`null` 或 `{dir, title, error, rect_dir, rect_title, rect_pick}`）。写进 `docs/debug-state.md`。
- 验收：AK23「在看板上添加项目」：沙盒里一个新 git 仓库，点「＋ 添加项目」，目录已预填为该仓库，输入任务标题 ⏎，项目区块和任务线出现、`gilvt board list` 能看到。文件夹选择框是系统对话框，只在 judge 里手动看一眼（`手动（系统对话框）` 写在用例说明里，主流程走预填路径，可自动化）。AK24：目录不存在时提示、不写入。

## 验收

- 单元测试（`board_context.rs`）：无 db 的 git 仓库输出提示且不创建 db；项目不在板上 / 卡片全部完成 → 提示；有未完成卡片 → 摘要（不是提示）；非 git 目录 → 不输出；`inject_context = false` / remote / clear → 不输出；输出是一行 JSON。
- `docs/compat-checklist.md` AK 节追加 AK22：git 仓库里没有卡片时，fake claude 启动显示用法提示；`tests/gui/cases/AK/AK22.md`（fake agent 已能显示 SessionStart 上下文）。
- CHANGELOG `[Unreleased]` 补一句。上级设计 §6 写回这条行为。

## 留给实现者

- 提示与摘要的长度测试；`summary_is_fast` 同样覆盖提示路径（多一次 git 调用，界限不变）。
