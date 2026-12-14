# AK3 the doing station's detail lists the pane's own session
requires: sandbox
checklist: AK3
scenarios: [board-split, board-continue]

同 AK1 做出一个 doing 站，点它打开详情：`live[0]` 是这个 pane（`pane` 等于 `tabs[0].panes[0].id`）的 claude 会话，`session_id` 与左栏行 `session` 的 `claude:` 后半段相同（条件语法不能比较两个路径，用 `state` 打印两者，在 judge 里比较）。点击是前台动作。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/ak3 && cd -P ~/work/ak3 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ak3"
type   'claude @scenario:board-split\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "Split the board demo into three changes" timeout=30s
wait   windows[0].sidebar.rows[?section=="project:ak3"].status == "idle" timeout=15s
type   '/exit\n'
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   'clear; id=$(gilvt board list | grep "CLI" | sed "s/.*#\([0-9]*\) CLI.*/\1/"); claude "继续看板 #$id"\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "Started board card #" timeout=30s
key    cmd+shift+b
wait   windows[0].board != null && windows[0].board.projects[?name=="ak3"] exists timeout=10s
wait   windows[0].board.projects[?name=="ak3"].lines[0].stations[1].status == "doing" timeout=10s
click  'rect(windows[0].board.projects[?name=="ak3"].lines[0].stations[1])'
wait   windows[0].board.detail.kind == "doing" && windows[0].board.detail.live[*] exists count=1 timeout=5s
assert windows[0].board.detail.live[0].agent == "claude"
state  windows[0].board.detail.live[0].session_id
state  windows[0].board.detail.live[0].pane
state  windows[0].tabs[0].panes[0].id
state  windows[0].sidebar.rows[?section=="project:ak3"].session
shot   ak3-detail
```

## judge
- 上面 `state` 打印的 `live[0].session_id` 与左栏行 `session`（去掉 `claude:`）相同，`live[0].pane` 等于 `tabs[0].panes[0].id`。
- `ak3-detail`：详情里一张 claude 会话卡片，带「跳到 pane」「过程检查器」。
