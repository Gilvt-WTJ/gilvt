# AH1 Agent 思考时阻止空闲休眠，回到空闲后释放
requires: sandbox
checklist: AH1
scenarios: [think-long]

`think-long` 思考 20 秒。思考期间 gilvt 持有一个 `PreventUserIdleSystemSleep` 断言（`pmset -g assertions` 里名为「gilvt: an Agent is working」），回到空闲后释放。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
assert sleep_guard.enabled == true && sleep_guard.active == false
type   "mkdir -p ~/work/ah1 && cd -P ~/work/ah1 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ah1"
type   'claude @scenario:think-long\n'
wait   windows[0].sidebar.rows[?section=="project:ah1"].status == "thinking" timeout=20s
wait   sleep_guard.active == true && sleep_guard.sessions == 1 timeout=3s
sh     "pmset -g assertions | grep -q 'gilvt: an Agent is working'"
wait   windows[0].sidebar.rows[?section=="project:ah1"].status == "idle" timeout=40s
wait   sleep_guard.active == false && sleep_guard.sessions == 0 timeout=3s
sh     "! pmset -g assertions | grep -q 'gilvt: an Agent is working'"
```

## judge
- 无截图。
