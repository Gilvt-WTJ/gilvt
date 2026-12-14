# AJ3 主 agent 干活时状态后面附「· N 个 subagents」
requires: sandbox
checklist: AJ3
scenarios: [subagents-background]

`subagents-background` 派出后台 subagent 之后、主回合结束之前，主 agent 还在干活（思考中 / 执行中），左栏第二行在状态后面附「 · 1 个 subagents」，`status` 不是 `waiting`。这段时间很短（剧本派出后紧接着回复），条件用 `wait` 捕捉；没捕捉到时看截图与 `failures/` 里的 state 再判断（见 judge）。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/aj3 && cd -P ~/work/aj3 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/aj3"
type   'claude @scenario:subagents-background\n'
wait   windows[0].sidebar.rows[?section=="project:aj3"].line contains " · 1 个 subagents" && windows[0].sidebar.rows[?section=="project:aj3"].status != "waiting" timeout=20s
assert windows[0].sidebar.rows[?section=="project:aj3"].running_subagents == 1
wait   windows[0].sidebar.rows[?section=="project:aj3"].status == "waiting" timeout=10s
assert windows[0].sidebar.rows[?section=="project:aj3"].line contains "等待 1 个 subagents"
wait   windows[0].sidebar.rows[?section=="project:aj3"].status == "idle" timeout=35s
```

## judge
- 无截图。第一个 `wait` 若因窗口太短而超时，记为「剧本时序不足」而不是功能失败，并在报告里注明（单元测试 `sidebar/model_tests.rs` 覆盖了文字本身）。
