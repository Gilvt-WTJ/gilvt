# AJ5 点汇总区一行，时间线滚到并展开那个 subagent
requires: sandbox
checklist: AJ5
scenarios: [subagents-parallel]

会话结束后汇总区的 subagent 都折在「已完成 2 个」里。展开它，点第一行：时间线定位到对应的 subagent 项（画出来、展开，结果块可见）。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/aj5/src && cd -P ~/work/aj5 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/aj5"
type   'claude @scenario:subagents-parallel\n'
wait   windows[0].sidebar.rows[?section=="project:aj5"].status == "idle" && windows[0].inspector.subagent_summary.fold_rect != null timeout=40s
click  'rect(windows[0].inspector.subagent_summary.fold_rect)'
wait   windows[0].inspector.subagent_summary.rows[*] exists count=2 timeout=3s
click  'rect(windows[0].inspector.subagent_summary.rows[0])'
# 汇总区里已完成的按结束时间新的在前：第一行是 12 秒的「Fix the lexer」
wait   windows[0].inspector.rows[?label contains "Fix the lexer"].result_rect != null timeout=5s
assert windows[0].inspector.rows[?label contains "Fix the lexer"].rect != null && windows[0].inspector.filter == "全部"
shot   aj5-revealed
```

## judge
- `aj5-revealed`：时间线里点到的那个 subagent 项在可见区内并已展开（下面有它的步骤和结果）；过滤器回到「全部」。
