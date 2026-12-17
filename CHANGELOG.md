# Changelog

All notable changes to gilvt are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Until 1.0, minor versions may contain
breaking changes; they are called out under **Changed**.

## [Unreleased]

## [0.10.0] - 2026-12-17

### Changed

- 项目看板：Agent 写结论的约定改为四段（做了什么 / 关键决定及原因 / 怎么验证的 / 遗留问题），`gilvt board done <id> --note -` 从标准输入读多行结论（`drop` 同样支持）；CLI 帮助、CLAUDE.md 片段、SessionStart 提示和「新建 Agent 开始做」的提示词都按这个模板写。
- 项目看板：站详情里的「要做什么 / 定了什么」改名为「备注（Agent 可见）」，空白提示改为「写给 Agent 的要求或已定的决定，Agent 用 gilvt board 能读到」，说明 Agent 能读到这些备注。
- 项目看板：已完成的站在详情面板里显示回顾卡片：「输入」（这一站时间段内发给 Agent 的消息，默认折叠为两行，点击展开）、「产出」（这一站时间段内改动的文件和 +/− 行数，点文件或「全部改动」在 Quick Look 里看这一站的 diff）、「结论」（保留换行和列表，附「用时 · 会话数 · 提交数」及这段时间的提交）；没有结论时显示「未记录结论」。原来的「打开会话回看」按钮改为「查看完整会话 →」链接，「用时」一节并入结论。

### Fixed

- 项目看板：已完成的站列出的改动文件不再按整个会话统计（一个会话做过好几站时会混进别的站的改动），只算这一站的时间段；分不出时间段时注明「按整个会话统计」。
- 项目看板：站详情面板里长文字（备注、结论、经过、会话状态、文件路径）不再撑出面板或被截断，自动换行；改动的文件路径过长时省略并在悬停时显示完整路径；「经过」每条的时间和事件在一行，正文和会话链接另起一行换行。
- 项目看板：「＋ 新任务」「＋ 加一站」和备注的行内输入框占满整行并随内容自动换行增高（⏎ 仍是提交），不再被挤在一个窄框里滚动；输入长度上限从 80 字提高到 4000 字。

## [0.9.0] - 2026-12-15

### Added

- 项目看板：站的备注在 Agent 做到一半时被改了，Agent 在你下一条消息时会自动收到更新后的备注（Claude 与 Codex，只发一次，最多 600 字，超出提示用 `gilvt board show <id>` 看全文）；compact / resume 后的看板摘要里，进行中的站下面也带上备注（每站最多 5 行）。
- 项目看板：站详情面板里，备注改过而正在做的 Agent 还没看到时，「要做什么 / 定了什么」下出现「告诉正在做的 Agent」，点一下把更新后的备注作为一条消息发进该 Agent 的输入框并回车（多个会话时每张会话卡片上一个「发送备注」）；发送后按钮消失，只读看板不显示。
- 项目看板：进行中的站的会话终端被关掉后，站详情里该会话标为「已断开」并带「恢复会话」按钮，点一下在新标签的会话目录里恢复它（Claude 用 `--resume`，Codex 用 `codex resume`），会话重新报到后看板上又显示为活会话；「正在进行」卡片上没有活会话时，「跳到会话」换成「恢复会话」（恢复最近的那个会话）。只读看板不显示。

### Fixed

- Codex 0.160 及以后（含 0.177）的会话不再从 `⌘⇧R` 会话列表里消失，运行中的状态与时间线也重新显示提示词：新版 rollout 不写 `user_message`，改从 `UserMessage` 记录读提示词。
- 恢复 Codex 会话一律输入 `codex resume <id>`，不再套用 `codex_launch` 里配置的启动命令（如 `codex-w`）；Claude 不变。设置里的恢复预览同步。

## [0.8.0] - 2026-12-15

### Added

