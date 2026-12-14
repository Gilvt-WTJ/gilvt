# AJ2 后台 subagent：主回合结束后「等待 1 个」，完成后变空闲
requires: sandbox
checklist: AJ2
scenarios: [subagents-background]

`subagents-background` 派出一个后台 subagent（20 秒）后，主回合马上结束。之后左栏行是 `waiting`、「● 等待 1 个 subagents」；subagent 完成后变空闲，不会卡在思考中。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/aj2 && cd -P ~/work/aj2 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/aj2"
type   'claude @scenario:subagents-background\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "running in the background" timeout=20s
wait   windows[0].sidebar.rows[?section=="project:aj2"].status == "waiting" && windows[0].sidebar.rows[?section=="project:aj2"].running_subagents == 1 timeout=5s
assert windows[0].sidebar.rows[?section=="project:aj2"].line contains "等待 1 个 subagents"
assert windows[0].sidebar.rows[?section=="project:aj2"].subagents[0].background == true && windows[0].sidebar.rows[?section=="project:aj2"].subagents[0].state == "running"
shot   aj2-waiting
wait   windows[0].sidebar.rows[?section=="project:aj2"].status == "idle" && windows[0].sidebar.rows[?section=="project:aj2"].running_subagents == 0 timeout=35s
assert windows[0].sidebar.rows[?section=="project:aj2"].subagents[0].state == "done"
```

## judge
- `aj2-waiting`：主 agent 已回复「…running in the background…」并回到提示符，左栏这一行是「● 等待 1 个 subagents」。
