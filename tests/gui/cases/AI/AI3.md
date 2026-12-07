# AI3 调整后的顺序在重启后保留
requires: sandbox
checklist: AI3
scenarios: []

把第三个标签拖到第一个，等布局保存后重启 gilvt：恢复的标签保持 c、a、b 的顺序。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
sh     "mkdir -p work/ai3/a work/ai3/b work/ai3/c"
type   "cd -P ~/work/ai3/a && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ai3/a"
key    cmd+t
wait   windows[0].tabs[1].active == true && windows[0].tabs[1].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "cd -P ~/work/ai3/b && clear\n"
wait   windows[0].tabs[1].panes[0].cwd contains "/work/ai3/b"
key    cmd+t
wait   windows[0].tabs[2].active == true && windows[0].tabs[2].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "cd -P ~/work/ai3/c && clear\n"
wait   windows[0].tabs[2].panes[0].cwd contains "/work/ai3/c"
drag   'rect(windows[0].tabs[2])' 'rect(windows[0].tabs[0])'
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ai3/c" timeout=5s
assert windows[0].tabs[0].active == true
sleep  2s
restart
wait   windows[0].tabs[*] exists count=3 timeout=15s
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ai3/c" && windows[0].tabs[1].panes[0].cwd contains "/work/ai3/a" && windows[0].tabs[2].panes[0].cwd contains "/work/ai3/b" timeout=15s
```

## judge
- 无截图。