- 左栏顶部新增「项目看板」入口：显示进行中的站数（蓝色徽标），有未读完成时下面一行「● 新完成 M 未读」；点一下打开或切到看板，看板是当前标签时高亮。
- 项目看板：未读完成——Agent 或命令行把站标为完成后记为未读，站标题后有蓝点、任务卡片显示「新完成 k」；筛选项「新完成（未读）M」只看含未读的任务；选中站即为已读，「全部标为已读」一键清空。进行中的站状态点会呼吸闪烁（系统开启「减弱动态效果」时改为静态光晕）；「已完成的任务」里的行可点击查看详情；看板筛选随布局保存。

- 项目看板：悬停站点右上角出现 ×、悬停任务名出现「删除」按钮，站详情面板头部有删除按钮，项目名右键「从看板移除…」可删掉整个项目；删除前先确认（删任务可选连同站一起删，或只删任务、站移到未分组），确认后底部显示「已删除 #id · 撤销」5 秒，期间可撤销。
- 项目看板：`gilvt board name "<名字>"` 给当前目录的项目起名（1–40 字符），用户在看板上改过的名字不会被覆盖；新项目默认取 README 第一个 `# 标题`，没有时取 `Cargo.toml` / `package.json` 的包名，再没有才用目录名。
- 项目看板：项目名自动起——Agent 启动时，若项目名还来自 README 标题或目录名，会被提示读完 README 后用 `gilvt board name` 起一个 2–6 个词的名字；Agent 没起时用 README 标题兜底；用户在看板上改过的名字不会被覆盖。
- 项目看板：`gilvt board rm <id> --all` 连同任务下的所有 change 一起删除；`gilvt board rm-project <目录>` 把整个项目从看板移除。
- 项目看板：Agent 在 git 仓库里启动、而该项目看板上还没有未完成事项时，会收到一段用法提示，知道怎么用 `gilvt board` 记事项；看板筛选项末尾新增「＋ 添加项目」，直接在看板上选目录、写第一个任务，不用先进终端敲命令。
- 时间线里的 subagent 按状态显示图标（运行中 / 已完成 / 失败 / 中断），标题行带用时、步数和 token 数；展开后可看完整结果（Markdown，过长时先折叠，可「展开全部」）和它改过的文件，点文件用 Quick Look 在 gilvt 里预览。
- 右栏「过程」顶部新增 subagent 汇总：按状态计数（运行中 / 已完成 / 失败 / 中断 / 已停止），列出每个 subagent 的名字、当前步骤、用时和步数；已完成的折叠在「已完成 N 个」下。点一行，时间线滚到该 subagent 并展开。会话结束后仍未完成的 subagent 在汇总和时间线里都显示为「已停止（无结果）」。
- 项目看板：`gilvt board` 命令行记录任务与 change，⌘⇧B（视图菜单「项目看板」）线路图跨项目展示进展，站点详情显示正在做的会话，compact 后自动把当前项目的看板摘要交还给 Agent。线路图按项目分段、每个任务一条线，可按项目筛选、显示已放弃的，拖动站点换顺序或换任务；待做的站可「新建 Agent 开始做」；左栏项目分组与检查器显示看板进度。所有窗口共用一个看板标签，随布局保存与恢复；`[board] inject_context = false` 关闭注入。

### Changed

- 项目看板改为竖向布局（看板 v2）：顶部「正在进行」把所有进行中的站各画成一张卡片（项目、任务、完整标题、关联会话与「跳到会话」，按最近活动排序）；下面按项目分段，段头显示名称来源、路径和「完成 x / y · 进行中 z」，未完成的任务画成卡片网格（按宽度 1–3 列），站点竖排、标题完整换行，已完成的站折叠成「▸ ✓ 已完成 N 站」一行，点开再看；全部完成的任务收进段末默认折叠的「已完成的任务」。展开 / 折叠状态随布局保存。去掉了横向线路、横向滚动和标题两行截断；状态色、拖动排序（改为在卡片内上下拖、拖到别的任务卡）、悬停删除、确认与撤销都保留。右键菜单改为圆角卡片样式：顶部显示「#编号 标题」，状态项带状态色圆点、当前项浅底 + ✓，待做站可直接「新建 Agent 开始做」，删除单独一组并标红；站详情面板头部显示项目色圆点、面包屑与状态徽标，各分区改为带边框的小卡片。

