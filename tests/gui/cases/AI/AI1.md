# AI1 把第三个标签拖到第一个位置
requires: sandbox
checklist: AI1
scenarios: []

三个标签依次在目录 a、b、c。先切回第二个（b）作为当前标签，再把第三个（c）拖到第一个上：顺序变为 c、a、b，当前标签仍是 b（现在在第三位）。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
sh     "mkdir -p work/ai1/a work/ai1/b work/ai1/c"
type   "cd -P ~/work/ai1/a && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ai1/a"
key    cmd+t
wait   windows[0].tabs[1].active == true && windows[0].tabs[1].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "cd -P ~/work/ai1/b && clear\n"
wait   windows[0].tabs[1].panes[0].cwd contains "/work/ai1/b"
key    cmd+t
wait   windows[0].tabs[2].active == true && windows[0].tabs[2].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "cd -P ~/work/ai1/c && clear\n"
wait   windows[0].tabs[2].panes[0].cwd contains "/work/ai1/c"
key    cmd+2
wait   windows[0].tabs[1].active == true timeout=3s
drag   'rect(windows[0].tabs[2])' 'rect(windows[0].tabs[0])'
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ai1/c" timeout=5s
assert windows[0].tabs[*] exists count=3
assert windows[0].tabs[1].panes[0].cwd contains "/work/ai1/a"
assert windows[0].tabs[2].panes[0].cwd contains "/work/ai1/b"
assert windows[0].tabs[2].active == true
shot   ai1-moved
```

## judge
- `ai1-moved`：标签栏三个标签依次为 c、a、b，第三个（b）是当前标签。
