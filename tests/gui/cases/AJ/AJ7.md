# AJ7 点 subagent 改过的文件，在 gilvt 里打开
requires: sandbox
checklist: AJ7
scenarios: [subagents-parallel]

「Fix the lexer」用 Edit 改了 `src/lexer.rs`。展开这一项，「改过的文件」里列出它；点它在 gilvt 的 Quick Look 里打开这个文件。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/aj7/src && cd -P ~/work/aj7 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/aj7"
type   'claude @scenario:subagents-parallel\n'
wait   windows[0].sidebar.rows[?section=="project:aj7"].status == "idle" timeout=40s
assert windows[0].sidebar.rows[?section=="project:aj7"].subagents[?name=="Fix the lexer"].files[0] contains "/work/aj7/src/lexer.rs"
# 点行是切换展开：先确认它是收起的（默认收起），点一下才是展开
wait   windows[0].inspector.rows[?label contains "Fix the lexer"].result_rect == null timeout=3s
click  'rect(windows[0].inspector.rows[?label contains "Fix the lexer"])'
wait   windows[0].inspector.rows[?label contains "Fix the lexer"].files[0].path contains "src/lexer.rs" && windows[0].inspector.rows[?label contains "Fix the lexer"].files[0].rect != null timeout=5s
click  'rect(windows[0].inspector.rows[?label contains "Fix the lexer"].files[0])'
wait   windows[0].overlay.kind == "quicklook" && windows[0].overlay.path contains "/work/aj7/src/lexer.rs" && windows[0].overlay.loading == false timeout=10s
shot   aj7-open
key    escape
wait   windows[0].overlay == null timeout=3s
```

## judge
- `aj7-open`：Quick Look 打开 `src/lexer.rs`，内容是 `fn next_token() { /* fixed */ }`。
