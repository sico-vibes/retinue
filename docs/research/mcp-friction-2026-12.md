# MCP friction: what made Retinue hard to drive, and what changed

> **What this is:** the record of eight walls the Director hit while running a team through the Retinue MCP (and one found on a loaded machine the next day), each one's root cause, the fix, and the prior art it borrows.
> **Status:** implemented in `fix/mcp-friction` (11 and 12 December 2026); gates still run by the owner.
> **Last updated:** 2026-12-12

The eight issues came from live use: several lanes were watched through `wait_for_turn`, a Codex bot refused whole tasks over a tool it did not have, a steer right after a send failed, tool rows were unreadable, a turn ended while its test run was still going, a failed turn carried no reason, the fourth running lane hid the fifth behind a silent queue, and on a loaded machine every new conversation timed out at start-up. The local MCP usage log came from the same session's telemetry question; the owner then approved sending it, opt-in, to their own Supabase.

## Prior art, first

Retinue's own history had the pieces (`docs/reference/invariants.md`, the wave 14 contract and the FIX39 lessons), but these seven needed how other agent environments solve the same problems.

- **T3 Code** (read-only at `%TEMP%\t3code-src`):
  - `apps/server/src/orchestration-v2/Adapters/CodexAdapterV2.ts` defines `CODEX_THREAD_CONFIG` with `"tools.update_plan.enabled": true` in every `thread/start` and `thread/resume` (`~1798`). Codex app-server ships `update_plan` switched off; T3 turns it on explicitly.
  - Its Claude adapter offers a **wake continuation** when a turn settles but background work is still running (`ClaudeAdapterV2.ts` ~11911, using `backgroundWorkNotification` from `packages/provider-core/src/server/notification.ts`). Codex's background command completion does the same (`CodexAdapterV2.ts` ~6605). The orchestrator holds completion on pending background work and starts one follow-up run.
  - Its ACP tests keep a background monitor's row past a failed turn, and report `{kind, outcome, summary}` notifications rather than the raw output (`AcpAdapterV2.test.ts` ~1765, ~3177, ~5538).
- **OpenCode's server API** (`opencode serve`): a prompt is an HTTP request that returns when that response settles, `/event` is an SSE stream of `session.status`/`session.idle`/message parts, and `session.abort` stops one. That is the shape Retinue now copies for waits: state transitions are pushed, and a waiter sleeps on a notification instead of polling every 300 ms.
- **Claude Code's background tasks:** a shell command moved to the background is reported as a task and later wakes the conversation with a completion notification; the model is told the task id and continues when it fires. Retinue cannot hold a provider turn open after the provider settles, so it records the running step, tells the agent on its next prompt, and offers `continue_when_done` rather than pretending the turn is still live.

What Retinue deliberately did not copy: T3 Code's full continuation scheduler (one follow-up per background report, in the orchestrator). That is a larger lifecycle than this fix needed; the explicit tool keeps the caller in charge.

## 1. A bot was told to use a tool its session did not have

**What was seen.** Three times a Codex bot answered within seconds, "the Retinue tools available here don't include update_plan", and changed nothing, even after the Director said the tool was not needed.

**Root cause.** Two facts met. Retinue's to-do paragraph in `team.rs` named `update_plan` for every Codex conversation. Codex's app-server exposes that tool only when the thread config sets `tools.update_plan.enabled`; Retinue never set it (its `config` object was only built when MCP servers existed). The paragraph was therefore false for every Codex session, not only MCP-started ones; the MCP just made the refusal visible. The provider name was the only input to the paragraph, so no code path could know better.

**Fix.**
- `retinue-adapter-codex` sets `config["tools.update_plan.enabled"] = true` on both `thread/start` and `thread/resume` (`thread_config`), with or without MCP servers. This is the T3 Code key.
- `retinue-runtime` adds a `planTool` capability per provider (`claude`, `codex`, `opencode` true; Antigravity and Grok false), stored with the runtime row.
- `team.rs` reads `capabilities.planTool` for the conversation's runtime. It names the provider tool only when true; otherwise it names Retinue's `update_todos`. The sentence is now "you may keep a to-do list with …", an offer, not an order.

**Tests.** `retinue-adapter-codex` `every_thread_enables_codex_update_plan_even_without_an_mcp_server`; `retinue-daemon` `a_codex_session_with_no_plan_tool_is_pointed_at_update_todos` and the existing five-agent test.

## 2. `wait_for_turn` capped at 600 s and watched one conversation

