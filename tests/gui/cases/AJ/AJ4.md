# AJ4 「过程」顶部的 subagent 汇总：运行中排前，已完成折叠
requires: sandbox
checklist: AJ4
scenarios: [subagents-parallel]

检查器（默认可见，H14）「过程」标签顶部有 subagent 汇总。两个都在运行时列出两行、没有「已完成 N 个」；第一个完成后运行中的一行在上，已完成的折进「已完成 1 个」，点开后排在运行中的后面。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/aj4/src && cd -P ~/work/aj4 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/aj4"
type   'claude @scenario:subagents-parallel\n'
wait   windows[0].inspector.visible == true && windows[0].inspector.tab == "process" && windows[0].inspector.subagent_summary.rows[*] exists count=2 timeout=20s
assert windows[0].inspector.subagent_summary.rows[?state=="running"] exists count=2 && windows[0].inspector.subagent_summary.fold_rect == null
shot   aj4-running
wait   windows[0].inspector.subagent_summary.rows[*] exists count=1 && windows[0].inspector.subagent_summary.fold_rect != null timeout=15s
assert windows[0].inspector.subagent_summary.rows[0].state == "running"
click  'rect(windows[0].inspector.subagent_summary.fold_rect)'
wait   windows[0].inspector.subagent_summary.rows[*] exists count=2 timeout=3s
assert windows[0].inspector.subagent_summary.rows[0].state == "running" && windows[0].inspector.subagent_summary.rows[1].state == "done"
shot   aj4-folded-open
wait   windows[0].sidebar.rows[?section=="project:aj4"].status == "idle" timeout=20s
```

## judge
- `aj4-running`：「过程」顶部汇总的标题带 subagent 数，下面两行「Survey the parser」「Fix the lexer」都是运行中（带当前步骤 / 耗时）。
- `aj4-folded-open`：运行中的「Fix the lexer」在上，「已完成 1 个」展开后列出已完成的「Survey the parser」（✓）。
