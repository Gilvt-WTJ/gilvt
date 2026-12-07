# AH2 关掉 prevent_sleep 后不阻止休眠
requires: sandbox
checklist: AH2
scenarios: [think-long]

`[agent] prevent_sleep = false` 时，Agent 思考期间也不持有断言。

## steps
```gilvt-steps
restart --set 'agent.prevent_sleep=false'
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
assert sleep_guard.enabled == false
type   "mkdir -p ~/work/ah2 && cd -P ~/work/ah2 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ah2"
type   'claude @scenario:think-long\n'
wait   windows[0].sidebar.rows[?section=="project:ah2"].status == "thinking" timeout=20s
sleep  2s
assert sleep_guard.active == false && sleep_guard.sessions == 0
sh     "! pmset -g assertions | grep -q 'gilvt: an Agent is working'"
```

## judge
- 无截图。