**What was seen.** Four lanes for hours meant dozens of blind ten-minute waits.

**Root cause.** The cap was a constant (`MAX_WAIT_SECS = 600`) tied to the bridge's 660-second request timeout, and the tool had one `sessionId`. The wait itself read the database every 300 ms.

**Fix.** `wait_for_any {sessionIds, timeoutSecs}` watches 1 to 20 conversations and returns at the first one that finished, has an empty queue, or holds a card. Every watched conversation's `{state, busy, queued, approvalPending}` comes back with the winner. Both waits now cap at 3600 s (the bridge allows 3660), and both are woken by `AppState::emit` through `External.changed`; a 5-second sleep is only a safety net for a missed event. `wait_for_turn`'s reply also carries `failureClass`, `error.class` and `backgroundWork`.

**Tests.** `wait_for_any_returns_the_first_finished_or_waiting_session` (idle winner, card winner, all-busy timeout, bad list).

## 3. `steer` right after `send_message` failed

**What was seen.** The send answered `turnStarted: true`; a steer seconds later answered "Nothing is running" or "active session not found".

**Root cause.** `session_prompt_impl` reserves the turn and returns, and `run_turn` activates the provider asynchronously. In that window `active_turns` has the turn but `st.sessions` does not. `steer_live` required both, and the MCP turned the `not_found` into a tool error. A send also returned only `turnStarted`, so a caller could not tell started from queued.

**Fix.** `steer_live` returns the queue path (not an error) when the turn is reserved but the provider is not installed, and when the session says `starting`/`working`/`waiting_permission` but no active turn is visible. `send_message` now answers `{outcome, turnStarted, queuePosition, queuedBehind, concurrency, state, turnId?}`: `started`, `queued`, or `waiting_for_limit` (with `dueAt`). A queue item's position is 1-based for the caller.

**Tests.** `a_steer_in_the_activation_gap_is_queued_and_send_says_what_happened`.

## 4. `read_conversation` hid what a bot was doing

**What was seen.** Tool rows read only "Ran a command (completed)".

**Root cause.** Codex's `item/started` for a command often has no `command` yet, so the adapter's title was the generic "Ran a command". The completion event's raw item had the command, but `upsert_tool_in_turn` discarded the new title because the completion passed "Tool". `conversation_items` repeated the stored title and only capped it.

**Fix.** `tool_row_title` builds a short title when the stored one is generic, from `detail.label` (already "Ran <first line>"), the command's first line, the file name or the search pattern, then passes it through `remote::policy::safe_tool_title`, which applies the same absolute-path reduction and secret check a phone's work log gets. The `read_machine_conversation` path uses the same helper.

**Test.** `tool_rows_get_a_short_safe_title_from_their_detail` (command, Windows path reduced, search pattern, no generic title left).

## 5. A bot ended its turn while its background job still ran

**What was seen.** Grey ended a turn with "Waiting on the Vitest run"; the work sat until the Director prodded her.

**Root cause.** The provider settled its turn while one of its own tool steps was still `running`. Retinue treated the turn as finished, kept the row running, and told nobody. There was no continuation and no notice.

**Fix.** `background_work::after_turn` runs at every terminal completion or failure. If the turn left steps `running`, it stores `{turnId, steps: [{id, title}]}` in memory (safe titles only), posts one `notice` with `meta.kind = "background_work"`, and emits `session.background` (`drop` remote). The next prompt carries a `<retinue_background>` block naming the steps, so the agent knows its earlier turn was not complete. `continue_when_done {sessionId, text?, timeoutSecs?}` waits (notification-driven) for those steps to finish, then sends one follow-up prompt; a timeout returns the steps still running. `get_status` and `wait_for_turn` list `backgroundWork`.

This is the smaller answer than T3 Code's continuation scheduler: the owner or the MCP caller opts in, and the notice says so.

**Test.** `a_turn_that_ends_with_running_steps_says_so_and_continue_when_done_waits`.

## 6. A failed turn said nothing

**What was seen.** One Codex turn ended "The turn could not be completed." and auto-retried, with no reason anywhere.

**Root cause.** Two layers dropped the reason. `adapter_failure_class` mapped `Process`/`RequestGone` to `other`. `failure_public_message` had no `timeout` arm, so a timeout also fell to the generic sentence. Then `Storage::update_turn_outcome` filtered classes through allowlists that knew only the original six plus `context`/`unauthenticated`; `provider_unavailable` and any new class were silently written as NULL.

