# AK4 CLI writes straight to board.db when it cannot reach the app; shown after restart
requires: sandbox
checklist: AK4
scenarios: []

`env -u GILVT_SOCKET` 让 CLI 连不上 app（等同 app 没运行），它直接写 `board.db`；`restart`（SIGTERM 结束 app 再启动）后看板上有这张卡。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/ak4 && cd -P ~/work/ak4 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ak4"
type   'env -u GILVT_SOCKET gilvt board add --task "Offline task"\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "已添加任务 #" timeout=10s
restart
wait   windows[0].tabs[0].panes[0].foreground == "shell" timeout=15s
key    cmd+shift+b
wait   windows[0].board != null && windows[0].board.projects[?name=="ak4"] exists timeout=10s
assert windows[0].board.projects[?name=="ak4"].lines[?title=="Offline task"] exists count=1
shot   ak4-offline
```

## judge
- `ak4-offline`：ak4 项目下有「Offline task」一条线（还没有站）。
