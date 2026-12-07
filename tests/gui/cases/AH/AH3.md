# AH3 ssh 远端的 Agent 思考时也阻止本机休眠
requires: remote
checklist: AH3
scenarios: [think-long]

本机休眠会断开 ssh，所以远端会话和本地会话一样算数。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   'ssh devbox-test\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "要在 devbox-test 上安装远端组件吗" timeout=30s
type   'Y\n'
wait   windows[0].tabs[0].panes[0].remote.enhanced == true && hosts[0].bridge == "up" timeout=60s
type   'mkdir -p ~/ah3 && cd ~/ah3 && clear\n'
wait   windows[0].tabs[0].panes[0].remote.cwd == "/home/dev/ah3" timeout=10s
type   'claude @scenario:think-long\n'
wait   windows[0].sidebar.rows[?host contains "@127.0.0.1:2202"].status == "thinking" timeout=20s
wait   sleep_guard.active == true && sleep_guard.sessions == 1 timeout=3s
wait   windows[0].sidebar.rows[?host contains "@127.0.0.1:2202"].status == "idle" timeout=40s
wait   sleep_guard.active == false timeout=3s
```

## judge
- 无截图。
