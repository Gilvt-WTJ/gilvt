# AK9 add in a non-git directory: a new project named after the directory
requires: sandbox
checklist: AK9
scenarios: []

不在 git 仓库里的目录 `ak9` 运行 `add`：看板出现项目 ak9，路径就是这个目录。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/ak9 && cd -P ~/work/ak9 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ak9"
type   'git rev-parse --git-dir 2>/dev/null || echo NOT-GIT; gilvt board add "Plain dir change"\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "Plain dir change" timeout=10s
assert windows[0].tabs[0].panes[0].screen_tail[*] contains "NOT-GIT"
key    cmd+shift+b
wait   windows[0].board != null && windows[0].board.projects[?name=="ak9"] exists timeout=10s
assert windows[0].board.projects[?name=="ak9"].path contains "/work/ak9"
assert windows[0].board.projects[?name=="ak9"].lines[0].task == null
```

## judge
- 只看断言，没有截图判断。
