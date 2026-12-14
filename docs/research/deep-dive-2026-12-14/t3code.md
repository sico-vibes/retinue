# T3 Code deep dive, 14 December 2026

Repository: [pingdotgg/t3code](https://github.com/pingdotgg/t3code) (confirmed with `gh repo view`: 99,891 stars, homepage t3.codes, created February 2026). Author on X: [@theo](https://x.com/theo), not @t3dotgg.

**Window: 16 September to 14 December 2026 (90 days).** In that window: **15,726 merged PRs** and **9,049 closed issues** (`gh api search/issues`), and 23 stable releases from `v0.0.42` (16 September) to `v0.1.16` (12 December), plus the `0.1.17` nightlies of 12 to 14 December.

This goes deeper and further back than [`../t3code-watch/2026-12-13.md`](../t3code-watch/2026-12-13.md), which covered **only** v0.1.10 to v0.1.16 (17 November to 12 December) and the 200 most recent merged PRs. Three things are new here:

1. **The 16 earlier stable releases** (v0.0.42 to v0.1.9, 16 September to 17 November), read in full. Most of T3's December work is bug fixes layered on the v0.1.0 "Orchestrator V2" rewrite, which is where the structural lessons are.
2. **Closed issues**, which the 13 December note and the ADE note both list as not reviewed. Sorted by comments and by reactions.
3. **X announcements**, now reachable (the 13 December note recorded HTTP 402; x.com serves @theo's posts to a plain fetch today). Two of them change the ranking below.

Evidence key: **[PR]** the PR body, read this session. **[CL]** a changelog or release-note line only. **[ISSUE]** the issue text and its reaction count. **[X]** a post by @theo, read this session. **[V]** I read the Retinue source this session in this worktree (`research-lane-a-of-three-running`, at `cfd8500f`, 14 December), cited `path:line`. **Guess** marks inference I could not check.

Nothing in Retinue was built, run or tested. `[V]` shows the shape of the code, not its runtime behaviour.

---

## Top 10, ranked by value to Retinue

### 1. Removing a worktree on Windows runs `git worktree remove --force` without unlinking junctions first

- **What T3 did:** [#21099](https://github.com/pingdotgg/t3code/pull/21099), shipped in v0.1.2 (22 October; the PR body gives no merge date), fixing data-loss issue [#14990](https://github.com/pingdotgg/t3code/issues/14990) [PR]. Git for Windows **before 2.54 follows NTFS junctions inside `git worktree remove` and deletes what they point at**; from 2.54 it skips junctions, **exits 0, and leaves them behind**. pnpm fills `node_modules` with junctions, and a shared install is often a junction to the main checkout's `node_modules`. T3's fix makes Git do no recursive delete at all on Windows: check the preconditions itself, delete with a junction-unlinking `rm`, then `git worktree remove --force --force` on the now-missing path so Git only drops metadata.
- **Retinue:** two removal paths, both plain `git worktree remove --force` [V]:
  - `crates/retinue-daemon/src/worktree.rs:328-333` (`remove_copy`, used after a merge and on discard)
  - `crates/retinue-daemon/src/worktree_cleanup.rs:354-361` (the worktree-cleanup screen, with `--force` only when `force` is set)

  No junction is unlinked before either call, and `std::fs::remove_dir_all` (which Rust makes junction-safe) only runs *after* git has already walked the tree.
- **Why it bites here more than there:** this machine runs **`git version 2.55.0.windows.5`** (checked). On 2.55 the symptom is not data loss but **stuck copies**: git leaves a `node_modules` junction behind, `is_empty_or_missing(worktree)` at `worktree.rs:332` is then false, so `remove_after_merge` returns false and Retinue reports "The worktree could not be removed, because something is still using its folder" forever. A bot that ran `pnpm install` in a task copy creates exactly that state. On a machine with Git 2.47 (common), the same call **deletes outside the worktree**.
- **The owner already knows this shape:** the 14 October cleanup amendment in `AGENTS.md` says to remove the `node_modules` junction "as a link only … Never recurse through it" before `git worktree remove`. That rule exists for the manual release worktree; the daemon has no equivalent.
- **Effort:** S–M. **Frontend or backend:** backend. **Confidence:** high on the code path; the trigger needs a junction in a task copy, which I did not stage.

### 2. Parallel worktree creation has no lock and a check-then-act race

- **What T3 did:** [#25700](https://github.com/pingdotgg/t3code/pull/25700), merged 5 December [PR]. Launching several threads into one repository at once fails on Git's config lock. Measured: **12 parallel adds produced 24 of 49 worktrees**; a lost race leaves the branch created but no worktree, so the retry fails with "branch already exists". T3 serialises its own config writers behind a per-repository lock keyed by the git common dir, and creates the branch with `--no-track` so the branch write touches no config.
- **Retinue:**
  - `crates/retinue-daemon/src/fanout.rs:196-198` creates one copy **per employee, concurrently**: each `start_one` does its own `tokio::task::spawn_blocking(|| worktree::create(..))`. A fan-out to N employees is N parallel creations in one repository.
  - `crates/retinue-daemon/src/worktree.rs:188-196` checks `path.exists()` and `branch_exists()`, then calls `git worktree add -b <branch> <path> <base_commit>`. That is a check-then-act with no mutex anywhere in `worktree.rs` (no `Mutex`, `Semaphore` or lock in the file) [V].
  - Retinue's exposure is narrower than T3's: the start point is a **commit hash**, not a remote-tracking ref, so `-b` writes no upstream config. The realistic failure is two employees picking the same slug, one `worktree add` failing, and `fanout` turning that into "A separate copy of the project could not be made for {name}" — the bot's whole conversation fails on a naming race.
- **Effort:** S (a per-repo mutex, or a retry that re-runs name selection on failure). **Frontend or backend:** backend. **Confidence:** high on the race; not reproduced.

### 3. Generated commit and PR text reads `git log` without `--no-show-signature`

- **What T3 did:** [#29580](https://github.com/pingdotgg/t3code/pull/29580), merged 4 November, and the same class at [#29124](https://github.com/pingdotgg/t3code/pull/29124) [CL]. Generated commit and PR text "ignores git signature output", and turn diffs keep a signed commit's files under `log.showSignature`.
- **Retinue:** `crates/retinue-daemon/src/pull_request.rs:157` builds the PR body from `git log --format=%s --reverse -n <limit>` [V]. If the owner has `log.showSignature = true` — a global git setting T3 hit in the field — the log gains `gpg: Signature made …` / `gpg: Good signature` lines. A line-based reader then folds signature noise into the generated PR body, and the `-n` limit yields fewer subjects than asked for.
- **Effort:** S (add `--no-show-signature`, and a test with the setting on). **Frontend or backend:** backend. **Confidence:** high — this is a two-line, certain fix; T3 shipped it twice.

### 4. A failed write to the shared Codex app-server must fail pending requests at once

- **What T3 did:**
  - [#27924](https://github.com/pingdotgg/t3code/pull/27924), merged 1 November [PR]: "a failed write to the app-server no longer leaves requests hanging".
  - [#31192](https://github.com/pingdotgg/t3code/pull/31192), 15 November [CL]: "crashed handlers and transport workers no longer hang silently".
  - Closed issue [#8259](https://github.com/pingdotgg/t3code/issues/8259) [ISSUE]: "Switching Codex provider instances can leave a thread stuck on 'already has an active writer'". That is Retinue's shared-server shape exactly: one app-server, many conversations and accounts.
- **Retinue:** `crates/retinue-adapter-codex/src/lib.rs` holds one `stdin: Mutex<StdinWriter>` (`:76`) and writes through it at `:746` and `:763` [V]. A write that fails surfaces to that caller, but pending calls waiting on the dead transport are only cleared when the reader reaches EOF. The 13 December ADE note (item 8) already flagged the EOF path; what is new here is that **the write failure itself should fail every in-flight request immediately**, before the pipe-close race.
- **Effort:** S. **Frontend or backend:** backend. **Confidence:** medium-high; the wedge needs a write error, which I did not force.

### 5. Windows PATH is merged once at start, so a CLI installed or moved by "Update all" is not found until restart

- **What T3 did:** closed issue [#28714](https://github.com/pingdotgg/t3code/issues/28714) [ISSUE], 8 reactions: "First desktop launch after updating … reports every provider CLI 'not found on PATH' until relaunch".
- **Retinue:** `crates/retinue-runtime/src/lib.rs:10-12` states the design: "the login shell's PATH, **merged once at start**" [V]. `runtimes.rs:219` records a saved `executablePath` and treats it as gone when the file disappears; `runtimes.rs:42` says a retired row resolves "when the owner turns it back on". Retinue launches from the saved path where it has one, which softens this, but a **newly installed** agent between start and now is invisible to the running daemon. Retinue has exactly the "Update all" path the 3 December amendment describes (`runtime.install`), and on Windows a per-process PATH cannot pick up a new directory without a rebuild.
- **Effort:** S–M (re-read the user PATH after an install, and resolve the executable at spawn rather than only at discovery). **Frontend or backend:** backend. **Confidence:** medium; the instant "not found" claim needs a live install-while-running test.

### 6. Idle provider processes: Codex is released after 30 s, Claude never

- **What T3 did:** [#41174](https://github.com/pingdotgg/t3code/pull/41174), merged 23 November [PR]. An idle Claude CLI holds about 140 MB. T3 used to keep a session 30 minutes; now it releases providers that support native resume (Claude, Codex, OpenCode, Cursor) **after 2 minutes**, at about 1 s cost per follow-up, and keeps 30 minutes for ACP (Antigravity, Grok) because releasing those replaces the conversation with a summary. Related: [#50227](https://github.com/pingdotgg/t3code/pull/50227) recovers a Claude thread whose conversation is missing after an idle timeout.
- **Retinue:** this answers the open question in the 13 December note (item 2), which said "whether Retinue already releases idle Claude/Codex children, and after how long, was not checked" [V]:
  - **Codex: yes, and aggressively.** `crates/retinue-adapter-codex/src/lib.rs:170` sets `SHARED_PROCESS_IDLE_SHUTDOWN` to **30 seconds**, overridable per adapter (`:286`, `:292`). T3 chose 2 minutes for the same trade. **30 s may be too eager**: any pause longer than half a minute between two messages pays a full app-server start.
  - **Claude: no equivalent found.** `crates/retinue-adapter-claude/src/lib.rs` has `close_session` (`:1484`) and a context-request idle answer (`:33`) but no idle release. A bot's Claude process lives until its conversation closes.
- **Why it matters:** the CEO plus hired employees is a fleet of processes; 140 MB each is real. The T3 shape (short for native resume, long for ACP) is the design to compare against.
- **Effort:** M (a per-adapter capability flag and a list of what holds a session open). **Frontend or backend:** backend. **Confidence:** high on the code, medium on the right value.

### 7. An Antigravity sign-in failure must not outlive the sign-in that fixed it

- **What T3 did:** closed issue [#50247](https://github.com/pingdotgg/t3code/issues/50247), 9 December, **46 reactions** [ISSUE]: on macOS with agy 1.5.25, "Antigravity Usage → Limits shows 'Sign in with Google to see Antigravity limits' after signing in". Fixed in the same family as [#39443](https://github.com/pingdotgg/t3code/pull/39443) ("Antigravity drops a stale sign-in failure once a session signs in"), [#20358](https://github.com/pingdotgg/t3code/pull/20358) ("recheck Grok login once after a logged-out probe") and [#39485](https://github.com/pingdotgg/t3code/pull/39485) ("each Antigravity Google sign-in stays in its own instance"). Two regressions around the same bar: [#43955](https://github.com/pingdotgg/t3code/issues/43955) (45 reactions) and [#34327](https://github.com/pingdotgg/t3code/issues/34327) ("authenticated but Usage Limits requires legacy acp_token.json").
- **Retinue:** the usage bar is built from `quota.rs`/`quota_sources.rs`; the UI carries `signedOut` and `status: 'Unavailable'` (`apps/desktop/src/ui/AnalyticsView.tsx:169`) and merges by `provider + accountId` (`apps/desktop/src/App.tsx:1517`) [V]. Retinue's version reads the CLI's own JSON (`agy usage --json`, 11 December amendment) rather than a legacy token file, so the #34327 failure does not apply. Whether a cached **failure** is cleared on the first successful read after signing in is not visible in the files I read — `runtimes.rs:242` ("a turn completed, which proves the CLI sign-in works again") is the closest mechanism I found.
- **Effort:** S. **Frontend or backend:** backend (state) with a UI check. **Confidence:** medium; needs one live sign-in-then-read test.

### 8. An ACP provider error must fail the turn, never complete it empty, and a crashed native session must recover

- **What T3 did:**
  - [#14487](https://github.com/pingdotgg/t3code/pull/14487), 30 September [CL]: "Grok API errors fail the run instead of completing it empty".
  - [#10607](https://github.com/pingdotgg/t3code/pull/10607), 30 September [CL]: "recover from crashed provider sessions" — the same class as the 13 December ADE note's item 6 (`unknown session id … call session/load`).
  - [#44172](https://github.com/pingdotgg/t3code/pull/44172), 27 November [CL]: "an Antigravity turn whose native session is gone recovers instead of failing".
  - [#53141](https://github.com/pingdotgg/t3code/pull/53141), 11 December [CL]: "Antigravity turns recover from mid-turn network transport drops".
  - [#54810](https://github.com/pingdotgg/t3code/pull/54810), 13 December [CL]: "reopen threads after a restart when the agent cannot load or resume".
- **Retinue:** the 13 December ADE note found the ACP adapter has no handler for Grok's "not loaded in this process" error and that automatic retry covers only `Overloaded` and `RateLimited` (`crates/retinue-daemon/src/retry.rs:49-52`). What is new here is the **empty-success** half: an ACP error must map to a failed turn, never to a completed one with no text. Retinue's `crates/retinue-adapter-acp/src/lib.rs` distinguishes `TurnErrorReported` from a queued `Error` (`:1404-1407`) and keeps a "busy" refusal from stopping the turn (`:2011-2012`), which suggests the distinction is already deliberate — but I did not find an explicit `error`-then-`end_turn` mapping test [V].
- **Effort:** S–M (one wire-replay fixture per case). **Frontend or backend:** backend. **Confidence:** medium; needs fixtures.

### 9. The Antigravity hold must not kill sub-agents that are still working

- **What T3 did:** [#52163](https://github.com/pingdotgg/t3code/pull/52163), 11 December [CL]: "the 15-minute watchdog no longer kills swarm workers that are still working", plus [#50235](https://github.com/pingdotgg/t3code/pull/50235) ("a run no longer waits for Antigravity children a stop notice ended") and [#54813](https://github.com/pingdotgg/t3code/pull/54813) ("subagent trees keep agy alive after an interim status message"). This sits on top of [#51320](https://github.com/pingdotgg/t3code/pull/51320), already the 13 December note's item 1 (the 256-file inbox cap).
- **Retinue:** the 3 December amendment sets a hard **30-minute** cap on a turn held open for sub-agents, and `crates/retinue-adapter-acp/src/antigravity_children.rs:57`/`:59` cap the records and files the hold reads [V]. Two shapes collide: a legitimately long sub-agent is **killed at 30 minutes** by design, and an inbox past 256 files makes the reader return `None`, which under the amendment means "assume none are running". T3 raised its caps (8,192 messages, 1,024 child records) and reads receipts first.
- **Effort:** M (raise the caps behind the receipts, and decide whether the 30-minute cap is per sub-agent or per turn). **Frontend or backend:** backend. **Confidence:** high on the caps; the 30-minute kill needs a long real sub-agent to observe.

### 10. Size the MCP tool schema on purpose, and never enumerate every model inside it

- **What T3 did** (from X, not the repo) [X]:
  - [Day 27 post](https://x.com/theo/status/2114955695434993702): "The tool schema was… too big. Far too big." Two concrete faults: **listing every model available for subagents** ("for OpenCode and Pi users with literally hundreds of models? Real bad"), and over-long descriptions. The fix was an eval of **80+ real cases** drawn from actual failures; Opus failed over half before the rewrite.
  - The Day 23 post, quoted in the thread above (I read it as a quote, not as its own page): agents "use the tools in T3 Code 4x better while using **79% less context**". The author notes it cost $1,500 in tokens.
- **Retinue:** the tool surface is spread across roughly fifteen modules — `team.rs`, `subbots.rs`, `memory.rs`, `skills.rs`, `vault.rs`, `secrets.rs`, `browser.rs`, `computer.rs`, `owner_computer.rs`, `connectors.rs`, `plan.rs`, `proposals.rs`, `questions.rs`, `docs_search.rs`, `working_note.rs`, `troubleshoot.rs` — with **104 `inputSchema` sites** in `crates/*/src/*.rs` (counted; some are in tests) and **no aggregate test** that validates the whole set's size or shape [V]. `browser.rs:987` and `computer.rs:1046` each expose their own `tool_schemas()`.
- **Why it matters more for Retinue:** the CEO and every employee carry this surface on **every** turn. A bloated schema costs context on each request and, per T3's eval, causes real tool-calling errors. Retinue also lists models to the team; if a model catalog is inlined, it grows with each provider.
- **Effort:** M–L (an eval harness first, then trimming). **Frontend or backend:** backend and prompt text. **Confidence:** high that the surface is large and untested as a whole; the accuracy gain is T3's measurement, not mine.

---

## What T3 got wrong, and Retinue should not copy

- **Telemetry shipped on, without an obvious off switch.** Closed issue [#4123](https://github.com/pingdotgg/t3code/issues/4123) [ISSUE], **46 reactions**: "Why promise no opt-out telemetry while telemetry has been on the whole time? Without even a button to turn it off." Retinue's 12 December amendment is the opposite: off by default, content-free, visible in Settings, deletable, and removed before the official release. **This validates the amendment; it is not a gap.**
- **A `showSignature`-sensitive git reader** (top 10 #3) and **junctions inside `git worktree remove`** (top 10 #1) are both "trust the user's git to behave like our test repo" bugs.
- **A 30-day pairing session with a silent fallback.** Closed issue [#33183](https://github.com/pingdotgg/t3code/issues/33183) [ISSUE]: pairing-issued sessions expire after a hard-coded 30 days, and an expired direct route "silently falls back" to the relay. Retinue's machine links use per-device tokens with their own revocation; whether a Retinue session can expire silently is not checked.

## Already correct in Retinue (verified this session — keep it that way)

- **`AGY_CLI_DISABLE_AUTO_UPDATE` must be the string `"true"`, not `1`.** T3's [#42545](https://github.com/pingdotgg/t3code/pull/42545) [PR] proves `agy` only honours the exact value `true`; `1`, `TRUE`, `yes`, `on` and `t` all leave the self-updater running, and Google documents only this variable. Retinue already uses `"true"` in all three places: `crates/retinue-daemon/src/quota_sources.rs:541`, `crates/retinue-daemon/src/signin.rs:443`, `crates/retinue-runtime/src/lib.rs:345`, pinned by a test at `:1227` [V]. **Trap worth a comment in code:** "normalising" this to `"1"` silently re-enables the updater.
- **Truncation never splits a character.** T3 shipped at least six fixes in this class — [#32408](https://github.com/pingdotgg/t3code/pull/32408) (command titles), [#48381](https://github.com/pingdotgg/t3code/pull/48381) (sign-in errors), [#28643](https://github.com/pingdotgg/t3code/pull/28643) (task output), [#45695](https://github.com/pingdotgg/t3code/pull/45695) and [#45701](https://github.com/pingdotgg/t3code/pull/45701) (OpenCode), [#39478](https://github.com/pingdotgg/t3code/pull/39478). Retinue caps tool output head-and-tail on char boundaries (`crates/retinue-daemon/src/tool_output.rs:21-22`, `:43`, `:52`) and uses `chars().take(…)` throughout the adapters — I found no byte slicing [V]. Retinue is **ahead** here.
- **Steering a busy ACP agent is refused, not attempted.** T3 lost two issues to steering during a pending question — [#44729](https://github.com/pingdotgg/t3code/issues/44729) (22 comments) and [#41049](https://github.com/pingdotgg/t3code/issues/41049) [ISSUE]. Retinue only steers through OpenCode's advertised `_session/steering` (`crates/retinue-adapter-acp/src/lib.rs:2102-2106`); every other provider gets "This coding agent cannot take a message into a running turn" and the message **queues** (`crates/retinue-daemon/src/queue.rs:382-385`) [V]. Antigravity and Grok cannot be steered mid-turn in Retinue, so the wedge cannot happen.
- **Shared-worktree comparison is normalised.** T3's [#24489](https://github.com/pingdotgg/t3code/pull/24489) [PR] deleted a worktree another thread still used because `/repo/wt` and `/repo/wt/` compared unequal. Retinue compares by `key()`, which normalises through `worktree::normalize(long_form(path))` and handles Windows short names (`crates/retinue-daemon/src/worktree_cleanup.rs:key`) [V]. The prompt-vs-server split that caused T3's bug has no equivalent I could find.
- **Secrets are one credential per value, not one encrypted catalog.** T3's [#8341](https://github.com/pingdotgg/t3code/issues/8341) [ISSUE] — an orphaned key makes the whole catalog undecryptable and blocks all listing — has no equivalent shape: Retinue stores each value under `Retinue/vault/<id>/<field>` and enumerates names only (`crates/retinue-daemon/src/secrets.rs:864-888`) [V].
- **Duplicate usage rows per machine appear handled.** T3's [#47957](https://github.com/pingdotgg/t3code/issues/47957) (38 reactions), [#53053](https://github.com/pingdotgg/t3code/pull/53053) and [#55404](https://github.com/pingdotgg/t3code/pull/55404) [ISSUE][CL] fixed one usage row per instance *and* per linked environment for one Google account. Retinue's quota rows carry `account_id` (`crates/retinue-daemon/src/quota.rs:76`) and the window merges on `provider + accountId` (`apps/desktop/src/App.tsx:1517`) [V]. Likely already correct; not tested across two linked machines.

---

## Full table

### Provider adapters — Claude

| Item | Date | What it fixes | Retinue |
|---|---|---|---|
| [#16897](https://github.com/pingdotgg/t3code/pull/16897) prompts hang on a uuid the session already holds | 7 Oct [CL] | Reused prompt id wedges the turn | Not checked; Retinue generates its own ids per prompt |
| [#17408](https://github.com/pingdotgg/t3code/pull/17408) keep the MCP token out of process arguments | 9 Oct [CL] | Secret on a command line | **Check.** Retinue's invariant already forbids this (`AGENTS.md`, "Keep prompts in stdin/protocol"). The Claude adapter writes an instruction file (`lib.rs:1361`) but the MCP token path was not traced |
| [#19848](https://github.com/pingdotgg/t3code/pull/19848) a full context window is not a usage limit | 18 Oct [CL] | Misclassification sends the owner to "limit" instead of "compact" | `crates/retinue-daemon/src/recovery.rs` classifies by keyword (`[V]` in ADE note); worth a test |
| [#14497](https://github.com/pingdotgg/t3code/pull/14497) `/compact` no longer ends early and leaves the thread busy | 1 Oct [CL] | Turn stuck busy | Retinue does not drive `/compact`; low |
| [#25372](https://github.com/pingdotgg/t3code/pull/25372) retry stalled MCP registration on resume | 26 Oct [CL] | MCP tools missing after resume | Retinue re-registers per spawn; not checked |
| [#16419](https://github.com/pingdotgg/t3code/pull/16419) Stop no longer hangs without an acknowledgement | 1 Nov [CL] | Stop hang | Retinue ends the turn locally and kills the tree; likely N/A |
| [#28643](https://github.com/pingdotgg/t3code/pull/28643) truncated task output no longer starts with a replacement char | 3 Nov [CL] | UTF-8 split | **Already safe** (`tool_output.rs:43`) |
| [#22654](https://github.com/pingdotgg/t3code/pull/22654), [#18332](https://github.com/pingdotgg/t3code/pull/18332) context meter shows the real auto-compact point | 20–31 Oct [CL] | Meter lies | Retinue's meter source not checked |
| [#14726](https://github.com/pingdotgg/t3code/pull/14726) a model change no longer kills background agents | 2 Oct [CL] | Lost work | Retinue restarts on options change by design (`lib.rs:1265`) |

### Provider adapters — Codex

| Item | Date | What it fixes | Retinue |
|---|---|---|---|
| [#27924](https://github.com/pingdotgg/t3code/pull/27924) failed write leaves requests hanging | 1 Nov [PR] | Hang | **Top 10 #4** |
| [#31192](https://github.com/pingdotgg/t3code/pull/31192) crashed handlers and workers hang silently | 15 Nov [CL] | Silent death | Same as above |
| [#8259](https://github.com/pingdotgg/t3code/issues/8259) thread stuck on "already has an active writer" (closed) | 2 Oct [ISSUE] | Wedged thread after an instance switch | **Check**: Retinue shares one app-server across accounts |
| [#34129](https://github.com/pingdotgg/t3code/pull/34129) a model change no longer restarts a shared session from another worktree | 15 Nov [CL] | One conversation breaks another | Retinue shares the server; the options-changed restart is per session, but worth a test |
| [#21045](https://github.com/pingdotgg/t3code/pull/21045) a thread open in another client is not silently replaced | 3 Nov [CL] | Two clients, lost history | N/A (one window per daemon) |
| [#25911](https://github.com/pingdotgg/t3code/pull/25911) auto-compacting turns end instead of looping | 11 Nov [CL] | Loop | Retinue's `ContextExhausted` handles Claude; Codex not checked |
| [#33130](https://github.com/pingdotgg/t3code/pull/33130) fail turns stuck in a provider retry | 11 Nov [CL] | Infinite retry | Covered by the 300 s watchdog |
| [#49047](https://github.com/pingdotgg/t3code/pull/49047) sign-in status updates when the home folder is replaced | 4 Dec [CL] | Stale auth | Applies to account folders; not checked |
| [#14908](https://github.com/pingdotgg/t3code/pull/14908) auth tokens are an omitted key, never undefined | 2 Oct [CL] | Serialisation | Not checked |
| [#29168](https://github.com/pingdotgg/t3code/pull/29168) a wake no longer hangs when the output tail splits an emoji | 3 Nov [CL] | UTF-8 split | Retinue uses char-safe tails |
| [#43771](https://github.com/pingdotgg/t3code/pull/43771) no double context after compaction | 26 Nov [CL] | Duplicate preamble | Retinue sends its preamble once per session |

### Provider adapters — OpenCode

| Item | Date | What it fixes | Retinue |
|---|---|---|---|
| [#12003](https://github.com/pingdotgg/t3code/pull/12003) Stop no longer hangs when a turn is interrupted before submission | 29 Sep [CL] | Stop hang | Retinue ends locally; likely safe |
| [#26743](https://github.com/pingdotgg/t3code/pull/26743) an overflow OpenCode compacts no longer fails the turn | 11 Nov [CL] | False failure | Retinue's `ContextExhausted` not checked for OpenCode |
| [#34959](https://github.com/pingdotgg/t3code/pull/34959) a restarted server stops an orphaned one started through a wrapper | 13 Nov [CL] | Orphan process | Retinue uses job objects; likely safe |
| [#28278](https://github.com/pingdotgg/t3code/pull/28278) an unrecognised install gets no Update button that hangs | 1 Nov [CL] | Hang in Update | Relevant to "Update all"; Retinue pins install method (`agent_install.rs`) |
| [#35049](https://github.com/pingdotgg/t3code/pull/35049) a slow server start no longer leaves the model list empty | 12 Nov [CL] | Empty model list | Retinue's 120 s start-up limit covers it |
| [#49773](https://github.com/pingdotgg/t3code/pull/49773) cold-start usage no longer times out at 10 s | 6 Dec [CL] | Empty bar | Retinue's probe timeout is 120 s (`runtime`) |

### Provider adapters — Antigravity (agy)

| Item | Date | What it fixes | Retinue |
|---|---|---|---|
| [#42545](https://github.com/pingdotgg/t3code/pull/42545) auto-update "actually disabled" | 25 Nov [PR] | Only `"true"` works | **Already correct** (three sites, `"true"`) |
| [#12008](https://github.com/pingdotgg/t3code/pull/12008) / [#9650](https://github.com/pingdotgg/t3code/issues/9650) health checks fill the disk with `_MEI` folders | 16 Sep [PR][ISSUE] | ~1 GB unpacked per launch, 30–239 GB orphaned | **Likely N/A**: Retinue launches native `agy acp` (`retinue-runtime/src/providers.rs:132`), not `agy_acp_server.exe`. Worth one Windows check of `%TEMP%` after a week |
| [#51320](https://github.com/pingdotgg/t3code/pull/51320) subagent tracking past 256 inbox messages | 8 Dec [PR] | Hold silently drops | **Top 10 #9**; `antigravity_children.rs:57-59` |
| [#52163](https://github.com/pingdotgg/t3code/pull/52163) watchdog no longer kills working swarm workers | 11 Dec [CL] | Long sub-agent killed | **Top 10 #9**; Retinue's 30-min cap |
| [#44172](https://github.com/pingdotgg/t3code/pull/44172) native session gone → recover | 27 Nov [CL] | Turn fails | **Top 10 #8** |
| [#53141](https://github.com/pingdotgg/t3code/pull/53141) recover from mid-turn transport drops | 11 Dec [CL] | Network drop kills turn | **Top 10 #8** |
| [#54810](https://github.com/pingdotgg/t3code/pull/54810) reopen threads when the agent cannot load or resume | 13 Dec [CL] | Dead thread after restart | **Top 10 #8** |
| [#39004](https://github.com/pingdotgg/t3code/pull/39004) read detached 1.5 subagent transcripts | 19 Nov [CL] | Subagents invisible | Retinue reads transcripts (`antigravity_children.rs`); path coverage not checked |
| [#48973](https://github.com/pingdotgg/t3code/pull/48973) non-zero shell exits recorded as failed | 4 Dec [CL] | Failed looks successful | Retinue maps tool statuses; worth a fixture |
| [#39686](https://github.com/pingdotgg/t3code/pull/39686) stop double-counting thinking tokens | 20 Nov [CL] | Usage inflated | Retinue's usage is evidence-based (`ExecApplied` from `modelUsage`); not checked for ACP |
| [#39443](https://github.com/pingdotgg/t3code/pull/39443) drop a stale sign-in failure after sign-in | 20 Nov [CL] | Bar stays "sign in" | **Top 10 #7** |
| [#39395](https://github.com/pingdotgg/t3code/pull/39395) host sleep no longer times out a turn | 19 Nov [CL] | Sleep kills turn | Same as ADE note item 2 |
| [#13389](https://github.com/pingdotgg/t3code/pull/13389) Windows runtime unpacking under MAX_PATH | 24 Sep [CL] | Deep paths fail | Retinue extracts runtimes on Windows; not checked |
| [#26374](https://github.com/pingdotgg/t3code/pull/26374) install survives a stale Windows Crashpad pipe | 10 Nov [CL] | Install fails | Applies to install on Windows; not checked |
| [#29279](https://github.com/pingdotgg/t3code/pull/29279) install survives a briefly locked runtime folder | 19 Nov [CL] | Update fails on Windows | Relevant to "Update all" |
| [#27153](https://github.com/pingdotgg/t3code/pull/27153) failed logins from missing skills folders | 31 Oct [CL] | Sign-in fails | Retinue's sign-in path (`signin.rs`) not checked |
| [#37111](https://github.com/pingdotgg/t3code/issues/37111) ask_question splits each choice into an "Other" step (closed) | 26 Nov [ISSUE], 24 comments | Question rendering | Retinue renders ACP questions (`questions.rs`); worth a fixture |
| [#55295](https://github.com/pingdotgg/t3code/pull/55295) preserve option labels, decline steers while waiting | 14 Dec [CL] | Labels lost; wedge | Retinue does not steer ACP mid-turn |

### Provider adapters — Grok

| Item | Date | What it fixes | Retinue |
|---|---|---|---|
| [#18075](https://github.com/pingdotgg/t3code/pull/18075) health checks no longer start Grok's updater | 16 Oct [CL] | Probe triggers an update | **Check.** Retinue probes Grok for usage (`grok usage --json`) and health; `quiet_probe_variables` (`retinue-runtime/src/lib.rs:343-345`) only covers `agy`. A Grok equivalent is not set |
| [#14487](https://github.com/pingdotgg/t3code/pull/14487) API errors fail the run instead of completing empty | 30 Sep [CL] | Fabricated success | **Top 10 #8** |
| [#10607](https://github.com/pingdotgg/t3code/pull/10607) recover from crashed provider sessions | 30 Sep [CL] | Every later message fails | Same as ADE note item 6 (still open in Retinue) |
| [#36422](https://github.com/pingdotgg/t3code/pull/36422) follow-ups queue instead of cancelling the running tool | 13 Nov [CL] | Late message cancels work | Retinue queues (`queue.rs:382-385`) |
| [#13728](https://github.com/pingdotgg/t3code/pull/13728) replies finish when Grok finishes, not when background work does | 26 Sep [CL] | Turn ends late | Retinue's settlement logic not checked |
| [#32109](https://github.com/pingdotgg/t3code/pull/32109) runs complete when a background dev server keeps running | 15 Nov [CL] | Turn never ends | Related to ADE note item 8 |
| [#20358](https://github.com/pingdotgg/t3code/pull/20358) recheck login once after a logged-out probe | 20 Oct [CL] | Flapping auth | **Top 10 #7** family |
| [#32560](https://github.com/pingdotgg/t3code/pull/32560) expand a leading `~` in `GROK_HOME` | 11 Nov [CL] | Env not found | Retinue sets its own env; not checked |
| [#24502](https://github.com/pingdotgg/t3code/pull/24502) idle Grok sessions stop polling `/proc` every 25 ms | 30 Oct [CL] | CPU burn on Linux | Relevant to the headless VPS daemon |
| [#42568](https://github.com/pingdotgg/t3code/pull/42568) expose context usage | 25 Nov [CL] | No meter | Retinue has a context meter for Claude; ACP not checked |
| [#32408](https://github.com/pingdotgg/t3code/pull/32408) long command titles no longer end in a broken character | 7 Nov [CL] | UTF-8 split | Already safe |

### Provider adapters — ACP in general

| Item | Date | What it fixes | Retinue |
|---|---|---|---|
| [#45928](https://github.com/pingdotgg/t3code/pull/45928) keep the inactivity deadline when steering silent turns | 30 Nov [CL] | Watchdog reset by a steer | Retinue's watchdog is per turn (`turn_events.rs:343`); a steer should not reset it — worth a test |
| [#40734](https://github.com/pingdotgg/t3code/pull/40734) a released session no longer leaves its run "running" | 22 Nov [CL] | Stuck spinner | Retinue's `close_session` path not checked |
| [#35837](https://github.com/pingdotgg/t3code/pull/35837) permission answers send the agent's option id unchanged | 15 Nov [CL] | Wrong approval sent | **Check.** Retinue's approval mapping is a security-adjacent path |
| [#32391](https://github.com/pingdotgg/t3code/pull/32391) preserve UTF-8 across interleaved terminal streams | 7 Nov [CL] | Garbled output | Retinue's `exec.rs` streaming not checked |
| [#44638](https://github.com/pingdotgg/t3code/pull/44638) Markdown intact when tool updates interleave mid-token | 28 Nov [CL] | Broken Markdown | In the 13 December note; still unverified in Retinue |
| [#21053](https://github.com/pingdotgg/t3code/pull/21053) re-inject instructions after compaction | 20 Oct [CL] | Agent forgets its rules | **Check.** Retinue sends its preamble only at `session/new` (ADE note #23256); after an agy compaction the rules may be gone |
| [#33604](https://github.com/pingdotgg/t3code/pull/33604) a resumed message keeps the text streamed before it | 11 Nov [CL] | Lost partial text | Not checked |
| [#54810](https://github.com/pingdotgg/t3code/pull/54810) reopen threads the agent cannot load | 13 Dec [CL] | Dead after restart | Top 10 #8 |

### Process lifecycle and reconnects

| Item | Date | What it fixes | Retinue |
|---|---|---|---|
| [#27924](https://github.com/pingdotgg/t3code/pull/27924) failed write leaves requests hanging | 1 Nov [PR] | Hang | Top 10 #4 |
| [#41857](https://github.com/pingdotgg/t3code/pull/41857) deleting a thread orphaned a Git Bash chain on Windows | 24 Nov [PR] | Orphan shells | Retinue uses job objects; ADE note says handled |
| [#51186](https://github.com/pingdotgg/t3code/pull/51186) idle close killed the agent's dev server | 8 Dec [PR] | Owned-process detection | Retinue's job object owns the tree; dev servers started by the agent inside it **are** killed. Worth a look for the 30 s Codex shutdown |
| [#54589](https://github.com/pingdotgg/t3code/pull/54589) (open) Claude CLIs that ignore TERM | 13 Dec [CL] | Kill fails | Retinue kills the tree |
| [#14897](https://github.com/pingdotgg/t3code/pull/14897) reconnects back off with jitter and keep healthy sockets | 20 Oct [CL] | Reconnect storms | Retinue's window socket reconnect policy not checked |
| [#20441](https://github.com/pingdotgg/t3code/pull/20441) every reconnect gets its own grace period | 28 Oct [CL] | Premature "unavailable" | Machine links: relevant |
| [#23647](https://github.com/pingdotgg/t3code/pull/23647) version mismatch explains instead of reconnecting forever | 5 Nov [CL] | Reconnect loop | **Check.** Retinue's machine link has no visible version handshake in the files I read |
| [#30159](https://github.com/pingdotgg/t3code/pull/30159) no reconnect on a single slow health probe | 13 Dec [CL] | Flap | Machine links: relevant |
| [#25824](https://github.com/pingdotgg/t3code/pull/25824) iOS resume keeps live sockets, drops dead ones 4x faster | 5 Nov [CL] | Slow resume | Phone: relevant |
| [#27998](https://github.com/pingdotgg/t3code/pull/27998) sockets no longer drop every hour | 10 Dec [CL] | Hourly drop | Token/TTL expiry; Retinue's own gateway TTL not checked |
| [#24493](https://github.com/pingdotgg/t3code/pull/24493) alerts missed during a disconnect fire on reconnect | 6 Dec [CL] | Lost notifications | Not checked |
| [#23591](https://github.com/pingdotgg/t3code/pull/23591) keep streamed text after a stream reconnect | 6 Dec [CL] | Lost text | Not checked |
| [#6097](https://github.com/pingdotgg/t3code/issues/6097) a desktop starts a second backend on the same database (closed) | 14 Oct [ISSUE] | Two writers | `main.rs:1296` mentions "daemon already running here, over its loopback API"; a single-instance guard exists |

### Performance

| Item | Date | What it fixes | Retinue |
|---|---|---|---|
| [#13884](https://github.com/pingdotgg/t3code/pull/13884) skip unchanged modifier updates — 195x typing latency | 20 Oct [CL] | Typing lag | UI-side; not measured in Retinue |
| [#20380](https://github.com/pingdotgg/t3code/pull/20380) stop re-rendering the conversation on streamed tokens | 25 Oct [CL] | Render storm | Not measured |
| [#55130](https://github.com/pingdotgg/t3code/pull/55130) batch SQLite progress writes, priority to commands | 13 Dec [CL] | Writes wait behind per-step writes | **Relevant to CEO fan-out.** Retinue writes per step; not checked |
| [#34490](https://github.com/pingdotgg/t3code/pull/34490), [#35130](https://github.com/pingdotgg/t3code/pull/35130) long threads 10x faster, sends read 5x less history | Nov [CL] | Long-thread cost | Retinue's history read shape not checked |
| [#24479](https://github.com/pingdotgg/t3code/pull/24479) long agent terminal output no longer ties up the server | 6 Dec [CL] | Blocking | `crates/retinue-daemon/src/terminal.rs` exists; flow control not checked |
| [#55188](https://github.com/pingdotgg/t3code/pull/55188) find the streamed row without a scan | 13 Dec [CL] | Per-delta scan | Not measured |
| [#54937](https://github.com/pingdotgg/t3code/pull/54937) startup chunk budget in CI | 13 Dec [CL] | Bundle creep | Cheap guard; Retinue has no such gate that I saw |
| [#695](https://github.com/pingdotgg/t3code/issues/695) "significantly slower than Codex for the same task" (closed, 34 reactions) | 21 Oct [ISSUE] | Perceived + real overhead | Direction, not a fix |

### Sessions and threads

| Item | Date | What it fixes | Retinue |
|---|---|---|---|
| [#27443](https://github.com/pingdotgg/t3code/issues/27443) thread view empty for the whole run (closed, 69 comments) | 30 Oct [ISSUE] | History requested before creation | **Architecture differs**: Retinue creates the conversation in the daemon before the window shows it, and guards deletions (`main.rs:413`); not reproduced |
| [#27623](https://github.com/pingdotgg/t3code/issues/27623) new threads stay empty, marked deleted on a 404 | 31 Oct [ISSUE] | Same family | Same verdict; not reproduced |
| [#17845](https://github.com/pingdotgg/t3code/issues/17845) "permanently clears history" but keeps every row (closed) | 25 Nov [ISSUE] | Retention lie | **Check**: what `conversation.delete` actually removes |
| [#2644](https://github.com/pingdotgg/t3code/issues/2644) "working…" forever after OpenCode finished (closed) | 2 Oct [ISSUE] | Turn never settles | Retinue's OpenCode settle path not checked |
| [#21837](https://github.com/pingdotgg/t3code/issues/21837) follow-up completes while nested work runs, loses the result | 13 Nov [ISSUE] | Lost result | Related to Retinue's sub-agent accounting (`background_work.rs`) |
| [#15082](https://github.com/pingdotgg/t3code/issues/15082) a delegated task that asks a question never tells its parent | 21 Oct [ISSUE] | Delegation blind spot | **Check**: Retinue's `subbots.rs` parent notification |
| [#16183](https://github.com/pingdotgg/t3code/issues/16183) scheduled tasks always branch from `main` | 15 Nov [ISSUE] | Every run fails | **Check**: Retinue's automations + worktrees |
| [#40764](https://github.com/pingdotgg/t3code/pull/40764) resume without native resume | 22 Nov [CL] | Context lost on resume | Retinue's adapters differ per provider |
| [#15389](https://github.com/pingdotgg/t3code/pull/15389) resume archived native sessions | 3 Oct [CL] | Resume fails | Not checked |

### Git and worktrees

| Item | Date | What it fixes | Retinue |
|---|---|---|---|
| [#21099](https://github.com/pingdotgg/t3code/pull/21099) worktree removal and junctions | 13 Nov [PR] | Data loss / stuck | **Top 10 #1** |
| [#25700](https://github.com/pingdotgg/t3code/pull/25700) parallel launches and `.git/config.lock` | 5 Dec [PR] | Failed launches | **Top 10 #2** |
| [#29580](https://github.com/pingdotgg/t3code/pull/29580) generated text ignores signature output | 4 Nov [CL] | Gpg noise in PR body | **Top 10 #3** |
| [#24489](https://github.com/pingdotgg/t3code/pull/24489) deleting a thread removed a shared worktree | 6 Dec [PR] | Data loss | Already safe (`key()` normalises) |
| [#15834](https://github.com/pingdotgg/t3code/pull/15834) cleanup no longer deletes files hidden by `showUntrackedFiles=no` | 15 Oct [CL] | Data loss on a user config | **Check**: Retinue removes with `--force`, so it cannot be blocked, but does it inspect hidden files? |
| [#24473](https://github.com/pingdotgg/t3code/pull/24473) commits no longer land on a switched branch | 6 Dec [CL] | Wrong target | Retinue commits inside the worktree (`handoff`) and refuses a merge on a wrong branch (`worktree.rs:306-309`); likely safe |
| [#14847](https://github.com/pingdotgg/t3code/pull/14847) merged-worktree cleanup after a squash merge | 15 Oct [CL] | Leftovers after squash | **Relevant to auto-merge** (3 Dec amendment): a squash merge makes `merge-base --is-ancestor` say "not merged" |
| [#18359](https://github.com/pingdotgg/t3code/pull/18359) a thread whose worktree was deleted recovers | 27 Oct [CL] | Dead thread | Retinue reports "The task's separate copy is gone" (`worktree.rs:286`) with no recovery |
| [#28373](https://github.com/pingdotgg/t3code/pull/28373), [#29781](https://github.com/pingdotgg/t3code/pull/29781) failed/cancelled `worktree add` leaves its branch behind | 4 Dec [CL] | "branch already exists" on retry | Retinue's `create` returns an error with the branch already created (`worktree.rs:194`) |
| [#14917](https://github.com/pingdotgg/t3code/pull/14917) Windows long paths no longer strand | 15 Oct [CL] | Deep paths | Retinue caps its slug at 40 chars (`worktree.rs:14`) but not the base path |
| [#32927](https://github.com/pingdotgg/t3code/pull/32927) macOS worktrees 2x faster via a cached checkout | 3 Dec [CL] | Speed | Not needed |

### Terminal

| Item | Date | What it fixes | Retinue |
|---|---|---|---|
| [#24596](https://github.com/pingdotgg/t3code/pull/24596) force-kill terminal commands that ignore SIGTERM | 1 Nov [CL] | Hung kill | Retinue kills the tree (`ProcessTree`) |
| [#18519](https://github.com/pingdotgg/t3code/pull/18519) Windows terminal kill no longer waits on timeouts | 25 Oct [CL] | Slow close | Same family |
| [#10771](https://github.com/pingdotgg/t3code/pull/10771) stop Windows terminal processes on close | 16 Sep [CL] | Orphans | Job objects |
| [#19685](https://github.com/pingdotgg/t3code/pull/19685) fish no longer stalls 10 s on startup | 21 Oct [CL] | Shell startup | Reachable through the owner's shell; not checked |
| [#13903](https://github.com/pingdotgg/t3code/pull/13903) keep project script commands out of shell history | 20 Oct [CL] | History pollution | Idea for Retinue's terminal |
| [#21654](https://github.com/pingdotgg/t3code/pull/21654) bound terminal history names for encrypted filesystems | 6 Dec [CL] | Write fails | Not applicable yet |
| [#13673](https://github.com/pingdotgg/t3code/pull/13673) settling a thread closes its idle shells | 20 Sep [CL] | Leaked shells | Related to the Codex 30 s shutdown (top 10 #6) |
| [#23755](https://github.com/pingdotgg/t3code/pull/23755) avoid duplicate JSON in ACP terminal results | 7 Dec [CL] | Doubled output | Retinue's `exec.rs` result mapping not checked |
| [#24024](https://github.com/pingdotgg/t3code/pull/24024) stop re-saving the whole terminal log per chunk | 6 Dec [CL] | Write amplification | Not checked |
| [#16901](https://github.com/pingdotgg/t3code/issues/16901) agent and browser panel show different pages (closed) | 27 Oct [ISSUE] | Split state | Retinue's browser tabs not checked |
| [#16567](https://github.com/pingdotgg/t3code/issues/16567) `preview_snapshot` on a background tab never returns (closed) | 21 Oct [ISSUE] | Blocks all later actions | Retinue's browser tools have deadlines; worth a test |

### UI and UX

| Item | Date | What it fixes | Retinue |
|---|---|---|---|
| [#49751](https://github.com/pingdotgg/t3code/pull/49751) Subagents panel with lineage | 9 Dec [CL] | Visibility | Retinue shows sub-agent groups; a panel is an idea |
| [#51000](https://github.com/pingdotgg/t3code/pull/51000) thread groups across projects and machines | 8 Dec [CL] | Organisation | Compare with Retinue's machine groups |
| [#9352](https://github.com/pingdotgg/t3code/issues/9352) context indicator hidden by default without notice (closed, 45 reactions) | 2 Oct [ISSUE] | Hidden capability | Retinue shows a context meter; check it is discoverable |
| [#20366](https://github.com/pingdotgg/t3code/issues/20366) chat snaps to bottom while scrolled up | 22 Nov [ISSUE] | Scroll fight | Generic UI bug; not checked |
| [#8879](https://github.com/pingdotgg/t3code/issues/8879) turn folding hides the answer behind a short note (closed, 23 reactions) | 19 Nov [ISSUE] | Answer hidden | Retinue's turn summary not checked |
| [#15469](https://github.com/pingdotgg/t3code/issues/15469) iOS long thread jumps away from the latest message | 16 Oct [ISSUE] | Navigation | Phone UI |
| [#23139](https://github.com/pingdotgg/t3code/issues/23139) preview stalls while the app is covered (Windows) | 23 Nov [ISSUE] | Occlusion throttling | **Guess**: WebView2 throttles a covered window; if Retinue's companion or preview stalls when occluded, this is why |
| [#44899](https://github.com/pingdotgg/t3code/issues/44899) "Overloaded" false positive in `io_uring` (closed, 25 reactions) | 10 Dec [ISSUE] | Liveness misread | **Guess**: a process blocked in `io_uring` looks hung to a CPU/idle check. Not applicable to Retinue's `try_wait` model |
| [#25160](https://github.com/pingdotgg/t3code/issues/25160) `watch_pull_request` ends silently on merge (closed) | 19 Nov [ISSUE] | Agents never verify | **Check** Retinue's PR watch, if any: silent success is the invariant Retinue forbids |

### Settings

| Item | Date | What it fixes | Retinue |
|---|---|---|---|
| [#27197](https://github.com/pingdotgg/t3code/pull/27197), [#29862](https://github.com/pingdotgg/t3code/pull/29862) managed policy incl. Group Policy | 28–29 Nov [CL] | Central config | Not Retinue's shape (single-owner desktop) |
| [#24402](https://github.com/pingdotgg/t3code/pull/24402) accept explicit `false` in a managed policy | 6 Dec [CL] | `false` read as unset | Generic config-parsing class; Retinue's `shared_settings.rs` not checked |
| [#29911](https://github.com/pingdotgg/t3code/pull/29911) `t3 update` installs from the policy's mirror | 30 Nov [CL] | Update source | N/A |
| [#4123](https://github.com/pingdotgg/t3code/issues/4123) telemetry on without an off switch (closed, 46 reactions) | 4 Nov [ISSUE] | Consent | **Retinue is ahead** (opt-in amendment) |
| [#29992](https://github.com/pingdotgg/t3code/issues/29992) ChatGPT connect rejects forked sub-agents | 12 Nov [ISSUE] | Account scope | Not applicable |

### Packaging and updates

| Item | Date | What it fixes | Retinue |
|---|---|---|---|
| [#28714](https://github.com/pingdotgg/t3code/issues/28714) CLIs "not found on PATH" until relaunch | 23 Nov [ISSUE] | Stale PATH | **Top 10 #5** |
| [#21524](https://github.com/pingdotgg/t3code/pull/21524) mise-installed providers update through mise | 24 Nov [CL] | Update method | **Relevant to "Update all"**: `agent_install.rs` detects npm/yarn/bun prefixes (`:1037-1072`); mise/nix/brew are not visible there |
| [#18075](https://github.com/pingdotgg/t3code/pull/18075) health checks start Grok's updater | 16 Oct [CL] | Probe side effect | See Grok table |
| [#32913](https://github.com/pingdotgg/t3code/pull/32913) installers retry transient GitHub errors | 6 Dec [CL] | Flaky download | Retinue downloads agent runtimes; not checked |
| [#18864](https://github.com/pingdotgg/t3code/pull/18864) preserve updater failure causes in diagnostics | 21 Oct [CL] | Useless error | Retinue's `diagnostics.rs` not checked |
| [#27886](https://github.com/pingdotgg/t3code/pull/27886) name the running app in Windows installer prompts | 1 Dec [CL] | Confusing prompt | Installer UX |
| [#31945](https://github.com/pingdotgg/t3code/pull/31945) notarisation no longer blocks the desktop build | 3 Dec [CL] | Build time | Release pipeline |
| [#7765](https://github.com/pingdotgg/t3code/pull/7765) AppImage static runtime (libfuse2) | 15 Oct [CL] | Linux launch | `docs/research/linux-desktop` |
| [#39363](https://github.com/pingdotgg/t3code/pull/39363), [#42545](https://github.com/pingdotgg/t3code/pull/42545) managed CLI self-update in place | 20–25 Nov [PR] | Runtime replaced under the app | Retinue pins its own copies (`runtimes.rs:102`) |

---

## Sources and limits

**Read with `gh` (read-only):** `gh repo view`; the release list (6 pages, stable tags filtered); the full notes of **v0.0.42 through v0.1.9** (about 765 KB), plus v0.1.5, v0.1.6, v0.1.7 and v0.1.9 highlight sections; **1,582 merged-PR titles** in the 90-day window matching `antigravity|grok|codex|opencode|claude|acp` (`gh api --paginate search/issues`); **105 closed issues** sorted by comments and by reactions; and 12 PR bodies in full ([PR]).

**Dates:** where a row carries a specific day, it is the release that first carried the item, not a merge date read from the PR. A release on day X only proves the merge happened on or before X.

**Numbers that bound the coverage:** 15,726 merged PRs and 9,049 closed issues in the window. The provider-title searches cover about 10% of the PRs; the closure count is the authoritative limit, not a figure I can dismiss. Anything not in a provider title, a release highlight or the top 100 closed issues is **unread**, and this note does not claim it does not exist.

**Not reviewed:** the t3.codes documentation pages (the 13 December note read them shallowly and found no changelog); T3's Discord; the bodies of the ~150 PRs marked [CL]; non-provider merge titles outside the release lists (so a fix in, say, `fix(server):` with a generic title is only caught if it appeared in a release highlight or a closed issue).

**X:** reachable today at [@theo](https://x.com/theo). Note the 13 December record of HTTP 402 was for `x.com/t3dotgg`, which is a **different, unrelated account** — the author is @theo. Posts read: the Orchestrator V2 overhaul thread (Day 23/27) and the multi-machine thread (Day 28/29). The cost claim ($1,500 in tokens) and the "4x better, 79% less context" figure are **T3's own measurements**, not reproduced.

**Retinue checks [V]:** reads and greps of this worktree at `cfd8500f`. Two environment facts I did check on this machine: `git version 2.55.0.windows.5`, and `node_modules` in the main checkout is a plain directory, not a junction. Nothing was built, run or tested; no worktree was staged with a junction; no agent CLI was launched. Items ranked on "the code path exists" (1, 3, 4, 6) are certain to that extent; whether the trigger fires in daily use is inference, marked **Guess** where it matters.

**Baseline note:** `docs/research/t3code-watch/2026-12-13.md` and `docs/research/ade-watch/2026-12-13.md` are **not on this worktree's branch** (commits `7d061041` and `369b8fa0`, present on `feature/mcp-full-control` and `release/0.2.0-beta.24`). They were read with `git show`. Retinue's own `docs/research/t3code-december-2026.md` (10 December) and `docs/research/t3code-ui-2026-12/` were not re-read; where an item duplicates them, the 13 December note is cited instead.
