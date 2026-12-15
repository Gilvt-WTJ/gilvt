# 看板：用法提示 + 看板上添加项目 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** git 仓库里没有未完成卡片时，SessionStart 也注入看板用法提示；看板界面上能「＋ 添加项目」并建第一个任务。

**Architecture:** 提示文案在 `gilvt-board`（与 `summary` / `HINTS` 同处），判定在 `gilvt-client` 的 `board_context.rs`。添加项目是 `BoardUi` 上的一个行内表单，提交走现有的 `Op::Add`；目录规整（git）在后台线程。

**Tech Stack:** Rust, gpui 0.2.2, rusqlite（已有）。

**Spec:** `docs/design/2026-12-14-gilvt-board-onboarding-hint-design.md`（上级：`docs/design/2026-12-14-gilvt-project-board-design.md`）

## Global Constraints

- 提示文案逐字照 spec「提示文案」一节；项目名 = 项目目录最后一段。
- 注入只读、尽力而为：任何错误都不输出；绝不创建 `board.db` 或其父目录。
- 不在 git 仓库里（`git rev-parse --git-common-dir` 失败）→ 不输出提示。`inject_context = false`、remote、非 claude/codex、`source` 不是 startup/resume/compact → 不输出（不变）。
- 有未完成卡片 → 输出与现在完全相同（摘要），不是提示。
- 渲染路径上不跑 git / 不做阻塞 IO（参考 `crates/gilvt-app/src/board/progress.rs` 的后台缓存做法）。
- DebugState 字段只增不改；新字段写进 `docs/debug-state.md`。
- 用户可见字符串走 `crate::i18n::text(中文, English)`。
- gilvt-remote 不得引入 rusqlite（`cargo tree -p gilvt-remote | grep -c rusqlite` 为 0）。
- CHANGELOG `[Unreleased]` 一条（Added）。

## Review Focus

- 没有 `board.db` 的新 git 仓库：输出提示，且磁盘上没有新建任何文件。
- 项目卡片全部 done/dropped：输出提示，而不是空摘要或什么都没有。
- 表单里的目录是相对路径、带 `~`、或末尾有 `/`：`~` 展开、按 `resolve_project_dir` 规整后落到同一个项目，不产生重复项目。
- 预填目录时当前 pane 没有 cwd（刚开的 pane、Monitor 标签）：输入框为空，不 panic。
- 只读看板（newer 版本写的）：按钮不可用，点击给出现有的只读提示，不写入。

---

### Task 1: SessionStart 用法提示

**Files:**
- Modify: `crates/gilvt-board/src/project.rs`（公开 git 判定）
- Modify: `crates/gilvt-board/src/render.rs`（提示文案）、`crates/gilvt-board/src/lib.rs`（导出）
- Modify: `crates/gilvt-client/src/hook/board_context.rs`
- Test: 同文件 `#[cfg(test)]`

**Interfaces:**
- Produces: `gilvt_board::project_of(cwd: &Path) -> (PathBuf, bool)`（规整后的项目目录，是否来自 git；`resolve_project_dir` 改为调用它并取 `.0`）；`gilvt_board::onboarding_hint(project: &Path) -> String`。

- [ ] **Step 1: 写失败的测试**（`board_context.rs` tests；git 仓库用 `git init` 建在 tempdir 里）
  - `hint_in_git_repo_without_db`：无 db 的 git 仓库 → 输出一行 JSON，`additionalContext` 以 `"[gilvt 项目看板 · <目录名>] 这个项目在看板上还没有未完成的事项。"` 开头，包含 `gilvt board add --task`；db 文件及其父目录都不存在。
  - `hint_when_project_off_board_or_all_done`：db 存在但项目不在板上 → 提示；项目卡片全部 `done` → 提示。
  - `summary_not_hint_when_open_cards`：有未完成卡片 → 以 `"[gilvt 项目看板 · "` 开头且**不含**「还没有未完成的事项」。
  - `no_hint_outside_git`：非 git 目录、无 db → `None`；非 git 目录、项目不在板上 → `None`。
  - 现有 `hook_without_board_prints_nothing_and_creates_nothing` 按新行为调整：fixture 目录不是 git 仓库，所以「无 db」「不在板上」两条断言保持 `None`；newer 版本 → 仍 `None`；垃圾文件 → 非 git 时 `None`（git 仓库里垃圾 db 也 `None`，单独断言）。
  - `summary_is_fast` 增加一条：git 仓库无 db 的提示路径，同样的界限。
- [ ] **Step 2: 运行确认失败** `cargo test -p gilvt-client board_context` → 新测试 FAIL。
- [ ] **Step 3: 实现**：`context_output` 顺序：前置条件 → 解析 `(project, is_git)` → 打开 db（`Ok(Some)`：newer → None；有摘要 → 摘要）→ 其余情况（无 db / 不在板 / 全部完成）：`is_git` 才输出 `onboarding_hint(&project)`；db 打开出错（垃圾文件）→ None。只跑一次 git。
- [ ] **Step 4: 运行通过** `cargo test -p gilvt-client board_context && cargo test -p gilvt-board` → PASS。
- [ ] **Step 5: 提交** `feat(board): usage hint at SessionStart for git projects with nothing open`

