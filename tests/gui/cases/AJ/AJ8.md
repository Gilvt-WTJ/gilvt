# AJ8 Codex：spawn_agent + wait 显示「等待 N 个 subagents」
requires: sandbox
checklist: AJ8
scenarios: [codex-subagents]

`codex-subagents` 用 `spawn_agent` 派出两个 subagent（8 秒、12 秒），再 `wait` 两个。等待时左栏是 `waiting`，个数 2 → 1 → 0，最后回到空闲。Codex 的 rollout 没有 subagent 内部的记录，所以 `steps` 为 0。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/aj8/src && cd -P ~/work/aj8 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/aj8"
type   'codex @scenario:codex-subagents\n'
wait   windows[0].sidebar.rows[?section=="project:aj8"].status == "waiting" && windows[0].sidebar.rows[?section=="project:aj8"].running_subagents == 2 timeout=20s
assert windows[0].sidebar.rows[?section=="project:aj8"].agent == "codex" && windows[0].sidebar.rows[?section=="project:aj8"].line contains "等待 2 个 subagents"
shot   aj8-waiting
wait   windows[0].sidebar.rows[?section=="project:aj8"].running_subagents == 1 timeout=15s
wait   windows[0].sidebar.rows[?section=="project:aj8"].status == "idle" && windows[0].sidebar.rows[?section=="project:aj8"].running_subagents == 0 timeout=20s
assert windows[0].sidebar.rows[?section=="project:aj8"].subagents[?state=="done"] exists count=2
assert windows[0].sidebar.rows[?section=="project:aj8"].subagents[0].steps == 0
```

## judge
- `aj8-waiting`：左栏 Codex 会话行是「● 等待 2 个 subagents」；检查器顶部汇总列出两个运行中的 subagent。