**Fix.** `process_error` is its own class, with "The coding agent's process stopped before the turn completed."; `timeout` has its own sentence (matching the storage SQL). The v2 allowlist now keeps `provider_unavailable` and `process_error`. `turn_error` carries `class` on the error object, and `wait_for_turn`, `turn_metrics` and `read_conversation` all expose it (the error row's text includes the detail).

**Tests.** `a_process_failure_carries_its_class_and_sentence_to_the_mcp`; storage `a_classified_failure_is_never_silently_written_as_null`.

## 7. The four-turn limit was invisible

**What was seen.** A fifth lane queued silently.

**Root cause.** `get_status` listed running turns but not the limit or the queues, and `send_message` answered only `turnStarted: false`. At the global limit, a send to an idle conversation returned the concurrency conflict instead of waiting.

**Fix.** `send_message` queues at the limit and says `outcome: "queued"` with `concurrency {running, limit}`. `get_status` adds `concurrency {running, limit, queued: [{sessionId, bot, messages, paused}]}` and `backgroundWork`.

**Test.** `the_global_turn_limit_is_visible_and_a_fifth_send_waits`.

## 8. Every new conversation timed out on a loaded machine

**What was seen.** With the CPU at 100% and 3 GB of RAM free, every new conversation, for every bot and project, failed after 20–30 s with "The turn could not be completed. operation timed out", and nothing reached the daemon log. `opencode run` by hand answered "ok" in 23 s.

**Root cause.** The ACP adapter gave every non-prompt request 20 s (`request_timeout`). `session/new` is an ACP request, and on a cold OpenCode it waits for the provider's own server to be ready; the loaded machine needed 23 s, so the request timed out before the conversation existed. Codex gave `initialize`, `thread/start` and `thread/resume` 30 s, which a similarly slow cold start can also miss. The error was a bare `AdapterError::Timeout` ("operation timed out"): the step name was lost, the daemon turned it into `provider_error`/`provider_unavailable`, and no code wrote the failure to the daemon log.

**Prior art.** T3 Code treats a start-up step differently from an ordinary request: Claude's boot gets five minutes (`CLAUDE_BOOT_TIMEOUT = "5 minutes"`) and Codex's initialize thirty seconds (`CODEX_INITIALIZE_TIMEOUT = "30 seconds"`), both in `apps/server/src/orchestration-v2/Adapters/`. Retinue now does the same: a start-up step gets its own, longer budget.

**Fix.**
- `retinue-agent-core` adds `AdapterError::StepTimedOut(step)`, whose text is `the <step> step timed out`. The step is a protocol method, never user content.
- ACP: `initialize`, `session/new`, `session/load` and `session/set_config_option` get 120 s; other requests keep 20 s; `session/prompt` still has no timer. Codex: `initialize`, `thread/start`, `thread/resume` and `thread/fork` get 120 s; the rest keep 30 s. Claude's resume probe gets 120 s instead of 8 s, so a busy host does not throw away the saved context. A `session/load` step timeout still falls back to a fresh provider session, as before.
- The daemon maps a start-up timeout to the failure class `timeout` (not the generic `provider_unavailable`), writes the step to the turn row (`turns.data.failureStep`) before the event goes out and also carries it on `turn.error`, and returns it as `error.step` from `wait_for_turn`, `wait_for_any` and `turn_metrics` (and in the error row `read_conversation` shows).
- Every failed turn writes one `tracing::warn!` with the conversation, turn, failure class and step, so the daemon log now names what stalled.
- `send_message` answers before activation can run, so the timed-out step cannot be in that same answer. The next `send_message` to the conversation carries `lastFailure {turnId, class, step}` from the newest failed turn. `wait_for_turn` is the direct answer for the turn that failed.

**Tests.** `a_start_up_timeout_names_its_step_in_the_send_and_the_wait`; `a_prompt_has_no_timer_and_a_start_up_step_gets_two_minutes`; `a_step_timeout_names_the_protocol_method`; `a_step_timeout_names_a_protocol_step_and_never_a_path`; storage `session_turn_dto_includes_nullable_class_and_safe_failure_message`.

## The local MCP usage log

The owner asked about telemetry. Every `ext.tools.call` and `mcp.tools.call` now writes one `mcp_usage` row: time, source (`external`/`team`), tool, `ok`/`error`, an error class, duration, conversation id. A test sends a secret message and a Windows path through the MCP, then asserts neither appears anywhere in the table. `external.usage` (desktop RPC, `never` remote) returns calls, failures, failure rate, per-tool durations and the slowest tools. Settings › Connections shows it; the diagnostics bundle carries `mcp-usage.json`.

`tiers.json` gains `external.usage` (`never`) and `session.background` (`drop`); `docs/remote/THREAT_MODEL.md` §29 carries the row.

## Opt-in telemetry (12 December 2026)

The owner approved one egress in the live session: "Sure and the data should store in the supabase under my muzan VPS". The amendment is at the top of `AGENTS.md`; the rows are `docs/remote/THREAT_MODEL.md` §30.

- **Off until the owner turns it on** (`telemetry.enabled`, a boolean). It is `never` remote, a backup never carries it, and turning it on needs a confirmation card in Settings. `telemetry.setEnabled {enabled:false}` clears the queue.
- **The same counts and codes, not content.** `record_rpc` is called by `dispatch`; `record_mcp` by the external and team MCP call sites; `record_screen` by Settings. A fixed allowlist holds the MCP tool catalog, every RPC method the daemon really dispatches (minus a few too-frequent reads), the Settings screen ids and the error classes; an unknown name is dropped, never stored. The table has no column for text.
- **The wire contract.** `POST https://dashboard.synthet.me/database/functions/v1/retinue-telemetry` with `apikey` and `Authorization: Bearer`, body `{schema, installId, appVersion, os, events:[{name,outcome,durationMs,provider,errorClass,at}]}`. At most 200 events and 64 KB a batch, at most once an hour, 202 accepted, 429/5xx backs off an hour then doubling to a day, and at most 2,000 events are kept locally (oldest dropped).
- **The install id** is a random UUID in its own meta table, never a setting, never in a backup or the diagnostics bundle, and resettable in Settings.
- **Visible and deletable.** Settings › Privacy & security › Telemetry shows the oldest waiting events exactly as they would be sent, the queue and batch caps, the last attempt, any backoff, and buttons for Clear and Reset install id.
- **The key.** The public anon key is a build-time constant (`RETINUE_TELEMETRY_ANON_KEY`); without one the build says it cannot send and refuses to turn the switch on. Tests use a local mock endpoint only, never the real URL.
- **Nothing else leaves the machine.** The diagnostics bundle keeps the local usage log; only the sender makes an HTTP request, with redirects disabled and no proxy, and it never logs a body.
- **Prior art.** T3 Code keeps analytics in the server (`apps/server/src/telemetry/AnalyticsService.ts`): one random install id persisted in its state folder, a closed event contract (provider, catalog model, effort, permission mode, outcome, duration, release channel and token counts; never prompts, paths or conversation ids), a UUID per event, backoff on failure, and bounded retries before a batch is dropped. Its user page (`docs/user/telemetry.md`) says exactly what is collected and lists the opt-outs (`T3CODE_TELEMETRY_ENABLED=false`, `DO_NOT_TRACK=1`). Retinue borrows the single server-side sender, the random install id, the closed allowlist and the outcome/duration/provider shape. It differs deliberately: off by default with the owner's visible switch rather than an opt-out; the local queue is shown and clearable in Settings (T3's page describes events but does not show the waiting queue); a failed batch is kept rather than dropped after bounded retries, because the queue is capped at 2,000 rows and the owner can clear it. `DO_NOT_TRACK` is not added: the switch is already off and only the owner can turn it on, and a second, invisible control could contradict what Settings shows.