### Fixed

- 主 session 等待 subagents 时左栏不再显示空闲或一直思考中，改为「等待 N 个 subagents」；干活时附带正在运行的 subagent 数。

## [0.7.0] - 2026-12-06

### Added

- gilvt keeps the Mac from idle-sleeping while Claude Code or Codex is working on a turn (thinking or running a tool), locally or over ssh, and lets it sleep again when they are idle. The display still sleeps and locks. On by default; turn it off on the Settings window's Agent page or with `[agent] prevent_sleep = false`.
- Drag tabs along the tab bar to reorder them: a tab dropped on another takes its place, and one dropped on the empty end of the bar moves to the end. The active tab stays active.

## [0.6.0] - 2026-11-25

### Changed

- Dropping a non-image file or a folder onto Claude Code inserts it as an `@` reference (`@/path/to/file`, quoted when the path has spaces), so Claude reads the file when you send the prompt. Images are inserted as before and still become attachments.
- Drops recognize Claude Code and Codex however they were started (through node, a wrapper such as ttadk, or a command name listed under `[agent]`), the same way the sidebar does; before, only programs named exactly `claude` or `codex` got the path instead of a preview.

### Fixed

- macOS Dictation and input methods showed nothing in Claude Code and Codex until the text was committed: the uncommitted text is now drawn at the agent's input caret even though the agent hides the terminal cursor.

## [0.5.1] - 2026-11-02

### Added

- Website: a guide in English and Chinese, “How to review what Claude Code and Codex changed”; the home page links the newer guides.
- Website: two guides in English and Chinese, “How to run Claude Code and Codex over SSH” and “How to get notified when Claude Code needs your input”.
- Website: the user guide has one page per topic (for example gilvt.com/docs/keyboard-shortcuts/), so each can be found and linked on its own; links to the old single page's sections still work.
- Website: a changelog page in English and Chinese (gilvt.com/changelog/), generated from this file, and an `llms.txt` summary for AI assistants.

### Changed

- Website: the home page demo is a 1.4 MB video instead of a 5.3 MB GIF, so the page loads faster.

### Fixed

- The mouse wheel in Claude Code scrolled through earlier prompts instead of the conversation after a full-screen program (such as Claude Code in fullscreen mode, vim or a dropped ssh) had exited without leaving the alternate screen. The shell prompt now returns the terminal to the main screen, so the next program has scrollback again.
- User guide: “Resume and manage sessions” in the contents went to the Monitor's chat section; the chat and command bar sections now belong to the Monitor. The install section starts with the download and Homebrew instead of building from source.

## [0.5.0] - 2026-10-14

### Added

- Claude Code / Codex started by another program in a gilvt pane — `ttadk claude`, `ttadk codex`, a script, a Makefile — is recognized like one you type: gilvt puts small shims for the agent commands first on the pane's PATH (only inside gilvt; no global config is changed). Calls whose input or output is not the terminal (`claude -p … | cat`) are left alone.
- When an agent in a pane could only be followed in lite mode because a wrapper bypassed gilvt (for example ttadk with Claude Code installed in `~/.local/bin`), or because the command you typed is not in the agent's command list, the inspector says why and offers a fix: copy the line for the wrapper's config, or add the command with one click.
- Settings (⌘,) has an Agent page: the command names gilvt recognizes for Claude Code and Codex, the command ⌘⇧N / ⌘⇧R type (e.g. `ttadk claude`), and where each name resolves — with a warning when ttadk would bypass gilvt.
- ⌘-clicking a file name in the inspector timeline of a session running on an ssh host opens that host's file in Quick Look (it used to say "Not available for remote panes yet").