### Task 2: 看板上「＋ 添加项目」

**Files:**
- Modify: `crates/gilvt-app/src/board/mod.rs`（`BoardUi.add_project: Option<AddProjectForm>`）
- Modify: `crates/gilvt-app/src/board/view.rs`（chip 与空看板按钮、表单渲染）
- Modify: `crates/gilvt-app/src/workspace/board.rs`（打开 / 提交 / 取消 / 选择文件夹）
- Modify: `crates/gilvt-app/src/debug_state/{mod.rs,map.rs,tests.rs}`、`docs/debug-state.md`
- Test: `crates/gilvt-app/src/board/` 现有测试模块

**Interfaces:**
- Consumes: `gilvt_board::project_of`（Task 1）、`Op::Add { project_dir, title, parent: None, task: true, note: None }`。
- Produces: `AddProjectForm { dir: String, title: String, error: Option<String> }`；`fn validate_add_project(dir: &str, title: &str, home: &Path) -> Result<(PathBuf, String), String>`（纯函数：trim、`~` 展开、相对路径拒绝、不存在 / 不是目录报错、标题为空报错）；Workspace 方法 `board_open_add_project`、`board_submit_add_project`、`board_cancel_add_project`、`board_pick_folder`。DebugState：`windows[].board.chips[]` 新增 `kind == "add_project"`；`windows[].board.add_project`：`null` 或 `{dir, title, error, rect_dir, rect_title, rect_pick}`（rect 为 `[x,y,w,h]` 或 null）。

- [ ] **Step 1: 写失败的测试**
  - `validate_add_project`：`"~/x"` 展开到 home；`"  /tmp  "` trim；`"rel/dir"` → Err；不存在 → Err（文案含「不存在」/ "does not exist"）；文件不是目录 → Err；空标题 → Err；正常 → Ok((canonical 路径, 标题))。
  - DebugState 序列化测试（`debug_state/tests.rs`）：chip `add_project` 与 `add_project` 对象的 JSON 形状。
- [ ] **Step 2: 运行确认失败** `cargo test -p gilvt-app board` → FAIL。
- [ ] **Step 3: 实现**
  - chip：筛选条末尾「＋ 添加项目 / ＋ Add Project」，`RectId` 新增一项；空看板说明下同一按钮。只读看板 → 走 `board_writable` 的现有提示。
  - 打开：预填 = 当前窗口最近聚焦的终端 pane 的 cwd（没有就空）；规整成项目根放后台线程（`cx.background_spawn` 里 `project_of`），完成后若用户还没改过输入框才回填。
  - 表单：两个单行输入（沿用看板现有的行内编辑输入组件），「选择文件夹…」用 `cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, .. })`，选中后填入 dir。⏎ 提交、Esc 取消。
  - 提交：`validate_add_project` → Err 显示在表单里；Ok → 后台 `project_of` 规整 → `Op::Add { task: true }`；成功后关表单、`filter` 设为该项目、`selected` 设为新任务。
- [ ] **Step 4: 运行通过** `cargo test -p gilvt-app` → PASS；`cargo clippy -p gilvt-app` 无新警告。
- [ ] **Step 5: 提交** `feat(board): add a project from the board`

### Task 3: 验收用例与文档

**Files:**
- Modify: `docs/compat-checklist.md`（AK 节追加 AK22–AK24）
- Create: `tests/gui/cases/AK/AK22.md`、`AK23.md`、`AK24.md`
- Modify: `docs/debug-state.md`（若 Task 2 未写全）、`CHANGELOG.md`、`docs/design/2026-12-14-gilvt-project-board-design.md` §6、`HACKING.md`（若有看板一节）

- [ ] **Step 1: 清单三行**
  - AK22：git 仓库里没有卡片，fake claude 启动显示用法提示；非 git 目录不显示。
  - AK23：点「＋ 添加项目」，目录预填为当前仓库，输入任务标题 ⏎ → 项目区块与任务线出现，`gilvt board list` 可见。文件夹选择框只在 judge 里手动看（系统对话框）。
  - AK24：目录不存在 → 表单报错，看板与 `gilvt board list` 都没有新项目。
- [ ] **Step 2: 用例文件**（格式见 `tests/gui/README.md`，参照 `AK/AK1.md` 与使用 fake agent 显示 SessionStart 上下文的现有 AK 用例；坐标一律 `rect(…)`；新仓库用 `git init`）。
- [ ] **Step 3: CHANGELOG `[Unreleased]` Added 一条；上级设计 §6 写回新行为。**
- [ ] **Step 4: 运行** `tests/gui/selftest.sh` → `0 failed`；`cargo test --workspace` → PASS；`cargo tree -p gilvt-remote | grep -c rusqlite` → 0。
- [ ] **Step 5: 提交** `test(gui): AK22-AK24 board onboarding cases`
