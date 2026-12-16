# Board Station Recap Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A done station's detail panel shows a recap (input / output / conclusion) scoped to the station's own time window, with reviewable file diffs and a richer conclusion; panel text and inline fields no longer overflow; the notes section is renamed.

**Architecture:** The recap is built from data gilvt already has: the inspector's 「产物」 cards (`inspector::artifacts_model::ArtCard`, one per prompt + follow-ups, with files and a snapshot `CardRange`) filtered to the station window `[started, done]`. A multi-card window diffs first `before` → last `after` through the recorder's cached `diff`; file clicks reuse Quick Look's `open_range_files`. The conclusion is the agent's (now multi-line, Markdown) `done --note` plus gilvt facts (took, sessions, commits from `git log` in the window, file count). Pure model in `board/recap_model.rs`, drawn by `board/detail_view.rs`.

**Tech Stack:** Rust, gpui 0.2.2, gilvt-board, gilvt-snapshot, gilvt-fake-agent, GUI case runner (`tests/gui`).

**Spec:** `docs/superpowers/specs/2026-12-16-board-recap-design.md`

## Global Constraints

- Copy (zh / en), verbatim:
  - Sections: 「输入」/"Input", 「产出」/"Output", 「结论」/"Conclusion".
  - 「全部改动」/"All Changes"; 「查看完整会话 →」/"View Full Session →"; 「未记录结论」/"No conclusion recorded".
  - 「按整个会话统计」/"Counted over the whole session" (shown when the window cannot be isolated).
  - Notes title: 「备注（Agent 可见）」/"Notes (visible to agents)"; empty hint: 「写给 Agent 的要求或已定的决定，Agent 用 gilvt board 能读到」/"Requirements or decisions for the agent; agents read them with gilvt board".
  - Facts line: 「用时 {d} · {n} 个会话 · {k} 个提交」/"Took {d} · {n} sessions · {k} commits".
- Conclusion template given to agents (CLI help, board hook context, 「新建 Agent 开始做」 prompt): four sections `做了什么 / 关键决定（及原因） / 怎么验证的 / 遗留问题`, passed with `--note -` from stdin.
- No AI summarisation; session-center review page unchanged; doing stations get no recap.
- DebugState fields are add-only; `buttons.open_review` keeps its name and now points at 「查看完整会话 →」. Document every new field in `docs/debug-state.md`.
- CHANGELOG `## [Unreleased]`: Changed (recap, notes rename, structured conclusion) and Fixed (overflow, station files counted over the whole session).
- Feature work stays on branch `feature/board-recap` (this worktree).

## Review Focus

- A session that did two stations back to back: station 2's recap must not show station 1's prompts or files (Task 2 test `two_stations_in_one_session_split_by_window`; AK42).
- A station with no `started` event (marked done directly from todo): window falls back to first session link time; with neither, recap shows title/notes/conclusion and the 「按整个会话统计」 marker, never a panic (Task 2 test `no_start_event_falls_back_to_link_time`).
- Snapshots cleaned up or the project is not a git repo: output lists files without counts and file click shows the existing 「快照已清理」 note (Task 3 handles; Task 2 test `no_range_hides_counts`).
- A very long single-line conclusion / prompt / history text with no spaces (a URL or path): wraps inside the 340px panel (Task 1, AK40 asserts panel rect width unchanged).
- `done --note -` with empty stdin: rejected with an error, card not marked done (Task 4 test `done_note_stdin_empty_is_an_error`).

---

### Task 1: Overflow fixes and notes rename

**Files:**
- Modify: `crates/gilvt-app/src/board/detail_view.rs` (every text row: `min_w_0` + wrap; `section` children; history rows; head title; session card text)
- Modify: `crates/gilvt-app/src/board/view.rs:497-499` (`field_for`)
- Modify: `crates/gilvt-app/src/board/view.rs:~680` (「＋ 新任务」 head) and the 「＋ 加一站」 site
- Modify: `crates/gilvt-app/src/sidebar/rename.rs` (`RenameField`)
- Modify: `crates/gilvt-app/src/workspace/board.rs:335` (notes field placeholder)
- Test: `crates/gilvt-app/src/board/detail_model_tests.rs` (copy only), GUI case AK40/AK41 in Task 6

