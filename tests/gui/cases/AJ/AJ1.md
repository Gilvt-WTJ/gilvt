# AJ1 并行 2 个前台 subagents：左栏「等待 2 个」，逐个减到 1，再回到空闲
requires: sandbox
checklist: AJ1
scenarios: [subagents-parallel]

`subagents-parallel` 并行派出两个前台 subagent（8 秒、12 秒），主 agent 只是等。等的时候左栏行是 `waiting`、第二行「● 等待 2 个 subagents」；约 8 秒后减到 1；约 12 秒后两个都完成，主 agent 回复后回到空闲（中间可能短暂是思考中）。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/aj1/src && cd -P ~/work/aj1 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/aj1"
type   'claude @scenario:subagents-parallel\n'
wait   windows[0].sidebar.rows[?section=="project:aj1"].status == "waiting" && windows[0].sidebar.rows[?section=="project:aj1"].running_subagents == 2 timeout=20s
assert windows[0].sidebar.rows[?section=="project:aj1"].line contains "等待 2 个 subagents"
shot   aj1-waiting-2
wait   windows[0].sidebar.rows[?section=="project:aj1"].status == "waiting" && windows[0].sidebar.rows[?section=="project:aj1"].running_subagents == 1 timeout=15s
assert windows[0].sidebar.rows[?section=="project:aj1"].line contains "等待 1 个 subagents"
wait   windows[0].sidebar.rows[?section=="project:aj1"].status == "idle" && windows[0].sidebar.rows[?section=="project:aj1"].running_subagents == 0 timeout=20s
assert windows[0].sidebar.rows[?section=="project:aj1"].subagents[*] exists count=2
assert windows[0].sidebar.rows[?section=="project:aj1"].subagents[?state=="done"] exists count=2
```

## judge
- `aj1-waiting-2`：左栏这一行第二行是「● 等待 2 个 subagents」（运行色），不是「思考中」。
