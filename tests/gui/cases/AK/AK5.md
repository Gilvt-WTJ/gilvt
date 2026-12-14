# AK5 two panes each append 50 notes concurrently: all 100 kept
requires: sandbox
checklist: AK5
scenarios: []

左 pane 先建一张卡，`sleep 4` 后循环 50 次 `gilvt board note`；同时 `⌘D` 分出的右 pane 立即循环 50 次。两边都完成后 export 里正好 100 条备注（`L1…L50`、`R1…R50`）。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/ak5 && cd -P ~/work/ak5 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ak5"
type   'gilvt board add "Concurrent" >/dev/null; id=$(gilvt board list | grep Concurrent | sed "s/.*#\([0-9]*\) Concurrent.*/\1/"); sleep 4; for i in $(seq 50); do gilvt board note $id L$i >/dev/null; done; echo LEFT-DONE\n'
key    cmd+d
wait   windows[0].tabs[0].panes[*] exists count=2 && windows[0].tabs[0].panes[1].focused == true && windows[0].tabs[0].panes[1].foreground == "shell" timeout=10s
wait   windows[0].tabs[0].panes[1].screen_tail[*] contains "sandbox$" timeout=10s
type   'cd -P ~/work/ak5; id=$(gilvt board list | grep Concurrent | sed "s/.*#\([0-9]*\) Concurrent.*/\1/"); for i in $(seq 50); do gilvt board note $id R$i >/dev/null; done; echo RIGHT-DONE\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "LEFT-DONE" && windows[0].tabs[0].panes[1].screen_tail[*] contains "RIGHT-DONE" timeout=90s
type   'clear; echo COUNT=$(gilvt board export | grep -cE "[LR][0-9]+$")\n'
wait   windows[0].tabs[0].panes[1].screen_tail[*] contains "COUNT=" timeout=10s
assert windows[0].tabs[0].panes[1].screen_tail[*] contains "COUNT=100"
```

## judge
- 只看断言，没有截图判断。