### Changed

- `[agent] claude_launch` / `codex_launch` may now include arguments, e.g. `claude_launch = "ttadk claude"`: new and resumed sessions (⌘⇧N, ⌘⇧R) are typed as `ttadk claude …`. Only the first word must be a plain command name; a value with a space used to fall back to the default.

## [0.4.1] - 2026-10-14

### Fixed

- After a program that turned on mouse reporting died without turning it off (for example an ssh connection that dropped while Claude Code ran on the remote host), moving the mouse no longer types escape codes into the shell: gilvt's shell integration turns mouse reporting, focus reporting and the kitty keyboard flags off before each prompt (fish: mouse reporting only; fish manages the others itself).
- `gilvt ssh` to a host with `LocalForward` / `RemoteForward` (or `-L` / `-R`) no longer prints "bind: Address already in use" for every forwarding: the shared connection holds them, and the login, the remote helper's bridge and gilvt's own commands through it no longer ask for them again.

## [0.4.0] - 2026-10-14

### Added

- `gilvt ssh` works with Apple Silicon Macs as remote hosts, with the same features as Linux hosts: the remote helper installs (and asks before updating), agents in the remote shell show up in the sidebar, and `gilvt view` / `gilvt diff`, ⌘-click and editing work on the Mac's files. Intel Macs log in the plain way with a note.

### Changed

- The question to install or update the remote helper shows its real size instead of "about 4 MB".
- For an unsupported host the note names its system ("the remote host runs <os>, not supported yet") instead of "not Linux".
- On a host whose git cannot run (a Mac without the Command Line Tools), `gilvt diff` says so and suggests `xcode-select --install`.

## [0.3.0] - 2026-10-13

### Added

- SSH: `claude` and `codex` running in the remote shell of a gilvt ssh pane now appear in the sidebar like local
  ones: status, tab dots, notifications and jumping to an approval (`⇧⌘J`), the close confirmation, the
  inspector's timeline, and the sessions palette (`⇧⌘R`) with the remote host's history and resuming there.
  Agents inside remote tmux are not detected yet.
- SSH: in a gilvt ssh pane, `gilvt view`, `gilvt diff` and ⌘-click on a path preview the remote host's files in
  gilvt (a pinned preview follows changes on the host), and the built-in editor opens and saves them: a file changed
  on the host since it was opened brings up the usual reload / compare / overwrite bar, and saving while the
  connection is down keeps your changes unsaved and says so; changes made on the host while the connection was down
  are picked up when it comes back. The editor's header names the host (`devbox:~/repo/src`). A path that does not
  exist on the host says so, and one the host cannot look at (permission denied) says why.

### Changed

- SSH: after gilvt is upgraded, the first connection to a host that has an older remote helper installed now asks
  before updating it (it used to update silently); answer `n` to log in plain this time, `N` to never install
  on that host. `[remote] install = "always"` still updates without asking.

### Fixed

- `gilvt view --help` and `gilvt diff --help` print the usage instead of failing with an unknown option.

## [0.2.1] - 2026-10-09

### Fixed

- The English interface no longer shows Chinese: notifications, the close and quit confirmation, the
  terminal find bar, the file finder, previews, the editor's messages, the sessions palette, the inspector's
  configuration cards, theme warnings, the monitor's chat, cards and connection test, and what `gilvt ssh` prints
  in the terminal (the install question and why it logs in the plain way) were still in Chinese.
- In English, the monitor's chat answers and its ✦ summaries are written in English, and the quick questions
  send English.
- The New Agent panel showed its `⌘1 / ⌘2` hint twice, and monitor cards in English read "took" in Chinese.

## [0.2.0] - 2026-10-08

### Added

