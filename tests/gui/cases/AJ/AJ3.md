# AJ3 主 agent 干活时状态后面附「· N 个 subagents」
requires: sandbox
checklist: AJ3
scenarios: [subagents-background]

`subagents-background` 派出后台 subagent 之后、主回合结束之前，主 agent 还在干活（思考中 / 执行中），左栏第二行在状态后面附「 · 1 个 subagents」，`status` 不是 `waiting`。剧本派出后先思考 3 秒再回复，这段时间用 `wait` 断言。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/aj3 && cd -P ~/work/aj3 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/aj3"
type   'claude @scenario:subagents-background\n'
wait   windows[0].sidebar.rows[?section=="project:aj3"].status == "thinking" && windows[0].sidebar.rows[?section=="project:aj3"].line contains "思考中 · 1 个 subagents" timeout=20s
assert windows[0].sidebar.rows[?section=="project:aj3"].running_subagents == 1
wait   windows[0].sidebar.rows[?section=="project:aj3"].status == "waiting" timeout=10s
assert windows[0].sidebar.rows[?section=="project:aj3"].line contains "等待 1 个 subagents"
wait   windows[0].sidebar.rows[?section=="project:aj3"].status == "idle" timeout=35s
```

## judge
- 无截图。