### The owner's conditions (12 December 2026, later)

The owner added five conditions to the same amendment, and all of them are in this lane:

- **Temporary and marked experimental.** The Telemetry page and its Settings nav entry carry the existing `ExperimentalTag` (`SettingsParts.tsx`; the theme packs use it too), and the page opens with: "Experimental. Telemetry exists only to help debug and troubleshoot Retinue during development. It is off unless you turn it on, it never sends message text, prompts, file paths or names, and it will be removed before the official release." The same sentence is a `Temporary.` bullet in the AGENTS.md amendment and a blocker in `docs/operations/release-checklist.md`.
- **No update can turn it on.** `ensure_telemetry_off_once` (`crates/retinue-storage/src/lib.rs`) runs at every open: once per database (`migration.telemetryExperimentalOff`) it writes `telemetry.enabled=false`, and the marker keeps a later owner choice. A tested update from a database that had it on leaves it off.
- **No import or backup restore can turn it on.** `telemetry.*` is refused by `exportable_setting`, and `backup::import` calls `telemetry::disable_for_restore` when the document names the switch: it sets the switch off and clears the local queue and backoff. Tests: `an_update_turns_telemetry_off_once_and_keeps_the_owners_later_choice`, `an_import_never_turns_telemetry_on`, `a_backup_restore_turns_telemetry_off`, `a_migration_never_turns_telemetry_on`.
- **The release key is the project's publishable key.** `RETINUE_TELEMETRY_ANON_KEY` must hold the `sb_publishable_…` key, which the live receiver at `dashboard.synthet.me` accepts.
- **Screenshots.** `docs/evidence/telemetry-2026-12/` holds the page in Haze and Stone, light and dark, captured at 1440×900 and 2× from the preview. The fixture (`preset=telemetry`) shows the queue with the switch on; a real install starts with the switch off. Demo entries `telemetry-haze-dark`, `telemetry-haze-light`, `telemetry-stone-dark` and `telemetry-stone-light` open the same four states.