- Homebrew: `brew install --cask gilvt-wtj/gilvt/gilvt` installs gilvt and links the `gilvt` command.
- `⌘⇧T` (View → Move Pane to New Tab / Back) moves the focused pane, terminals included, out of its split
  into a tab of its own; pressing it again in that tab puts the pane back where it was.
- SSH: `ssh` to a Linux host from a gilvt pane installs a small remote helper (after asking once per host,
  or per `[remote] install`), loads gilvt's shell integration there, and shows the remote host and
  directory; files you ⌘-click or search in an ssh pane are no longer looked up on the Mac. Agent
  detection and remote file editing follow in later releases. Bypass with `command ssh` or `GILVT_SSH=0`.

### Changed

- The interface language now follows macOS when `config.toml` has no `language` key: Simplified Chinese
  when the Mac's first preferred language is Chinese, English otherwise. It used to always default to
  Simplified Chinese. Setting `language` (or picking one in Settings → Language) still overrides it.
- Website: added canonical and bilingual search metadata, an automatically generated sitemap,
  structured application data, focused coding-agent guides, Claude Code / Codex integration pages,
  and a build-time SEO and local-link check.

## [0.1.0] - 2026-10-08

First public release.

### Added

- Terminal: tabs, splits, true color, Kitty keyboard protocol, input methods, search, scrollback up to
  1,000,000 lines, shell integration for zsh / bash / fish (current directory and command marks), and
  workspace restore after quit or crash.
- Agent awareness for Claude Code and Codex: sidebar with every session and a "needs you" group, colored
  pane borders and tab dots, `⌘⇧J` to cycle waiting sessions, system notifications and Dock badge.
- Inspector: per-turn timeline (commands, edits, TODOs, sub-agents, failures) with jump-to-terminal, per-turn
  artifacts with a "this turn" diff, and a read-only summary of the agent's effective configuration.
- Session management: Session Center (`⌘⇧R`) to search, resume, rename, archive and clean up sessions,
  offline review queue, new agent launcher (`⌘⇧N`) with optional git worktree, detection of sessions in
  other terminal apps, and opt-in global hooks (`gilvt integrate`).
- Monitor (`⌘⇧O`): activity view of all sessions and terminals; optional AI summaries, read-only chat,
  a bottom command bar and a read-only MCP server (`gilvt mcp`) using the local `claude` / `codex` CLI.
- Quick Look for code, diffs, Markdown and Mermaid; `⌘P` file search; the `gilvt` CLI (`view`, `diff`).
- Built-in editor with syntax highlighting, safe saving and live preview.
- Interface language: Simplified Chinese (default) or English, switchable live in Settings → Language
  or with `language` in `config.toml`.
- Themes: 725 built-in themes plus user themes, light / dark pairs, and an Appearance page
  in the settings window (`⌘,`); settings are written back to `config.toml` with comments preserved.
- Automatic updates (Sparkle) for the downloaded app: checks `release.gilvt.com` in the background,
  downloads, and installs when you quit gilvt, so running agents are never interrupted; "Check for
  Updates…" in the app menu, and `[update] mode = "download" | "check" | "off"` in `config.toml`.

[Unreleased]: https://github.com/Gilvt-WTJ/gilvt/compare/v0.10.0...main
[0.10.0]: https://github.com/Gilvt-WTJ/gilvt/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/Gilvt-WTJ/gilvt/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/Gilvt-WTJ/gilvt/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/Gilvt-WTJ/gilvt/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/Gilvt-WTJ/gilvt/compare/v0.5.1...v0.6.0
[0.5.1]: https://github.com/Gilvt-WTJ/gilvt/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/Gilvt-WTJ/gilvt/compare/v0.4.1...v0.5.0
[0.4.1]: https://github.com/Gilvt-WTJ/gilvt/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/Gilvt-WTJ/gilvt/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/Gilvt-WTJ/gilvt/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/Gilvt-WTJ/gilvt/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/Gilvt-WTJ/gilvt/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/Gilvt-WTJ/gilvt/commits/v0.1.0
