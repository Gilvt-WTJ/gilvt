# AK8 a worktree and its main repository are one project
requires: sandbox
checklist: AK8
scenarios: []

在 git 仓库 `ak8` 与它的 worktree `ak8-wt` 里各 `add` 一张卡：看板上只有项目 ak8（两张卡），没有 ak8-wt。两边各开一个 fake claude，左栏属于这两处的项目分组显示相同的「看板 0/2」。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/ak8 && cd -P ~/work/ak8 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ak8"
type   'git init -q && git -c user.name=t -c user.email=t@t commit -q --allow-empty -m init && git worktree add -q ../ak8-wt && gilvt board add "Main change" && (cd ../ak8-wt && gilvt board add "Worktree change")\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "Worktree change" timeout=15s
type   'clear; claude "hello from main"\n'
wait   windows[0].tabs[0].panes[0].foreground == "agent:claude" timeout=15s
key    cmd+d
wait   windows[0].tabs[0].panes[*] exists count=2 && windows[0].tabs[0].panes[1].focused == true && windows[0].tabs[0].panes[1].foreground == "shell" timeout=10s
wait   windows[0].tabs[0].panes[1].screen_tail[*] contains "sandbox$" timeout=10s
type   'cd -P ~/work/ak8-wt && claude "hello from worktree"\n'
wait   windows[0].tabs[0].panes[1].foreground == "agent:claude" timeout=15s
wait   windows[0].sidebar.sections[?name contains "project:ak8"].board_progress == [0, 2] timeout=15s
assert windows[0].sidebar.sections[?name contains "project:ak8"].board_progress != null
key    cmd+shift+b
wait   windows[0].board != null && windows[0].board.projects[?name=="ak8"] exists timeout=10s
assert windows[0].board.projects[?name=="ak8-wt"] !exists
assert windows[0].board.projects[?name=="ak8"].lines[0].stations[*] exists count=2
state  windows[0].sidebar.sections[?name contains "project:ak8"]
shot   ak8-worktree
```

## judge
- `state` 打印的每个 ak8 分组（主仓库与 worktree 若分成两组）`board_progress` 都是 `[0, 2]`。
- `ak8-worktree`：看板上 ak8 一个项目，未分组灰线上两站。
