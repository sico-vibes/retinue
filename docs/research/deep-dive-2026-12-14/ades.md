# Other open-source agent desktops: deep dive, 14 December 2026

A second, deeper pass over open-source agent environments (ADEs) other than T3 Code, for bug fixes
and features Retinue should adopt. Read-only research: nothing was built, run, committed or pushed.

**Window:** 15 September to 14 December 2026 (90 days). The previous file,
[`../ade-watch/2026-12-13.md`](../ade-watch/2026-12-13.md), covered roughly 14 October to 13 December,
so this pass also reads the extra month (15 September to 14 October) and the four projects that file
skipped.

**Evidence key**

- **[V]** I read Retinue's source this session, in `D:\Basem's\Coding\Retinue-retinue\research-lane-b-of-three-running`
  (main at `cfd8500f`, 14 December), cited as `path:line`. The 13 December file read `C:\fx24` at
  `65093ed0`, so its line numbers can be one commit older than mine.
- **[PR]** I read the pull request or issue body this session.
- **[T]** The title only.
- **Guess** marks my inference where the code does not settle it. Nothing below was reproduced on a
  live install; every bug verdict is "from the code" unless it says otherwise.

**Licence note:** every repository below is read for ideas. No code was copied. OpenBot
(`nightly-labs/openbot`, PolyForm Noncommercial) is not in this pass at all.

## What this adds to the 13 December file

That file's ten items stand and are not repeated. This pass adds:

1. **Three projects it did not read at all** — OpenHands, goose and Sculptor — plus Vibe Kanban's
   full 90 days rather than its single worktree item. It also re-reads Monocode's 15 September to
   14 October month, which the 60-day window cut off.
2. **Its closed-issue blind spot.** The 13 December file says plainly that closed issues were not
   reviewed. This pass read about 1,900 closed issues across nine repositories (four capped at 400),
   which is where the quadratic replay, the IME-Enter bug and the stale-permission-after-reconnect
   bug came from.
3. **Retinue verdicts where it said "not checked":** the tool-output cap, the `git` version floor,
   and the window between an ACP update and its session.

### Settled from the 13 December file's open questions

| Open question there | Answer here | Evidence |
|---|---|---|
| Does a large tool output freeze the window (Vibe Kanban [#3461](https://github.com/BloopAI/vibe-kanban/pull/3461))? | No. Tool rows are capped where they are written: 4,000 characters of detail, 64 KB per row, and the clip keeps the *start* and says how much was dropped | `crates/retinue-storage/src/lib.rs:9911-9931`, `:7695`, `:7713-7714` [V] |
| Does the OAuth callback page reflect a parameter (Vibe Kanban [#3525](https://github.com/BloopAI/vibe-kanban/pull/3525))? | No. All five responses serve one of two constant pages, so nothing from the request line is echoed. The reply carries `Cache-Control: no-store` but no CSP — worth adding as hardening, not a hole | `crates/retinue-daemon/src/connectors_oauth.rs:615-619`, `:656-675` [V] |
| Is there a git version floor? | Only implicitly: revert needs 2.23 (`git restore`). No `--end-of-options` is used, so Apple's git 2.39 and Ubuntu 22.04's git work; the floor is undocumented in Settings | `crates/retinue-daemon/src/git_ops.rs:284`; 0 matches for `end-of-options` under `crates` [V] |
| Can an ACP update arrive before its session exists? | It can, and it is handled: the route is registered *before* `session/load`, with a comment saying why | `crates/retinue-adapter-acp/src/lib.rs:1891-1895` [V] |

## Repositories scanned

| Repository | Merged PRs read | Coverage | Closed issues read | Releases in window | State |
|---|---|---|---|---|---|
| `OpenHands/OpenHands` | 1,000 (cap) | 7 Oct – 14 Dec, plus keyword search back to 15 Sep | 418 bug-labelled | 40 (v1.19.0 → v1.54.0) | very active |
| `aaif-goose/goose` (was `block/goose`) | 532 | 15 Sep – 11 Dec, complete | 400 (cap) | 20 (v1.50.1 → v1.63.0) | very active |
| `zed-industries/zed` | 1,000 (cap) | 5 Oct – 14 Dec, plus keyword search | 400 (cap) | 39 (→ v1.32.0) | very active |
| `anomalyco/opencode` | 1,000 (cap, 10 days only) + keyword search | 4 – 14 Dec by list; 15 Sep – 4 Dec by keyword | 400 (cap) | 45 | very active |
| `hardbeat920/monocode` | 255 | 15 Sep – 12 Nov, complete | 169 | 40 (→ 0.16.0-preview.14) | dormant since 12 Nov |
| `imbue-ai/sculptor` | 95 | 16 Sep – 14 Dec, complete | all 2 | 9 (→ v0.51.0rc2) | daily |
| `BloopAI/vibe-kanban` | 43 | 15 Sep – 5 Dec, complete | 60 | 3 (→ v0.1.48) | slowing |
| `smtg-ai/claude-squad` | 1 | whole window | 11 | none | dormant since 13 Nov |
| `winfunc/opcode` (Claudia) | 2 | whole window | 2 | none | dormant since 6 Nov |
| `stravu/crystal` | 0 | — | — | — | renamed Nimbalyst, last push 26 Feb 2026 |
| `Dimillian/CodexMonitor` | 0 | — | — | — | last push 26 Mar 2026 |

`different-ai-studio/teamclu` (129 stars, daily) was also opened: it is a team-chat product with an
agent workspace bolted on, and nothing in its window maps onto Retinue. `subicura/purplemux` (a
web terminal multiplexer, last push 16 Nov) was scanned and skipped for the same reason.

## Top 10, ranked by value

### 1. A finished step can fall back to "running" — mostly in Retinue

- **Their fix:** Monocode [#391](https://github.com/hardbeat920/monocode/pull/391), 24 Sep [T]:
  ignore tool-progress updates that arrive after the tool ended.
- **Retinue:** `crates/retinue-daemon/src/turn_events.rs:603-612`. Every `AgentEvent::ToolUpdated`
  is written with `state: "running"` and no check of what the row already is. The storage guard in
  `crates/retinue-storage/src/lib.rs:7676-7690` only looks at *the turn*: if the turn has ended it
  pins the state, and otherwise it keeps `"running"`. So a `tool_call_update` with any non-terminal
  status (`pending`, `in_progress`) arriving after `completed` flips the row back to a spinner and
  drops `completedAt` (it is only set on terminal states, `:7712`), until the turn ends and the
  sweep corrects it. ACP emits exactly that shape: `crates/retinue-adapter-acp/src/lib.rs:1674-1680`
  sends `ToolUpdated` for anything that is not `completed | failed` [V].
- **Verdict:** has the bug (likely; needs one wire fixture with a late `in_progress` update). The
  ugly case is a row that reads "Running" beside an answer that already arrived.
- **How hard:** S, backend. Keep the terminal state, `completedAt` and the existing `detail.output`
  when the row is already terminal.

### 2. Worktree file stats parse git's human format — in Retinue

- **Their fix:** Monocode [#815](https://github.com/hardbeat920/monocode/pull/815), 13 Oct [T]: read
  quoted diff paths literally. [#465](https://github.com/hardbeat920/monocode/pull/465), 27 Sep [T]:
  keep diff paths correct in nested worktrees. Vibe Kanban
  [#3447](https://github.com/BloopAI/vibe-kanban/pull/3447), 17 Sep [T]: stderr and stdout were
  swapped in git error text.
- **Retinue:** `crates/retinue-daemon/src/worktree.rs:205-221` runs `ls-files` and
  `diff --numstat <base>` with no `-z` and splits on newlines and tabs. Git quotes any path with a
  non-ASCII character (`core.quotepath` is on by default) and collapses a rename into
  `old => new`, so the key in `counts` never matches the unquoted path in `files`: the file shows
  with no `+/−` count, and a path containing a newline becomes two rows. Every other git reader in the
  daemon already uses `-z` — `crates/retinue-daemon/src/repository.rs:77`, `git_ops.rs:132`,
  `review_scopes.rs:208` — so this is one stale reader, not a house style [V].
- **Verdict:** has the bug (low severity, and it is exactly the case a Windows owner with a
  `Documenten` or `设计` folder hits).
- **How hard:** S, backend. `--numstat -z` plus a rename-aware key, as `repository.rs` already does.

### 3. No floor on the agent CLI's version, so a rejected CLI reads as a failed turn

- **Their fix:** Vibe Kanban [#3509](https://github.com/BloopAI/vibe-kanban/pull/3509), 29 Nov [T]:
  a hardcoded old `@anthropic-ai/claude-code` version that current models reject; and
  [#3499](https://github.com/BloopAI/vibe-kanban/pull/3499), 15 Nov [PR], where a *pinned* Codex
  0.124.0 was blocked on macOS because OpenAI revoked its signing certificate. Orca
  [#67293](https://github.com/stablyai/orca/pull/67293), 13 Dec [T]: silent Codex and Antigravity
  downloads can take 30 minutes, so an update needs its own timeout and message.
- **Retinue:** `crates/retinue-daemon/src/agent_install.rs:12-14` "downloads a pinned,
  digest-checked build … and launches it by path", and nothing anywhere states a minimum version —
  greps for `MIN_`, `min_version`, `too old`, `unsupported version` across
  `crates/retinue-runtime` and `agent_install.rs` find none [V]. So a model that refuses an old CLI
  surfaces as an ordinary failed turn with the provider's text, and the owner has to guess that
  "Update all" is the fix.
- **Verdict:** has the gap (the behaviour is by design, but the failure is opaque).
- **How hard:** M, backend plus one line in the failure card. Check a per-provider floor before a
  turn; on a provider error that matches a known "upgrade the CLI" shape, turn it into the existing
  update notice instead of a red turn.

### 4. The Windows self-update: finish after the app quits, and keep the owner's PowerShell out of it

- **Their fix:** goose [#13423](https://github.com/aaif-goose/goose/pull/13423), 12 Nov [T]: finish
  Windows ZIP updates after the app quits. [#13675](https://github.com/aaif-goose/goose/pull/13675),
  20 Nov [T]: stop PowerShell 7's module path breaking Windows update extraction. goose also shipped
  its first NSIS installer in this window ([#12869](https://github.com/aaif-goose/goose/pull/12869),
  15 Oct [T]).
- **Retinue:** the Windows bundle is NSIS with updater artifacts
  (`apps/desktop/src-tauri/tauri.conf.json:64-84`) [V]. Tauri's plugin normally handles the
  after-quit step, so this may already be right — but the two failure shapes are worth one test each,
  because both leave the app unable to start rather than merely not updating: a file held open when
  the installer runs, and an inherited `PSModulePath` if any shell step is added later.
- **Verdict:** can't tell without a real install; cheap to settle.
- **How hard:** M, installer. One end-to-end install on a machine with PowerShell 7 and a user
  profile that holds the app open, then a note in the release checklist.

### 5. HTML conversation export with a viewer

- **Their feature:** goose [#11977](https://github.com/aaif-goose/goose/pull/11977), 1 Oct [T]: an
  HTML session export with an interactive viewer.
- **Retinue:** export is Markdown only — `apps/desktop/src/tauri.ts:47-55`, `writeMarkdownExport` —
  so a shared transcript loses the foldable tool rows, the plan card and the diff colouring that the
  window draws [V].
- **Verdict:** missing (a gap, not a bug).
- **How hard:** M, frontend. One self-contained HTML file with inline CSS and a tiny script; no new
  egress, and it can reuse the existing export dialog's selection token.

### 6. Edit and resend the last owner message

- **Their feature:** Monocode [#261](https://github.com/hardbeat920/monocode/pull/261), 22 Sep [T]:
  edit-and-resend for the latest user message across harnesses.
- **Retinue:** the message menu offers Retry (`App.tsx:3896`, `canRetry` on the latest assistant
  message) but no edit of one's own message [V]. Today a typo costs a whole new turn and a second
  copy of the brief in context.
- **Verdict:** missing.
- **How hard:** M, frontend. It is a rewrite prompt plus a resend, so it needs the same "stop then
  send" ordering as `stopAndSendQueued` (`App.tsx:2822`) rather than a parallel path.

### 7. Per-project notification mute, and toasts that name the ask

- **Their feature:** Monocode [#242](https://github.com/hardbeat920/monocode/pull/242), 15 Sep [T]:
  per-project notification categories and timed mute. OpenCode
  [#65325](https://github.com/anomalyco/opencode/pull/65325), 4 Dec [T]: say what a Windows toast
  asks and take it back once handled; [#65421](https://github.com/anomalyco/opencode/pull/65421),
  4 Dec [T]: close the oldest toast when the cap evicts it; [#65319](https://github.com/anomalyco/opencode/pull/65319),
  4 Dec [T]: flash the taskbar button for requests that wait on you.
- **Retinue:** the level is per bot, not per project — `notificationAllowed(agent.notificationLevel,
  …)` at `apps/desktop/src/ui/App.tsx:990` — and `flashMainWindow()` runs on approval (`:994`) [V].
  With a dozen bots on four projects, "quiet this project until 6pm" has no home.
- **Verdict:** missing the per-project scope; the taskbar flash already exists, and the toast's text was not read.
- **How hard:** S, frontend plus one settings key.

### 8. An off-screen agent pointer and an "agents here" board

- **Their feature:** Sculptor [#561](https://github.com/imbue-ai/sculptor/pull/561), 9 Dec [T]:
  point to off-screen agents that need you, and add an Agents in Workspace board. Monocode
  [#536](https://github.com/hardbeat920/monocode/pull/536), 30 Sep [T]: one row per background
  sub-agent.
- **Retinue:** sub-agent rows exist (`crates/retinue-daemon/src/antigravity_children.rs`), and the
  sidebar carries a needs-you dot, but with several projects open there is no way to see, at a
  glance, which bot on which project is blocked [V, partly].
- **Verdict:** missing.
- **How hard:** M, frontend.

### 9. Dictation: live words at the caret, send while dictating, a CPU-only model

- **Their feature:** Sculptor [#553](https://github.com/imbue-ai/sculptor/pull/553), 6 Dec [T] and
  [#556](https://github.com/imbue-ai/sculptor/pull/556), 7 Dec [T]. OpenHands
  [#20178](https://github.com/OpenHands/OpenHands/pull/20178), 5 Dec [T]: skip Web Speech dictation
  inside the desktop app, which is the same trap Retinue avoids by owning `retinue-speech`.
- **Retinue:** `crates/retinue-speech` exists and the Settings surface offers it; what the ADEs added
  this window is the *streaming* half — text appearing at the caret as you speak, and sending without
  closing the microphone [V, partly].
- **Verdict:** behind on the interaction, not on the engine.
- **How hard:** L, both. It needs partial transcripts through the event stream and a composer that
  can submit without a focus change.

### 10. An empty plan update wipes the plan card

- **Their fix:** Zed [#66765](https://github.com/zed-industries/zed/pull/66765), 10 Nov [T]: keep an
  empty plan from hiding the visible plan (follow-up to its ACP plan support,
  [#66345](https://github.com/zed-industries/zed/pull/66345), 6 Nov [T]).
- **Retinue:** `crates/retinue-daemon/src/turn_events.rs:642` says the task list "is the turn's own,
  replaced whole on every" update, and `crates/retinue-adapter-acp/src/lib.rs:1671-1673` maps an
  empty `entries` array to an empty plan [V]. A provider that sends `plan` with no entries at the
  start of a turn (or clears it while work continues) empties the card the owner is reading.
- **Verdict:** has the behaviour; whether it is wrong depends on the provider. Zed decided a plan
  that arrives empty must not clear a non-empty one.
- **How hard:** S, frontend or daemon. Ignore an empty plan while a plan card for the same turn is
  live, and clear only at turn end.

## Grouped findings

### Provider CLIs and protocols

| Item | Date | Retinue today | Verdict |
|---|---|---|---|
| goose [#13043](https://github.com/aaif-goose/goose/pull/13043) [T] fail `session/prompt` when a turn ended on an error | 21 Oct | `TurnCompleted` is only sent for a non-error `result` (`crates/retinue-adapter-claude/src/lib.rs:685-718`, and the same shape in ACP) | safe |
| goose [#11403](https://github.com/aaif-goose/goose/pull/11403) [T] cancel elicitation on incomplete input | 22 Sep | ACP elicitation answers are matched by key `elicitation:<thread>:<request>` (`crates/retinue-adapter-codex/src/lib.rs:422-426`); a close cancels the card | safe |
| goose [#13980](https://github.com/aaif-goose/goose/pull/13980) [T] key thinking cleanup and session resume on provider and model | 11 Dec [PR: "Fixes #13962"] | A mode or model change relaunches and resumes the same provider session (`crates/retinue-daemon/src/phase2a_tests.rs:2024-2030` asserts the resume) | can't tell — no report either way; worth a test with a model switch mid-thread |
| goose [#13946](https://github.com/aaif-goose/goose/pull/13946) [T] preserve tool errors across session reloads | 2 Dec | tool rows store `state` in `tool_calls.state` (`crates/retinue-storage/src/lib.rs:7715`) and reload from it | safe |
| goose [#13958](https://github.com/aaif-goose/goose/pull/13958) [T] honour disabled extensions on session resume | 2 Dec | MCP servers are re-sent on `session/load` from the conversation's own config (`crates/retinue-adapter-acp/src/lib.rs:1900`) | safe |
| goose [#12173](https://github.com/aaif-goose/goose/pull/12173) [T] warn about keyring hangs in unattended ACP environments | 29 Sep | Windows Credential Manager; Linux file fallback with the keyring preferred (`AGENTS.md`, 17 Nov amendment) — a hung Secret Service is not bounded by anything visible here | can't tell |
| Vibe Kanban [#3496](https://github.com/BloopAI/vibe-kanban/pull/3496), [#3489](https://github.com/BloopAI/vibe-kanban/pull/3489) [T] set model, reasoning, mode and permissions over ACP; run agents from the ACP registry | 10 Nov | Retinue sets model and mode per session (`set_session_permissions`, `router.rs:689`); no ACP registry | idea only |
| OpenCode [#66631](https://github.com/anomalyco/opencode/pull/66631) [T] a batch of ACP fixes | Dec | Retinue's ACP client is its own (`crates/retinue-adapter-acp`) | N/A — provider side |
| OpenCode [#64884](https://github.com/anomalyco/opencode/pull/64884) [T] respect repository line endings and symlinks in git diffs | Nov | Retinue builds synthetic diff headers with `\n` (`git_ops.rs:172`, `repository.rs:346`) and reverse-applies saved diffs (`experiments.rs:148`) | can't tell — a CRLF working tree is the case to try |
| Vibe Kanban [#3521](https://github.com/BloopAI/vibe-kanban/pull/3521) [T] treat UTF-16 tool output as binary | 1 Dec [PR: closes #2166] | tool rows are capped at write time: `DETAIL_TEXT_LIMIT` 4,000 chars, `TOOL_ROW_BYTES` 64 KB, `clip_text` keeps the head (`crates/retinue-storage/src/lib.rs:9911-9931`) | safe, and ahead — OpenCode #63272 asks for exactly "show the start" |

### Sessions and resume

| Item | Date | Retinue today | Verdict |
|---|---|---|---|
| OpenHands [#19316](https://github.com/OpenHands/OpenHands/pull/19316) [T] show Stop while an ACP turn runs after a fresh connect | 5 Nov | busy comes from the daemon snapshot: `selectedSession.state` (`apps/desktop/src/ui/App.tsx:3258`) | safe |
| OpenHands [#19400](https://github.com/OpenHands/OpenHands/pull/19400), [#19603](https://github.com/OpenHands/OpenHands/pull/19603) [T] place resumed sessions after UTC history; read resume timestamps as UTC | 5–10 Nov | stored as RFC3339 UTC (`Utc::now().to_rfc3339_opts`), rendered with `new Date` | safe |
| OpenHands [#19249](https://github.com/OpenHands/OpenHands/pull/19249) [T] show clear session startup and resume details | 2 Nov | the window already carries a resume note (`resumeNote` in `App.tsx:3805`) | have it |
| Zed [#65841](https://github.com/zed-industries/zed/pull/65841) [T] preserve input through ACP reconnect and replay | 19 Oct | drafts live in a store outside the transcript (`apps/desktop/src/ui/draftStore.ts`, imported at `App.tsx:133`) | safe |
| Zed [#65822](https://github.com/zed-industries/zed/pull/65822), [#65339](https://github.com/zed-industries/zed/pull/65339) [T] preserve ACP updates that arrive before a session exists | Oct | the route is registered before `session/load` exactly for this reason (`crates/retinue-adapter-acp/src/lib.rs:1891-1895`) | safe, and the comment says why |
| Zed [#66061](https://github.com/zed-industries/zed/pull/66061), [#66064](https://github.com/zed-industries/zed/pull/66064) [T] treat replayed ACP subagent state as history | 24 Oct | replayed history is dropped from the event stream while `loading_history` is set (`crates/retinue-adapter-acp/src/lib.rs:644-650`) | safe |
| OpenCode [#65120](https://github.com/anomalyco/opencode/pull/65120) [T] recover child session permissions after reconnect | Dec | pending cards come from the database: `st.db.permissions_pending(session)` (`router.rs:719`), surfaced as `snapshot.permissions` | safe, and ahead |
| OpenCode [#66035](https://github.com/anomalyco/opencode/pull/66035) [T] keep loaded history when the transcript is read again | Dec | `mergeHydratedSession` prefers live rows and merges by sequence (`App.tsx:4253-4279`) | safe |
| goose [#13190](https://github.com/aaif-goose/goose/pull/13190) [T] keep session load on its replay fast path when stopped | 30 Oct | replay is paged and applied between paints (`App.tsx:1239-1250`) | safe |
| claude-squad [#266](https://github.com/smtg-ai/claude-squad/issues/266) [T] prompt sent before the CLI is ready is lost | closed 30 Nov | prompts are JSON lines on the child's stdin, so they buffer in the pipe | safe |
| Vibe Kanban [#3519](https://github.com/BloopAI/vibe-kanban/pull/3519) [T] unpin Claude Code | 29 Nov | Retinue pins by design (`agent_install.rs:12`) and offers "Update all" | see Top 10 item 3 |

### Worktrees and git

| Item | Date | Retinue today | Verdict |
|---|---|---|---|
| Monocode [#465](https://github.com/hardbeat920/monocode/pull/465) [T] diff paths relative to nested worktrees | 27 Sep | see Top 10 item 2 | bug |
| Sculptor [#515](https://github.com/imbue-ai/sculptor/pull/515) [PR] `git checkout --end-of-options` fails before git 2.43.1; Apple's git 2.39 and Ubuntu 22.04/24.04 and Debian 12 broke | 16 Nov | no `--end-of-options` anywhere (grep of `crates`); revert uses `git restore --source=HEAD --staged --worktree --` (`git_ops.rs:284`), which needs git 2.23 | safe on the reported shape; the 2.23 floor is undocumented |
| Sculptor [#562](https://github.com/imbue-ai/sculptor/pull/562) [T] keep an agent running when the VCS cannot read its repository | 11 Dec | nothing equivalent; a failed git read never stops a turn | N/A |
| Sculptor [#539](https://github.com/imbue-ai/sculptor/pull/539) [T] keep a stale workspace's revisions visible | 19 Nov | `worktree_attach.rs` re-attaches by path; a folder deleted outside the app is reported, not hidden | idea |
| Monocode [#883](https://github.com/hardbeat920/monocode/pull/883) [T] let a session whose worktree was deleted outside the app pick a new checkout | 13 Oct | same: the copy's path is stored, and `worktree_attach` is the recovery path | idea |
| OpenCode [#66105](https://github.com/anomalyco/opencode/pull/66105) [T] register worktrees before honouring cancellation | Dec | `worktree.rs` create then register; whether a cancel between the two leaves an unreferenced folder was not traced | can't tell |
| Vibe Kanban [#3529](https://github.com/BloopAI/vibe-kanban/pull/3529) [PR] git option injection through a repository remote URL (GHSA-4w59-4jrc-cmf3) | 5 Dec | already covered by the 13 December file (clone passes `--`, pushes by remote name) | safe |
| Monocode [#465](https://github.com/hardbeat920/monocode/pull/465), [#815](https://github.com/hardbeat920/monocode/pull/815) | Sep–Oct | `--literal-pathspecs` plus `-z` in every other reader | see Top 10 item 2 |
| Sculptor [#494](https://github.com/imbue-ai/sculptor/pull/494) [T] keep a sidebar clone's fresh branch name when a lookup fails | 6 Nov | `experiments.rs` names branches itself and does not re-read them | N/A |

### Approvals and permissions

| Item | Date | Retinue today | Verdict |
|---|---|---|---|
| OpenCode [#64626](https://github.com/anomalyco/opencode/pull/64626) [T] match file permission rules without case | Nov | `permission_match_key` → `project_relative` canonicalizes, then falls back to an ASCII-lowercase prefix strip (`crates/retinue-daemon/src/exec_rules.rs:318-338`) | safe on Windows |
| OpenCode [#61584](https://github.com/anomalyco/opencode/pull/61584) [T] surface exhausted auto-approve requests | Nov | `auto` has no request budget to exhaust; the classification decides per request (`turn_events.rs:714-760`) | N/A |
| OpenCode [#67098](https://github.com/anomalyco/opencode/pull/67098) [T] preserve tool permission denial reasons | Dec | the declined answer carries the card's own text (`turn_events.rs:467` in the Claude adapter; ACP maps refusal to `failed`) | safe |
| Monocode [#402](https://github.com/hardbeat920/monocode/pull/402) [T] fix Codex Full Access MCP approvals | 24 Sep | Bypass starts Codex with `approvalPolicy: "never"` and `danger-full-access` (`crates/retinue-adapter-codex/src/lib.rs:810`); MCP elicitations are answered without asking (`:422-426`) | safe |
| Vibe Kanban [#3487](https://github.com/BloopAI/vibe-kanban/pull/3487) [T] Copilot ignored the supervised policy for want of routing | 28 Oct | one permission path for all five agents (`AgentEvent::PermissionRequested`, `turn_events.rs:674+`) | safe by construction |
| Zed [#65909](https://github.com/zed-industries/zed/pull/65909) [T] attach ACP v2 permissions to matching tool calls | 21 Oct | a permission card carries `permissionId` and the tool row keeps its id; the card is not tied to a row id | idea |
| Zed [#66059](https://github.com/zed-industries/zed/pull/66059) [T] refuse config changes for ACP v2 subagents | 24 Oct | sub-agent rows are read-only in Retinue (`antigravity_children.rs`) | have it |
| OpenCode [#67384](https://github.com/anomalyco/opencode/pull/67384) [T] allow MCP skills without asking by default | Dec | Retinue answers team-tool permissions itself (`:729`, `is_team_tool`) | N/A |

### Notifications

| Item | Date | Retinue today | Verdict |
|---|---|---|---|
| Monocode [#801](https://github.com/hardbeat920/monocode/pull/801) [T] play a sound when an agent asks a question or needs approval | 13 Oct | companion cues `approval` and `question` exist (`apps/desktop/src/blob/soundCues.ts:14-23`) | have it |
| Monocode [#242](https://github.com/hardbeat920/monocode/pull/242) [T] per-project notification categories and timed mute | 15 Sep | per bot only (`App.tsx:990`) | see Top 10 item 7 |
| OpenCode [#65325](https://github.com/anomalyco/opencode/pull/65325), [#65421](https://github.com/anomalyco/opencode/pull/65421) [T] toast wording, and closing a toast once handled | Dec | `tauri-plugin-notification` (`src-tauri/Cargo.toml:27`); whether a toast is withdrawn when the card is answered was not traced | can't tell |
| OpenCode [#66445](https://github.com/anomalyco/opencode/pull/66445) [T] include a permission's resources in its push notification | Dec | push payloads are content-free by design (`AGENTS.md`, 17 Oct) | deliberately not adopted |
| Vibe Kanban [#3528](https://github.com/BloopAI/vibe-kanban/pull/3528) [PR] AppleScript injection in macOS notifications | 5 Dec | macOS is not a target; Windows toasts carry no command text | N/A |
| OpenHands [#19619](https://github.com/OpenHands/OpenHands/pull/19619) [T] keep Stop-hook feedback out of the chat | 10 Nov | Claude `system` frames other than `init` are ignored (`crates/retinue-adapter-claude/src/lib.rs:553`) | safe |

### Performance and memory

| Item | Date | Retinue today | Verdict |
|---|---|---|---|
| Vibe Kanban [#3455](https://github.com/BloopAI/vibe-kanban/issues/3455) / [#3456](https://github.com/BloopAI/vibe-kanban/pull/3456) [PR] replaying a stored session was quadratic; a 6.5 MB transcript never loaded | 17 Sep | one row per flush, not per token; deltas coalesce (`turn_events.rs:196-221`, 21 Nov 2026); replay is paged (`App.tsx:1239-1250`) | safe, and ahead |
| Vibe Kanban [#3461](https://github.com/BloopAI/vibe-kanban/pull/3461) [PR: closes #2166] large tool output froze the frontend | 1 Dec | 4 KB detail limit and a 64 KB row cap at write time | safe |
| Monocode [#863](https://github.com/hardbeat920/monocode/pull/863) [T] rendering performance for large streamed Markdown fences | 9 Oct | Markdown is parsed per message with `useMemo` (`SafeMarkdown.tsx:153`); messages are paged, but no row is memoised and there is no `content-visibility` | can't tell — the page size bounds it; worth one profile on a 300-message conversation |
| Monocode [#636](https://github.com/hardbeat920/monocode/pull/636) [T] bound the Markdown code-highlight cache | 2 Oct | no unbounded highlighter cache found | safe |
| Monocode [#637](https://github.com/hardbeat920/monocode/pull/637) [T] stop buffering harness output for children the window does not own | 2 Oct | the daemon emits every conversation's deltas to one socket; the window rebuilds the snapshot per event | can't tell — chatty, not proven slow |
| Monocode [#638](https://github.com/hardbeat920/monocode/pull/638) [T] cap the inbox media cache by size | 2 Oct | generated media is a file plus an id (`AGENTS.md` 14 Nov rules); no in-memory cache seen | safe |
| OpenHands [#19213](https://github.com/OpenHands/OpenHands/pull/19213) [T] avoid rebuilding unchanged conversation sidebar rows | 2 Nov | sidebar rows are plain elements in the App render | idea |
| Sculptor [#533](https://github.com/imbue-ai/sculptor/pull/533) [T] health checks must run no tools | 19 Nov | diagnostics spawn version probes (`diagnostics.rs:540-554`) but only when asked | safe |
| goose [#12940](https://github.com/aaif-goose/goose/pull/12940), [#13373](https://github.com/aaif-goose/goose/pull/13373) [T] optimise list-session query; uncorrelated `IN` for keyword search | Oct–Nov | one `session_list` statement carries about ten correlated subqueries per row (project name and id twice each, fanout, project overrides, last message, an `EXISTS` over agents and runtimes) — `crates/retinue-storage/src/lib.rs:4695` | can't tell; a 500-conversation profile would settle it |
| Vibe Kanban [#3520](https://github.com/BloopAI/vibe-kanban/pull/3520), [#3481](https://github.com/BloopAI/vibe-kanban/pull/3481) [T] do not start OpenCode unless it is selected | 30 Nov | `activate_session` is on demand, with a warm owner (`sessions.rs:666-690`, `:1164`) | safe |
| Retinue's own idle cap (for contrast) | — | 30-minute idle retirement per conversation (`sessions.rs:1028-1034`) | ahead of Synara/T3's equivalent |

### Windows-specific

| Item | Date | Retinue today | Verdict |
|---|---|---|---|
| Vibe Kanban [#3035](https://github.com/BloopAI/vibe-kanban/issues/3035) [T] install loop of cmd windows | closed 1 Dec | the daemon is spawned with `CREATE_NO_WINDOW` (`src-tauri/src/lib.rs:789` → `retinue_process::hide_std_window`), so its console is invisible and every console child inherits it; the helper is called 16 times across `crates` | safe |
| goose [#13953](https://github.com/aaif-goose/goose/pull/13953) [T] prevent inherited pipes in shell cleanup tests | 11 Dec | job objects own the tree (`crates/retinue-process`), and the Codex adapter also calls `try_wait` (`crates/retinue-adapter-codex/src/lib.rs:1931`) | safe (the 13 Dec file's item 8 still stands as a "fail 5 minutes late" risk) |
| Monocode [#905](https://github.com/hardbeat920/monocode/pull/905) [T] reopen the running instance instead of starting another | 10 Oct | `tauri-plugin-single-instance` (`src-tauri/src/lib.rs:4275`) | safe |
| Monocode [#619](https://github.com/hardbeat920/monocode/pull/619) [T] reveal in Explorer for paths with spaces | 2 Oct | `explorer.exe` gets the folder as one `arg`, so quoting is Rust's (`src-tauri/src/lib.rs:2334-2337`) | safe; it opens the folder, never selects the file |
| Monocode [#412](https://github.com/hardbeat920/monocode/pull/412) [T] stop doubling lines when editing CRLF files | 27 Sep | Retinue does not write the owner's files; edits go through the agent | N/A |
| Monocode [#567](https://github.com/hardbeat920/monocode/pull/567) [T] Windows host ACLs and PowerShell errors | 30 Sep | the Claude adapter pins `icacls` to System32 and hardens its private instruction file (`retinue-adapter-claude/src/lib.rs:66-105`) | ahead |
| goose [#13675](https://github.com/aaif-goose/goose/pull/13675), [#13423](https://github.com/aaif-goose/goose/pull/13423) [T] PowerShell 7 module path; finish ZIP updates after quit | 12–20 Nov | NSIS + Tauri updater | see Top 10 item 4 |
| OpenCode [#65323](https://github.com/anomalyco/opencode/pull/65323) [T] reopen snapped, moved and minimized windows where they were | Dec | window-state plugin restores size and position (`tauri.conf.json`, `lib.rs:2349-2353` comments) | safe |
| OpenCode [#65624](https://github.com/anomalyco/opencode/pull/65624) [T] isolate the Windows AppUserModelID from installed channels | Dec | one channel, one id | N/A |
| Vibe Kanban [#3499](https://github.com/BloopAI/vibe-kanban/pull/3499) [PR] a revoked code-signing certificate blocked a pinned CLI | 15 Nov | that failure was macOS code signing, which Retinue does not ship; a Windows analogue (a blocked or quarantined download) was not tested | can't tell; relevant to Top 10 item 3 |
| Sculptor [#475](https://github.com/imbue-ai/sculptor/pull/475) [T] escape `%` in an argument (cmd expansion) | 26 Oct | no `cmd /c` anywhere in `crates` (grep); prompts go on stdin | safe |

### UI/UX

| Item | Date | Retinue today | Verdict |
|---|---|---|---|
| Vibe Kanban [#3459](https://github.com/BloopAI/vibe-kanban/pull/3459) [T] an Enter that confirms an IME candidate is not a send | 18 Sep | `composerEnterAction` returns null when `isComposing` (`apps/desktop/src/ui/shortcuts.ts:110-111`), with a mounted test (`Phase1.settings.mounted.test.tsx:50`) | safe, and ahead |
| Monocode [#741](https://github.com/hardbeat920/monocode/pull/741), [#790](https://github.com/hardbeat920/monocode/pull/790) [T] IME composition in remote and mono composers | 6–7 Oct | the same guard, plus `MachineConversation.tsx:193` for another machine's conversation | safe |
| Monocode [#336](https://github.com/hardbeat920/monocode/pull/336) [T] keep the composer draft when a pane closes and reopens | 22 Sep | draft store outside the transcript (`App.tsx:133`) | safe |
| Monocode [#292](https://github.com/hardbeat920/monocode/pull/292) [T] return focus to the composer after a question is answered | 17 Sep | `onRevise` focuses the composer (`App.tsx:2434`); approval submission does not | can't tell |
| Monocode [#818](https://github.com/hardbeat920/monocode/pull/818) [T] stabilise chat history scrolling | 8 Oct | the transcript anchors by message id (`conversation-message-<id>`, `App.tsx:4296`) | safe |
| Monocode [#707](https://github.com/hardbeat920/monocode/pull/707) [T] colourblind-friendly diff palettes and +/− markers | 4 Oct | colours come from the appearance tokens; only Haze and Stone may be shipped (27 Oct amendment), and the diff row does not read a colourblind setting (not read in detail) | deliberately not adopted |
| Monocode [#385](https://github.com/hardbeat920/monocode/pull/385) [T] preview tabs that reuse one temporary tab | 24 Sep | `DocumentPane.tsx` has a single document pane | idea |
| Sculptor [#558](https://github.com/imbue-ai/sculptor/pull/558) [T] scroll the agent tab strip with the wheel | 7 Dec | Retinue's conversation tabs live in `ProfessionalTabs.tsx`; whether a wheel scrolls them was not tried | can't tell |
| Sculptor [#568](https://github.com/imbue-ai/sculptor/pull/568) [T] let the workspace change its diff target | 14 Dec | `review_scopes.rs` already reviews against a chosen end | have it |
| OpenHands [#19992](https://github.com/OpenHands/OpenHands/pull/19992) [T] refresh the file tree after terminal file changes | 23 Nov | worktree status is re-read on demand and at turn end | idea |
| OpenHands [#18290](https://github.com/OpenHands/OpenHands/pull/18290) [T] stop leaking a raw i18n template for a titleless ACP tool call | 27 Oct | titles come from `tool_activity(...).label`, with "Tool" as the fallback | safe |
| Zed [#65626](https://github.com/zed-industries/zed/pull/65626) [T] pasted screenshots inserted twice | 16 Oct | one paste handler with a generation guard (`App.tsx:2727-2737`) | safe |

## Projects reviewed and what was skipped

- **Claude Squad** (`smtg-ai/claude-squad`, 8.9k stars) — one merged PR in 90 days
  ([#344](https://github.com/smtg-ai/claude-squad/pull/344), 13 Nov: drop a `gh repo sync` that
  always failed) and eleven closed issues. It is a tmux session manager, and its open bugs are the
  ones Retinue's architecture rules out: env vars not inherited through a reused tmux server (#277),
  a prompt sent before the CLI is ready (#266), a macOS-only invisible input field (#271). Its
  feature asks — repository name in the session list (#238), start a session in another repository
  (#299), compact mode (#296), themes (#300) — are all covered in Retinue.
- **opcode / Claudia** (`winfunc/opcode`, 22k stars) — dormant since 6 November. Its last two fixes
  are the only ones worth citing, and both are Windows path bugs:
  [#487](https://github.com/winfunc/opcode/pull/487) resolves Claude's `C--Users-...` project
  folder names back to real paths, and [#488](https://github.com/winfunc/opcode/pull/488) delivers
  backend events on desktop where an ESM `require()` failed and the spinner never stopped. Retinue
  reads conversations through the CLI rather than reconstructing folder names, and its window gets
  events from the daemon socket, so neither applies — but the folder-name decoding is worth knowing
  about if conversation import ever changes.
- **Crystal** (`stravu/crystal`) — renamed Nimbalyst; last push 26 February 2026. Nothing in the
  window.
- **CodexMonitor** (`Dimillian/CodexMonitor`) — last push 26 March 2026; inactive.
- **Conductor-style worktree runners** — Conductor itself is closed source. The open equivalents
  that are active are small (`pxi` 4 stars, `fleetmates` 3, `ccwt` 4, `sonsai` 9); none has
  merge history worth reading. Vibe Kanban and Sculptor are the open worktree runners still shipping,
  and both are covered above.
- **Sculptor** is worth following for its jj (Jujutsu) support: 25 PRs in November turned jj into a
  first-class workspace kind behind a VCS seam (#486, #498, #520-539). Retinue has no VCS seam, so
  adopting jj would be a rewrite of `worktree.rs`; noted, not recommended.

## Sources and limits

- **Read with `gh` (read-only):** `gh repo view`, `gh release list`, `gh pr list --state merged
  --search "merged:>=2026-09-15"`, `gh issue list --state closed --search "closed:>=2026-09-15"`,
  `gh search prs --merged-at` for the two repositories whose 1,000-PR cap did not reach back to
  15 September (OpenCode covered only 4–14 December by list, so 15 September – 4 December was
  searched by twelve keywords; Zed and OpenHands covered back to 5 and 7 October and were searched
  by keyword for the remainder). About a dozen PR or issue bodies were read, marked [PR].
- **Not reviewed:** open issues; review comments; the source of any project except where a PR
  pointed at it. No project was cloned or built.
- **Retinue checks [V]:** reads and greps of this worktree at `cfd8500f`. Nothing was built, tested
  or run, so every verdict is a reading of the code. Items 1, 2 and 10 name the fixture that would
  settle them; items 3 and 4 name the machine test.
- **Two mechanical cautions:** PowerShell parsed the ISO dates in `gh --json` output as
  `DateTime`, which silently failed a first pass on `.Substring`; the lists that survived were
  re-fetched through `--jq` as plain text. And `Select-String` with a `crates\**\*.rs` wildcard does
  not recurse in this shell, so the two structural greps cited above (`CREATE_NO_WINDOW`, 16 uses;
  `--end-of-options`, 0) were re-run with `Get-ChildItem -Recurse`, which is complete for `.rs`
  files under `crates\`.
