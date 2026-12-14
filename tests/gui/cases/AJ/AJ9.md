# AJ9 真实 Claude：后台 subagent 端到端
requires: real-claude
checklist: AJ9
scenarios: []

fake agent 只模拟记录格式，无法覆盖真实 Claude 派发后台 subagent 的时序（主回合先结束、subagent 的完成记录稍后才写入、hook 顺序）。让真实 `claude` 派出一个后台 subagent：主回合结束后左栏是「等待 1 个 subagents」，subagent 完成后变空闲，汇总区与时间线显示它的结果。会产生费用。

## setup
```sh
tests/gui/sandbox.sh real-up --label aj9
```

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" timeout=15s
type   "mkdir -p ~/gilvt-lab/aj9 && cd -P ~/gilvt-lab/aj9 && clear\n"
wait   windows[0].tabs[0].panes[0].cwd contains "/gilvt-lab/aj9"
type   "claude --no-chrome\n"
wait   windows[0].tabs[0].panes[0].foreground == "agent:claude" timeout=30s
# 在这个目录第一次运行时 Claude 会先问是否信任它：screen_tail 里出现 trust 字样时执行 key enter
type   "用 Agent 工具在后台（run_in_background）派出一个 general-purpose subagent，让它用 Bash 执行 sleep 30 && ls，然后用一句话汇报结果。派出后不要等它，直接用一句话回复我。\n"
# subagent 的 Bash 可能要审批：出现 awaiting_approval 时执行 key enter（选 Yes）
wait   windows[0].sidebar.rows[?section=="project:aj9"].status == "waiting" && windows[0].sidebar.rows[?section=="project:aj9"].running_subagents == 1 timeout=120s
assert windows[0].sidebar.rows[?section=="project:aj9"].subagents[0].background == true
shot   aj9-waiting
wait   windows[0].sidebar.rows[?section=="project:aj9"].status == "idle" && windows[0].sidebar.rows[?section=="project:aj9"].running_subagents == 0 timeout=240s
assert windows[0].sidebar.rows[?section=="project:aj9"].subagents[0].state == "done"
wait   windows[0].inspector.subagent_summary.fold_rect != null timeout=5s
shot   aj9-done
```

## teardown
```sh
tests/gui/sandbox.sh down --keep ~/gilvt-lab/reports/<日期>-<标签>/AJ9
```

## judge
- `aj9-waiting`：主 agent 已回复并回到输入框，左栏是「● 等待 1 个 subagents」，不是「空闲中」或「思考中」。
- `aj9-done`：左栏回到「空闲中」（或「完成未看」）；检查器汇总区有「已完成 1 个」，展开后时间线里这个 subagent 的结果完整显示。
- 报告里记下 `claude --version`。
