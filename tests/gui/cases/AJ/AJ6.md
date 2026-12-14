# AJ6 时间线里的 subagent 显示完整结果
requires: sandbox
checklist: AJ6
scenarios: [subagents-parallel]

展开 subagent 项后，结果以 Markdown 块完整显示，不再只是第一句。「Fix the lexer」的结果是两句：「Fixed the off-by-one in the lexer. Tests pass.」

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/aj6/src && cd -P ~/work/aj6 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/aj6"
type   'claude @scenario:subagents-parallel\n'
wait   windows[0].sidebar.rows[?section=="project:aj6"].status == "idle" && windows[0].inspector.rows[?kind=="subagent"] exists count=2 timeout=40s
# 点行是切换展开：先确认它是收起的（默认收起），点一下才是展开
wait   windows[0].inspector.rows[?label contains "Fix the lexer"].result_rect == null timeout=3s
click  'rect(windows[0].inspector.rows[?label contains "Fix the lexer"])'
wait   windows[0].inspector.rows[?label contains "Fix the lexer"].result_rect != null timeout=5s
assert windows[0].inspector.rows[?label contains "Fix the lexer"].more_rect == null
shot   aj6-result
```

## judge
- `aj6-result`：「Fix the lexer」下面的结果块里两句都在（「Fixed the off-by-one in the lexer.」与「Tests pass.」），不是截到第一句的「↩ …」。
