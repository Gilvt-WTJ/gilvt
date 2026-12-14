# AK2 gilvt board subcommands in a pane: list / show / next / export, bad id exits 1
requires: sandbox
checklist: AK2
scenarios: []

在 pane 里直接用 CLI（经 app）：`add --task`、`add` 一个未分组 change，`list` / `show` / `next` / `export` 的输出，以及不存在的 id 退出 1。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/ak2 && cd -P ~/work/ak2 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ak2"
type   'gilvt board add --task "CLI demo" && gilvt board add "First change"\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "已添加任务 #" && windows[0].tabs[0].panes[0].screen_tail[*] contains "First change" timeout=10s
type   'clear; gilvt board list\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "任务 #" && windows[0].tabs[0].panes[0].screen_tail[*] contains "First change" timeout=10s
type   'clear; gilvt board next\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "First change" && windows[0].tabs[0].panes[0].screen_tail[*] contains "项目 ak2" timeout=10s
type   'clear; gilvt board show $(gilvt board next --json | python3 -c "import json,sys; print(json.load(sys.stdin)[chr(105)+chr(100)])")\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "First change" timeout=10s
type   'clear; gilvt board export\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "# 项目 ak2" && windows[0].tabs[0].panes[0].screen_tail[*] contains "CLI demo" timeout=10s
type   'clear; gilvt board show 999999; echo EXIT=$?\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "EXIT=1" timeout=10s
assert windows[0].tabs[0].panes[0].screen_tail[*] contains "#999999 不存在"
shot   ak2-cli
```

## judge
- `ak2-cli`：错误信息「#999999 不存在；gilvt board list --all-projects 查看全部」，`EXIT=1`。
