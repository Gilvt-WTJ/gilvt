# 看板备注送达正在做的 Agent

日期：2026-12-15 · 分支 `feature/project-board`（0.8.0 之后）

## 为什么

用户在看板站详情「要做什么 / 定了什么」里中途补充的要求，正在做这一站的 Agent 收不到：gilvt 不往运行中的 Agent 打字；SessionStart / compact 注入的摘要只有站标题；只有 Agent 自己再跑 `gilvt board show` 才看得到。

## 方案（用户选了两个都做）

1. **下一条消息时自动带上（默认，不打断）**：`UserPromptSubmit` hook 检查这个会话关联的未完成站，备注自它上次看到后有变化，就在本次提示前注入一段上下文。
2. **「告诉正在做的 Agent」按钮（手动，会打断）**：保存备注后，详情面板里对有活会话的站显示按钮，点击把更新文字发进该 Agent 的输入框并回车。

## 设计

### 数据（gilvt-board，schema v2 → v3）

- 新表 `note_seen(agent TEXT, session_id TEXT, card_id INTEGER, notes_hash TEXT, at INTEGER, PRIMARY KEY(agent, session_id, card_id))`。迁移只建表。
- 「看到」的时刻：SessionStart 注入（含 compact/resume）、`gilvt board show <id>` 由该会话执行（hook 环境里知道 agent/session 时）、`board start <id>` 关联会话时、UserPromptSubmit 注入后、按钮发送后——都把当时备注的 hash 记为已见。
- 新查询 `notes_changed_for(agent, session) -> Vec<(CardId, title, notes)>`：该会话关联（card_sessions）且状态 todo/doing 的站，当前备注 hash ≠ 已见 hash（从没记过已见、备注非空也算变化）。

### UserPromptSubmit 注入（gilvt-client hook）

- Claude 与 Codex 都走已注册的 `UserPromptSubmit`。有变化时输出 `{"hookSpecificOutput":{"hookEventName":"UserPromptSubmit","additionalContext":…}}`（Codex 按其 hook 输出格式，以 fixture 为准；不支持则跳过并在验收里注明）。
- 文本：
  ```
  [gilvt 项目看板] 用户更新了你正在做的站的备注：
  #14 <站标题>
    <备注全文，逐行缩进>
  ```
  多站依次列出；总长上限 600 字符，超出截断并提示 `gilvt board show <id>` 看全文。注入后记为已见。
- 永不创建 board.db；只读失败（库不存在、版本更新）时静默。

### SessionStart / compact 摘要

`summary()` 里进行中（doing）的站，标题下追加备注（最多 5 行，每行截 120 字），并对该会话记已见（会话已知时）。

### 「告诉正在做的 Agent」按钮（gilvt-app）

- 详情面板「要做什么 / 定了什么」分区：站有活会话（`detail.live` 非空）且备注自该会话上次看到后有变化时，显示按钮「告诉正在做的 Agent」（多个会话时每个会话卡片上一个「发送备注」）。
- 点击：把与 hook 注入相同的文字作为一条用户消息发到该会话的 pane（复用现有向 pane 发送文字并回车的路径；Agent 正在运行工具时也照发，由 Agent CLI 自己排队），然后记已见。发送前不弹确认（按钮文字已说明）。
- 没有活会话、只读看板、远程会话（不支持写入时）不显示。

## 非目标

不自动打断 Agent；不推送备注以外的字段（标题、状态变化）。

暂缓：`gilvt board show <id>` 还不记已见（命令行不知道调用它的会话），留待以后。

## 验收

- DebugState 只增：`detail.notes_pending`（布尔：有活会话未看到当前备注）、`detail.buttons.tell_agent`（rect 或 null）。
- fake agent：Claude 与 Codex 剧本里 UserPromptSubmit 回显注入的 additionalContext（屏幕上可断言）。
- 用例 AK36（中途改备注 → 下一条消息时注入一次、再发不重复）、AK37（按钮发送 → 会话屏幕出现更新文字、按钮消失）、AK38（compact 后摘要含进行中站备注）。
- CHANGELOG `[Unreleased]` Added 两条。
