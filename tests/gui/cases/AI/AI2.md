# AI2 把第一个标签拖到标签栏末尾
requires: sandbox
checklist: AI2
scenarios: []

拖到「+」右边的空白（`tab_bar_end`）松开，标签移到最后。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
sh     "mkdir -p work/ai2/a work/ai2/b work/ai2/c"
type   "cd -P ~/work/ai2/a && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ai2/a"
key    cmd+t
wait   windows[0].tabs[1].active == true && windows[0].tabs[1].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "cd -P ~/work/ai2/b && clear\n"
wait   windows[0].tabs[1].panes[0].cwd contains "/work/ai2/b"
key    cmd+t
wait   windows[0].tabs[2].active == true && windows[0].tabs[2].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "cd -P ~/work/ai2/c && clear\n"
wait   windows[0].tabs[2].panes[0].cwd contains "/work/ai2/c"
assert windows[0].tab_bar_end exists
drag   'rect(windows[0].tabs[0])' 'rect(windows[0].tab_bar_end)'
wait   windows[0].tabs[2].panes[0].cwd contains "/work/ai2/a" timeout=5s
assert windows[0].tabs[0].panes[0].cwd contains "/work/ai2/b"
assert windows[0].tabs[1].panes[0].cwd contains "/work/ai2/c"
assert windows[0].tabs[1].active == true
```

## judge
- 无截图。