**Interfaces:**
- Produces: `RenameField::set_wrap(&mut self, wrap: bool)`; when `wrap`, the field renders with `whitespace_normal` + `w_full`, no `whitespace_nowrap`, and grows in height; ⏎ still submits, text stays one logical line.

- [ ] **Step 1:** Add `wrap: bool` (default false) to `RenameField` with `set_wrap`; render branch as above. Existing sidebar uses stay unchanged.
- [ ] **Step 2:** `field_for` returns `div().w_full()`; in the project head, when the `AddTask` field is active render it as a separate full-width row under the head instead of inside it; same for `AddStation`. Call `set_wrap(true)` where `board_begin_edit` creates the field for `AddTask`, `AddStation` and `Notes`.
- [ ] **Step 3:** In `detail_view.rs` give every text-bearing child `min_w_0()` and remove `flex_wrap` rows whose text segment is not itself wrappable: history row becomes `time + label` on one line and `text` + session link in a second wrapping `div().min_w_0()`. File path rows keep ellipsis and get a tooltip with the full path (`.tooltip(...)` as used elsewhere in the app; grep `tooltip(` for the helper).
- [ ] **Step 4:** Rename notes section title and empty hint to the Global Constraints copy in `detail_view.rs:350` and `workspace/board.rs:335`; update doc comments in `board/mod.rs:419` and `debug_state/mod.rs:506`.
- [ ] **Step 5:** `cargo test -p gilvt-app board::` — PASS; `cargo build -p gilvt-app` — no warnings.
- [ ] **Step 6:** CHANGELOG Fixed entry for overflow; Changed entry for the rename. Commit `board: wrap detail text, full-width inline fields, rename notes`.

### Task 2: Recap model (pure)

