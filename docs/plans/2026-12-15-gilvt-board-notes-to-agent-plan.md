# 看板备注送达 Agent Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development. Steps use checkbox (`- [ ]`) syntax.

**Goal:** 中途修改的站备注在下一条用户消息时自动注入给关联会话，并提供「告诉正在做的 Agent」按钮立即发送。

**Architecture:** `gilvt-board` schema v3 加 `note_seen` 表与 `notes_changed_for` 查询；`gilvt-client` 的 UserPromptSubmit / SessionStart hook 注入并记已见；`gilvt-app` 详情面板加按钮，复用向 pane 发送文字的路径。

**Spec:** `docs/design/2026-12-15-gilvt-board-notes-to-agent-design.md`

## Global Constraints

- 注入文本格式与 2000 字符上限照 spec；摘要里每站备注最多 5 行、每行 120 字（按字符截，CJK 安全）。
- hook 永不创建 board.db；任何错误静默，不影响 Agent。
- schema 2 → 3 只建表；v2 库自动迁移；更新版本的库只读。
- DebugState 只增；CHANGELOG `[Unreleased]` 同提交；文字走 i18n；不 `cargo fmt --all`。
- Codex hook 输出格式以 `crates/gilvt-fake-agent` 与 fixture 为准。

## Review Focus

- 同一变更只注入一次（注入后记已见），再发消息不重复。
- 会话没关联任何站、站已完成/放弃：不注入。
- 备注被清空：不注入（hash 变化但内容为空时只记已见）。
- 多个会话做同一站：各自独立记已见。
- 按钮在 Agent 正在运行工具时发送：文字进入输入框排队，不丢。

---

### Task 1: 数据层与 hook 注入

**Files:** `crates/gilvt-board/src/{db.rs,query.rs,ops.rs,render.rs}` + tests；`crates/gilvt-client/src/hook/{board_context.rs,claude.rs,codex.rs}` + tests；CLI `board show` 记已见（会话已知时）；fake agent 剧本回显 additionalContext；CHANGELOG。

**Produces:** `Board::mark_notes_seen(agent, session, card_ids)`、`Board::notes_changed_for(agent, session) -> Vec<NoteUpdate{id,title,notes}>`、`render::notes_update_text(&[NoteUpdate]) -> String`、`render::summary` 带 doing 站备注。

- [ ] 失败测试：`migrates_v2_to_v3`、`changed_notes_reported_once`、`empty_notes_not_reported`、`done_station_not_reported`、`per_session_independent`、`update_text_truncates_at_2000_chars_cjk_safe`、hook：UserPromptSubmit 有变化时输出 additionalContext（Claude 与 Codex 格式）、无变化时无输出、库不存在时无输出且不建库；summary 含 doing 站备注（≤5 行）。
- [ ] 实现 → `cargo test -p gilvt-board -p gilvt-client -p gilvt-cli -p gilvt-fake-agent --features gilvt-client/board` 通过 → 提交（CHANGELOG Added：中途更新的备注在下一条消息时自动告诉 Agent）。

### Task 2: 「告诉正在做的 Agent」按钮

**Files:** `crates/gilvt-app/src/board/{detail_view.rs,detail_model.rs}`、`workspace/board.rs`、`debug_state/`、`docs/debug-state.md`、CHANGELOG。

- [ ] 详情模型：`notes_pending` = 站有活会话且其中任一会话未看到当前备注（用 Task 1 的查询）。
- [ ] 按钮：照 spec；点击 → 用现有向 pane 发送文字并提交的函数（grep 现有「把文字送进 pane 并回车」的实现，如粘贴 / 听写 / 重试提示词）发送 `notes_update_text`，再 `mark_notes_seen`。
- [ ] 单元测试：`notes_pending` 的真值表；DebugState 字段。
- [ ] `cargo test -p gilvt-app --features gilvt-client/board board debug_state` 通过 → 提交（CHANGELOG Added：详情面板「告诉正在做的 Agent」）。

### Task 3: 验收用例

**Files:** `docs/compat-checklist.md`（AK36–AK38）、`tests/gui/cases/AK/AK36.md`…`AK38.md`。

- [ ] 用 fake agent（不是真实 CLI）写三个用例，照 spec；CLI 检查在沙盒终端标签里打字执行（不用 `sh` 步）。
- [ ] `tests/gui/selftest.sh` 单轮通过 → 提交。
