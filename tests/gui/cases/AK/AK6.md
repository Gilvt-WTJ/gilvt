# AK6 a garbage board.db is moved aside on start: notice, empty board
requires: sandbox
checklist: AK6
scenarios: []

把 `board.db` 写成垃圾（删掉 `-wal` / `-shm`），重启：看板提示「看板数据损坏，已移到 board.db.corrupt-N，新建了空看板」，原文件被改名，看板为空。会清空同一沙盒里前面用例的看板。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
type   "mkdir -p ~/work/ak6 && cd -P ~/work/ak6 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/work/ak6"
type   'gilvt board add "Before corrupt"\n'
wait   windows[0].tabs[0].panes[0].screen_tail[*] contains "Before corrupt" timeout=10s
sh     'cd "Library/Application Support/gilvt/state" && rm -f board.db board.db-wal board.db-shm && printf "this is not sqlite" > board.db'
restart
wait   board_store.notice contains "看板数据损坏" timeout=15s
assert board_store.cards == 0 && board_store.access == "read_write"
sh     'ls "Library/Application Support/gilvt/state/" | grep -q "^board.db.corrupt"'
key    cmd+shift+b
wait   windows[0].board != null timeout=10s
assert windows[0].board.projects[*] !exists
shot   ak6-corrupt
```

## judge
- `ak6-corrupt`：看板上方红色提示条写着已移到 `board.db.corrupt-…`，下面是空看板的说明文字。