## What else is affected

- A window older than this change ignores the new keys; nothing is removed or renamed.
- `read_conversation` tool rows for older conversations now show detail-derived titles; the stored rows are unchanged.
- A Codex thread started by an older build gets the config on its next `thread/start`/`resume`; an older Codex that ignores the key still has the safe fallback paragraph.
- The MCP bridge's per-call timeout rose from 660 s to 3660 s. A client with its own shorter tool timeout still cuts the wait; the answer is the client's.
- A background notice is memory-only and is lost on a daemon restart; the tool rows themselves still say `running`, and Stop closes them as before.
- A start-up step may now take up to two minutes before it fails (it was 20 s on ACP and 30 s on Codex). A caller whose own tool timeout is shorter still cuts it; that is the caller's choice.
- `step` on `turn.error` and `error.step` in the MCP answers are additive. A window or client older than this change ignores them, and nothing is removed or renamed.
- `send_message` now reads the newest failed turn from storage for `lastFailure`; it survives a daemon restart and costs one small query per send.
- Opt-in telemetry is off by default and a build without `RETINUE_TELEMETRY_ANON_KEY` (the project's `sb_publishable_…` key) cannot turn it on. An update, an import and a backup restore can never turn it on, and a restore that names the switch clears the local queue; the install id never travels.

## Gates run in this lane

- `cargo check -p retinue-daemon -p retinue-adapter-acp -p retinue-adapter-codex -p retinue-agent-core --all-targets`: clean before the final test run.
- `cargo clippy -p retinue-daemon -p retinue-storage -p retinue-adapter-acp -p retinue-adapter-codex -p retinue-agent-core -p retinue-adapter-claude --all-targets -- -D warnings`: **clean** (4m13s).
- `cargo test -p retinue-adapter-acp a_prompt_has_no_timer_and_a_start_up_step_gets_two_minutes` and `a_step_timeout_names_the_protocol_method`: 2 passed. `cargo test -p retinue-adapter-codex start_up_calls_get_a_longer_budget_than_ordinary_ones`: 1 passed.
- `cargo test -p retinue-storage` (targeted): `the_newest_failed_turn_is_the_only_one_send_message_reports`, `session_turn_dto_includes_nullable_class_and_safe_failure_message`, `a_turns_error_detail_is_the_newest_one_and_keeps_its_json_shape` and `telemetry::tests` all passed. The full storage suite, run from its own binary with `--test-threads=1`: **222 passed, 0 failed** in 229.4 s.
- `cargo test -p retinue-daemon telemetry::tests`: **7 passed**. `a_start_up_timeout_names_its_step_in_the_send_and_the_wait`: 1 passed. `a_step_timeout_names_a_protocol_step_and_never_a_path`: 1 passed.
- `npx vitest run src/remote`: **274 passed** across 14 files, including `remoteTiers.parity.test.ts` (8) and `remoteTiers.test.ts` (39). The parity extractor now follows `dispatch_inner`, because every RPC goes through the telemetry-measuring `dispatch` wrapper; the old extractor saw zero arms and failed loudly instead of passing silently.
- `npx vitest run src/ui/ConnectionsPage.mounted.test.tsx`: **7 passed**; `npx vitest run src/preview/demoCoverage.test.ts` passed in the same 21-test run (one Connections assertion expected the earlier "Nothing is uploaded" wording and was updated with the sentence). `npx vitest run src/ui/settingsIndex.test.ts`: **8 passed**.
- `npm run typecheck --workspace @retinue/desktop`, `node scripts/check-format.mjs` and `node scripts/check-architecture.mjs`: passed. `npm run docs:build` and `npm run docs:check`: passed on the final sources. The build wrote 503 documents into `docs/DOCUMENTATION.html` (39.97 MiB; 32 unresolved links recorded) and the check verified 503 source hashes and snapshots, every catalogue document, links and images, no executable link, no reference project name, and a self-contained HTML. Three earlier reruns hit a transient Windows `UNKNOWN` `open` (errno -4094) on the HTML or a snapshot while a browser or the virus scanner held it; the final run after the handle cleared succeeded.
- `cargo test -p retinue-daemon` (full): **1572 passed, 6 failed** in 942.7 s on a machine loaded by other lanes. All six failures are timing-sensitive and in code this change does not touch: four `machines_tests` (a take-over that never finished within its wait), `phase2a_tests::a_thousand_small_deltas_become_a_few_commits_and_the_row_is_their_concatenation` (9 coalesced commits instead of fewer inside the 40 ms window) and `signin_tests::the_code_goes_to_stdin_and_success_waits_for_the_probe` (the fake CLI login reached `failed`/`not_signed_in`). Each was rerun alone from the same test binary with `--test-threads=1`, and **all six passed** (64.7 s, 93.9 s, 38.5 s, 9.6 s, 0.39 s, 2.5 s). The target folder was not shared with another cargo process; the load came from other lanes' processes, and `references/lessons/gates.md` records this second contamination shape next to the two-suite one.

### Gates after the merge and the owner's telemetry conditions (12 December 2026, later)

- `cargo test -p retinue-storage --lib`: **235 passed, 0 failed** in 32.0 s, including `a_migration_never_turns_telemetry_on` and `an_update_turns_telemetry_off_once_and_keeps_the_owners_later_choice`.
- `cargo test -p retinue-daemon telemetry`: **9 passed**, including `backup::tests::an_import_never_turns_telemetry_on` and `a_backup_restore_turns_telemetry_off`.
- `cargo test -p retinue-daemon` (full): **1616 passed, 1 failed** in 562.9 s. The failure was `machines_tests::one_offline_machine_does_not_hold_up_another` (`Option::unwrap` on `None` at `machines_tests.rs:935`), a timing-sensitive take-over test under load and not code this change touches; rerun alone from the same binary with `--exact --test-threads=1`, it **passed in 5.18 s**.
- `cargo clippy -p retinue-storage -p retinue-daemon --all-targets -- -D warnings`: **clean** (1m21s).
- `npm run typecheck`, `npm run check:format` (1796 files), `npm run check:architecture`, `npm run check:corners`: passed.
- `npm run build` (desktop, 53.8 s) and `npm run build:remote` (20.2 s): both passed; the only output was Vite's usual chunk-size warning.
- `npx vitest run src/preview/demoCoverage.test.ts src/ui/SettingsSheet.appearance.mounted.test.tsx src/ui/ConnectionsPage.mounted.test.tsx src/ui/settingsIndex.test.ts src/ui/TelemetryPage.mounted.test.tsx`: **59 passed** across 5 files, including the new `TelemetryPage.mounted.test.tsx` (the statement and badge above an off switch).
- `npm run test:scripts`: **64 passed**.
- `npm run docs:build` and `npm run docs:check`: passed; **534 documents**, 41.14 MiB, 32 unresolved links, every hash, snapshot, link and image verified. The first build hit the known transient Windows `UNKNOWN` `open` (errno -4094) on `docs/library/sources/AGENTS.md` and passed on the next run.
- The four screenshots in `docs/evidence/telemetry-2026-12/` were captured from the browser preview at 1440×900 and 2×; the fixture's switch is on to show the queue, and the real default is off.

## Open questions for the owner

1. Should the local usage table have a retention limit? It is metadata only and small, so none was added.
2. Should Settings show per-conversation usage, or only the summary? Only the summary ships here.
3. Is a first-class "continue when done" toggle on `send_message` wanted, so a caller does not have to call the separate tool? The notice already names the tool.
4. The telemetry endpoint is the owner's Supabase edge function. This lane does not deploy it and does not hold its key: the release build reads `vars.RETINUE_TELEMETRY_ANON_KEY`, and without it Settings says the build cannot send. The live receiver at `dashboard.synthet.me` accepts the project's `sb_publishable_…` key (owner, 12 December 2026), so that is what the repository variable must hold. Two things are needed before a release can turn it on: the function deployed at the recorded URL with the schema in `docs/ipc-contract.md`, and that variable set to the project's publishable key.