**Files:**
- Create: `crates/gilvt-app/src/board/recap_model.rs`, `crates/gilvt-app/src/board/recap_model_tests.rs`
- Modify: `crates/gilvt-app/src/inspector/artifacts_model.rs` (`ArtCard` gets `pub started_at: Option<SystemTime>` and `pub prompt: String` — full lead prompt; set in `tasks.rs:~218` from `lead.started()` and the lead turn's `prompt`; follow-up full prompts in `pub follow_up_prompts: Vec<String>`)
- Modify: `crates/gilvt-app/src/board/mod.rs` (`mod recap_model;`)

**Interfaces:**
- Consumes: `gilvt_board::CardDetail` (`events`, `card.sessions` with link `at`), `ArtCard`.
- Produces:
```rust
pub struct Window { pub from: SystemTime, pub to: SystemTime }
pub fn station_window(d: &CardDetail) -> Option<Window>; // started (else first non-"created" link) → last done
pub struct RecapPrompt { pub at: SystemTime, pub text: String }
pub struct RecapFile { pub path: String, pub abs: PathBuf, pub added: u32, pub removed: u32 }
pub enum RecapOutput {
    Files { files: Vec<RecapFile>, range: Option<CardRange>, counts_hidden: bool },
    Computing,                       // multi-card net diff not in yet
    WholeSession(Vec<RecapFile>),    // no window: today's behaviour, marked 「按整个会话统计」
}
pub struct Recap { pub prompts: Vec<RecapPrompt>, pub output: RecapOutput, pub conclusion: Option<String>, pub facts: Facts }
pub struct Facts { pub took: Option<Duration>, pub sessions: usize, pub commits: Vec<String> /* "abc1234 subject" */, pub files: usize }
pub fn build_recap(d: &CardDetail, cards: &[(SessionRef, Vec<ArtCard>)], diff: DiffFn, commits: &[String]) -> Recap;
```
- Card selection: a card belongs to the window when `started_at ∈ [from - 30s, to]` (`SAME_TURN_SLACK_MS`). One card → its files and `range`. Several cards of one repo → `CardRange { before: oldest.range.before, after: newest.range.after, label: "本站", scope: "这一站" }` and files from `diff(&range)` (None → `Computing`); cards across sessions merge files by path summing counts, `range: None`.

- [ ] **Step 1: Write failing tests** in `recap_model_tests.rs`:
  - `two_stations_in_one_session_split_by_window`: one session, cards at t=100 ("do A", a.txt) and t=300 ("do B", b.txt); station events started 250 / done 400 → `prompts == ["do B"]`, output files `["b.txt"]`.
  - `no_start_event_falls_back_to_link_time`: no `started`, link at 250 → same result as above.
  - `no_range_hides_counts`: card without `range` → `Files { counts_hidden: true, range: None }`.
  - `multi_card_window_uses_net_diff`: two cards in window, `diff` returns `Some(Ok(vec![change "a.txt" +3 −1]))` → files `[a.txt +3 −1]` and range before=card1.before, after=card2.after; `diff` returns `None` → `Computing`.
  - `no_window_is_whole_session`: no events and no links → `WholeSession`.
  - `facts_count_sessions_and_files`: two linked sessions (one "created" role excluded) → `facts.sessions == 1`.
- [ ] **Step 2:** `cargo test -p gilvt-app recap_model` — FAIL (module missing).
- [ ] **Step 3:** Add the `ArtCard` fields (update `artifacts_model_tests.rs` constructors), implement `recap_model.rs`.
- [ ] **Step 4:** `cargo test -p gilvt-app recap_model artifacts_model` — PASS.
- [ ] **Step 5:** Commit `board: station recap model scoped to the station window`.

### Task 3: Recap in the detail panel

**Files:**
- Modify: `crates/gilvt-app/src/board/detail_model.rs` (`DetailBody::Done` becomes `Done { recap: Recap }`; drop the old `conclusion/took/files` fields and `files` closure param in favour of `cards: &dyn Fn(&SessionRef) -> Vec<ArtCard>`, `diff`, `commits`)
- Modify: `crates/gilvt-app/src/workspace/board.rs` (`board_detail`: replace `session_files` with `build_artifacts_for(..).cards`; new `board_open_recap_file(&mut self, board: PaneId, file: usize, window, cx)` and `board_open_recap_all(...)` calling a `pub(crate)` version of `Workspace::open_range_files` from `workspace/inspector.rs:449`; commits via a per-card cache `BoardPane.recap_commits: HashMap<CardId, Vec<String>>` filled on selection by a background `git -C <project_dir> log --since=@<from> --until=@<to> --format="%h %s"` (non-git / error → empty))
- Modify: `crates/gilvt-app/src/board/detail_view.rs` (Done body: three `section`s 「输入」「产出」「结论」 + 「查看完整会话 →」 link; remove 「用时」 section; conclusion rendered with the app's Markdown renderer — `crate::markdown`, find the element used by the preview for inline Markdown)
- Modify: `crates/gilvt-app/src/board/detail_model_tests.rs`

**Interfaces:**
- Consumes: Task 2 `build_recap`, `Recap`, `RecapOutput`.
- Produces: element ids / `RectId`s `BoardRecapInput`, `BoardRecapOutput`, `BoardRecapConclusion`, `BoardRecapFile(usize)`, `BoardRecapAll`; `RectId::BoardDetailReview` moves to the 「查看完整会话 →」 link.

- [ ] **Step 1:** Update `detail_model_tests.rs` done-station tests to expect `Done { recap }` (title/notes untouched; conclusion `None` → view shows 「未记录结论」). Run — FAIL.
- [ ] **Step 2:** Implement model + workspace wiring; prompts show two lines collapsed, click toggles (`BoardPane.recap_open: HashSet<usize>`); file row click → `board_open_recap_file`; `Computing` shows 「净改动还在计算」 (existing string); `WholeSession` shows the 「按整个会话统计」 marker; facts line under the conclusion.
- [ ] **Step 3:** `cargo test -p gilvt-app board::` — PASS. Delete the now-unused `session_files`.
- [ ] **Step 4:** Commit `board: recap card on done stations with reviewable diffs`.

### Task 4: Structured conclusion from agents

**Files:**
- Modify: `crates/gilvt-cli/src/board.rs` (`status` closure: `--note -` reads stdin, trimmed; empty → `Err("结论为空")`; HELP text and the CLAUDE.md snippet line use the four-section template)
- Modify: `crates/gilvt-app/src/board/detail_model.rs:234` (「继续看板」 prompt) and its test strings in `detail_model_tests.rs:115,119`
- Modify: the board hook context text (grep `board done` in `crates/gilvt-app/src/board/requests.rs` / hook builder) to the same template
- Test: `crates/gilvt-cli/src/board.rs` tests module

- [ ] **Step 1: Failing tests:** `done_note_from_stdin` (`["done","5","--note","-"]`, stdin "做了什么\n- x\n" → `SetStatus{ note: Some("做了什么\n- x") }`), `done_note_stdin_empty_is_an_error` (stdin "  \n" → Err containing "结论为空"), `help_names_the_four_sections` (HELP contains "关键决定").
- [ ] **Step 2:** Run `cargo test -p gilvt-cli board` — FAIL. Implement. Run — PASS.
- [ ] **Step 3:** Update prompt/hook wording; fix expectations in `detail_model_tests.rs`; `cargo test -p gilvt-app board::` — PASS.
- [ ] **Step 4:** CHANGELOG Changed entry. Commit `board: agents write a structured multi-line conclusion`.

### Task 5: DebugState

**Files:**
- Modify: `crates/gilvt-app/src/debug_state/mod.rs` (`BoardDetailDebug` add `recap: Option<BoardRecapDebug>`), `debug_state/rects.rs` (new RectIds), `workspace/debug.rs` (fill it), `debug_state/tests.rs`, `docs/debug-state.md`

**Interfaces:**
```rust
pub struct BoardRecapDebug {
    pub prompts: Vec<String>,          // full prompt texts in the window, oldest first
    pub files: Vec<BoardRecapFileDebug>,
    pub whole_session: bool,           // 「按整个会话统计」 shown
    pub computing: bool,
    pub conclusion: Option<String>,
    pub commits: usize,
    pub rect_input: Option<Rect4>, pub rect_output: Option<Rect4>, pub rect_conclusion: Option<Rect4>,
    pub rect_all: Option<Rect4>,
}
pub struct BoardRecapFileDebug { pub path: String, pub added: u32, pub removed: u32, pub rect: Option<Rect4> }
```
- [ ] **Step 1:** Add a serialisation test in `debug_state/tests.rs` asserting the JSON keys above for a done detail. Run — FAIL. Implement. Run — PASS.
- [ ] **Step 2:** Document fields in `docs/debug-state.md` (version unchanged: additions only). Commit `debug: board recap fields`.

### Task 6: Acceptance cases

**Files:**
- Create: `crates/gilvt-fake-agent/scenarios/board-two-stations.toml` — prompt `继续看板 #{card}`; exec `gilvt board start {card}`; Write `{cwd}/a.txt` (with `writes`); exec `gilvt board done {card} --note -` fed by `printf` heredoc (four sections); idle; prompt `继续看板 #{card2}`; start; Write `{cwd}/b.txt`; done with note; idle. (`{card2}`: follow how `board-continue` substitutes `{card}` from the prompt; the second prompt supplies its own id.)
- Modify: `crates/gilvt-fake-agent/tests/scenarios.rs:242` (add `"board-two-stations"`), `crates/gilvt-fake-agent/tests/gui_scenarios.rs` (a replay test asserting both `board done` steps run)
- Modify: `docs/compat-checklist.md` AK section, append:
  - AK40 长标题 / 结论 / 经过文字在详情面板内换行，面板宽度不变 → `tests/gui/cases/AK/AK40.md`
  - AK41 「＋ 新任务」输入框占满一行，长文字换行可见，⏎ 提交 → AK41.md
  - AK42 一个会话连做两站，第二站回顾里只有第二站的消息与文件，结论四段可见、`commits` 字段存在 → AK42.md
  - AK43 点回顾里的文件打开 Quick Look diff；「全部改动」打开第一份 → AK43.md
  - AK44 备注标题为「备注（Agent 可见）」，空白提示文字正确 → AK44.md
- Create: `tests/gui/cases/AK/AK40.md` … `AK44.md` in the AK39 format (`requires: sandbox`, `checklist:`, `scenarios:`), asserting via `windows[0].board.detail.recap.*` and `rect(...)` only.

- [ ] **Step 1:** Scenario + fake-agent tests: `cargo test -p gilvt-fake-agent` — PASS.
- [ ] **Step 2:** Checklist rows and case files; `tests/gui/selftest.sh` — PASS. Because this touches DebugState and fake agent: `tests/gui/selftest.sh --repeat 20` — PASS (stop at first failure, keep the round).
- [ ] **Step 3:** `cargo test` (workspace) — PASS. Commit `test: board recap acceptance cases`.
- [ ] **Step 4:** Ask the user before running GUI acceptance (gilvt-acceptance skill, takes foreground); after it, clean up per CLAUDE.md (sandbox down, throwaway `CARGO_TARGET_DIR`, `df -h ~` in the hand-off).
