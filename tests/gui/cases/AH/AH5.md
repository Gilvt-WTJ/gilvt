# AH5 设置窗口「⌘ Agent」页的阻止休眠开关
requires: sandbox
checklist: AH5
scenarios: []

点开关立即生效（顶层 `sleep_guard.enabled` 跟着变）并写入 `config.toml`；再点一次恢复。

## steps
```gilvt-steps
wait   windows[0].tabs[0].panes[0].foreground == "shell" && windows[0].tabs[0].panes[0].screen_tail[*] contains "sandbox$" timeout=15s
key    cmd+,
wait   settings.key == true timeout=5s
click  'rect(settings.pages[?id=="agent"])'
wait   settings.page == "agent" && settings.agent.prevent_sleep.rect != null timeout=5s
assert settings.agent.prevent_sleep.on == true && sleep_guard.enabled == true
shot   ah5-on
click  'rect(settings.agent.prevent_sleep.rect)'
wait   settings.agent.prevent_sleep.on == false && sleep_guard.enabled == false timeout=3s
sleep  1s
sh     'grep -q "prevent_sleep = false" ~/.config/gilvt/config.toml'
click  'rect(settings.agent.prevent_sleep.rect)'
wait   settings.agent.prevent_sleep.on == true && sleep_guard.enabled == true timeout=3s
sleep  1s
sh     'grep -q "prevent_sleep = true" ~/.config/gilvt/config.toml'
```

## judge
- `ah5-on`：「⌘ Agent」页有「休眠」小节，「Agent 工作时阻止休眠」开关是打开的（强调色），下面有一行说明。
