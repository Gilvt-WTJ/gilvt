# AK1 fake agent board-split: line map shows the task, the doing station carries a claude dot
requires: sandbox
checklist: AK1
scenarios: [board-split, board-continue]

`board-split` 用 `gilvt board` 建一个任务和三个 change（Data model / CLI / UI），开始并完成第一个。之后在同一个 pane 用 `继续看板 #<CLI 的 id>` 启动 fake agent（`board-continue`）开始第二站：线路图里这条线三个站依次是 done / doing / todo，doing 站带 claude 圆点。`board_store.cards` 至少是这 4 张卡（同一节共用沙盒时还有前面用例的卡）。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/ak1 && cd -P ~/work/ak1 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ak1"
type   'claude @scenario:board-split\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "Split the board demo into three changes" timeout=30s
wait   windows[0].sidebar.rows[?section=="project:ak1"].status == "idle" timeout=15s
type   '/exit\n'
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   'clear; id=$(gilvt board list | grep "CLI" | sed "s/.*#\([0-9]*\) CLI.*/\1/"); claude "继续看板 #$id"\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "Started board card #" timeout=30s
key    cmd+shift+b
wait   windows[0].board != null && windows[0].board.projects[?name=="ak1"] exists timeout=10s
wait   windows[0].board.projects[?name=="ak1"].lines[0].stations[1].status == "doing" timeout=10s
assert windows[0].board.projects[?name=="ak1"].lines[0].title == "Board demo"
assert windows[0].board.projects[?name=="ak1"].lines[0].stations[*] exists count=3
assert windows[0].board.projects[?name=="ak1"].lines[0].stations[0].status == "done" && windows[0].board.projects[?name=="ak1"].lines[0].stations[0].title == "Data model"
assert windows[0].board.projects[?name=="ak1"].lines[0].stations[2].status == "todo" && windows[0].board.projects[?name=="ak1"].lines[0].stations[2].title == "UI"
assert windows[0].board.projects[?name=="ak1"].lines[0].stations[1].agents[0].agent == "claude"
assert board_store.access == "read_write" && board_store.notice == null
# run.sh（每个用例新沙盒）时 board_store.cards 应为 4；同一节共用沙盒时为 4 + 前面用例的卡
state  board_store.cards
shot   ak1-line
```

## judge
- `ak1-line`：Board demo 一条线，第一站实心（完成）、第二站发光（进行中）并有 claude 圆点、第三站空心；报告里记下 `board_store.cards`。
