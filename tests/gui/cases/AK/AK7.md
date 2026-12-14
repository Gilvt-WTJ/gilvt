# AK7 schema_version 2 opens read only; CLI writes fail
requires: sandbox
checklist: AK7
scenarios: []

用 `sqlite3` 把 `meta.schema_version` 改成 2（模拟更新版本的 gilvt 写过），重启：`board_store.access == "read_only_newer"`，提示「看板由更新版本的 gilvt 写入」，CLI 写入报错退出 1。最后改回 1 并重启，不影响后面的用例。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/ak7 && cd -P ~/work/ak7 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ak7"
type   'gilvt board add "Before newer"\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "Before newer" timeout=10s
sh     'sqlite3 "Library/Application Support/gilvt/state/board.db" "UPDATE meta SET value=2 WHERE key=char(115,99,104,101,109,97,95,118,101,114,115,105,111,110)"'
restart
wait   board_store.access == "read_only_newer" timeout=15s
assert board_store.notice contains "更新版本"
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   'cd -P ~/work/ak7; clear; gilvt board add "After newer"; echo EXIT=$?\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "EXIT=" timeout=10s
assert windows[0].tabs[0].panes[0].screen_tail[*] contains "EXIT=1"
assert windows[0].tabs[0].panes[0].screen_tail[*] contains "更新版本"
shot   ak7-readonly
sh     'sqlite3 "Library/Application Support/gilvt/state/board.db" "UPDATE meta SET value=1 WHERE key=char(115,99,104,101,109,97,95,118,101,114,115,105,111,110)"'
restart
wait   board_store.access == "read_write" timeout=15s
```

## judge
- `ak7-readonly`：pane 里「看板由更新版本的 gilvt 写入」，`EXIT=1`。
