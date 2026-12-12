# Retinue reliability audit, December 2026

Date: 10 December 2026. Research only: no product code changed, no commit made, the app was not started, no test suite was run and the owner's database was not opened.

Scope: turns that hang or die; the window losing the daemon; data safety; unbounded growth; flaky tests. Repository state: `main` at `8d638c77` ("docs: record the 0.2.0-beta.20 release").

Evidence key:

- **[V]** verified by reading the repository source in this session, with `path:line`.
- **[U]** unverified: an inference, or something this machine cannot measure without running the app.
- Nothing here is **[M]** — measured at runtime — because the brief is a read-only audit.

Per-area detail: [01-turns.md](01-turns.md), [02-window-daemon.md](02-window-daemon.md), [03-data-safety.md](03-data-safety.md), [04-growth.md](04-growth.md), [05-flaky-tests.md](05-flaky-tests.md).

## 1. Verdict

Retinue's reliability problem is not the watchdog, the retry policy, the database or the event log. Those are well built and, in places, unusually careful: migrations are transactional with a verified copy and a real undo, the silence watchdog widens while a tool runs and stands down while the owner is asked, auto-retry is capped and idempotent, a background upkeep loop already deals with the 1.3 GB database problem, and the window reconnects through snapshot-plus-replay with a cursor.

The problem is **the edges**: what happens when a stream ends without a terminal event, when a stop does not confirm, when a provider process dies while idle, when a socket is open but dead. Each edge has no backstop, and each ends in the same owner-visible state — **a conversation that says "Working", forever, where every message is refused and Stop does nothing** — because the window also has no concept of a turn that has gone quiet.

Three of the 15 items below are the whole difference between "a crash" and "a wedged app": a finaliser when the event stream ends (1), a deadline and an honest result on Stop (2), and eviction of a dead provider handle (3). The rest are quieter: a phone that can wedge itself offline forever (6), a backup that is not a snapshot of one moment (9), an import with no way back (10), and ten flaky tests that turn a red build into background noise (15).

Nothing here requires a redesign, and every item is small or medium.

## 2. What is already sound

Listed so nobody rebuilds it (evidence in the per-area files):

- The silence watchdog: 45 s start / 180 s resumed start / 300 s silence, ×6 while a tool runs, suspended during a permission card, and its failure path always clears state and emits `turn.error` with a sentence naming the agent and the window.
- Auto-retry: capped at 3 (overloaded) / 2 (rate-limited), exponential with jitter, idempotent across the several call sites, restarted-work aware, and cancellable.
- Storage: WAL enforced fatally, `synchronous=FULL`, per-migration transactions with the version bump inside them, a verified pre-migration copy and a restore path, restart recovery in one transaction.
- Event replay: persisted `app_events`, `events.replay` with a cursor, `replayAvailable:false` when the cursor is trimmed, and snapshot-then-replay with dedupe on every client.
- Growth: the upkeep loop, daily rotating logs with a 14-file/20 MB cap, remote activity capped at 500, memory versions capped per note, drafts capped with a TTL.
- Process control: every child in its own job object/process group (`retinue-process/src/lib.rs:78-259`), killed on drop.
- Every adapter reports a mid-turn child exit; the gap is only the *idle* exit and the class mapping.

## 3. The ranked top 15

Ranked by owner impact × likelihood ÷ fix size. "A" is the Rust lane (daemon, adapters, shell); "B" is the TypeScript window lane. No item in A and no item in B touches a file the other lane owns.

| # | Item | Area | Lane | Fix |
|---|---|---|---|---|
| 1 | The event stream can end without finishing its turn | turns | A | small |
| 2 | Stop has no deadline and reports nothing on failure | turns | A | small |
| 3 | A dead provider process is never retired (Pi, Claude idle) | turns | A | small |
| 4 | No heartbeat, so a half-open socket is never noticed | window | A | medium |
| 5 | The window cannot tell "working" from "gone quiet", and hides a failed Stop | turns/window | B | small-medium |
| 6 | The phone drops `replay.gap`, so it can stay offline forever | window | B | small |
| 7 | Sessions are never retired; each keeps a 10 Hz poll loop | turns/growth | A | medium |
| 8 | A timed-out Codex turn keeps running on the provider | turns | A | small |
| 9 | A backup is not a snapshot of one moment | data | A | medium |
| 10 | Import has no pre-import copy and "replace" is irreversible | data | A | medium |
| 11 | Non-JSON provider output is dropped without a trace | turns | A | small |
| 12 | A timeout is retried as "overloaded", costing ~17 minutes | turns | A | small |
| 13 | A failed git read reads as "no work to lose" at worktree removal | data | A | small |
| 14 | "Connected" is set from an RPC, not the socket; replay is one batch | window | B | small |
| 15 | The ten worst timing-dependent tests | tests | A (+B) | small each |

Order within a lane: 1 → 2 → 3 → 7 (they share `turn_events.rs` / `sessions.rs`), then 4, 8, 11, 12 (independent), then 9 → 10, then 13, then 15. If a second Rust lane is wanted, the clean split is **turn lifecycle** (1, 2, 3, 4, 7, 8, 11, 12) against **persistence** (9, 10, 13, 15); they share no files.

### 1. Finish the turn when its event stream ends — Lane A

**Task.** `forward_events_with_timeouts` breaks at `crates/retinue-daemon/src/turn_events.rs:368` when the adapter channel closes and then only flushes text (`:966-967`). If a turn was live (`watched_turn.is_some()`), finalise it exactly as `finish_turn_failed` does (`:44-73`): outcome `error`, failure class `provider_error`, session state `error`, `active_turns` released, `session.changed`, and a `turn.error` whose message is "The agent stopped sending updates, so Retinue closed this turn." **Why.** Otherwise the session stays `working`, every prompt is refused with "already has an active turn" (`prompting.rs:422`), the queue never drains and only `session.close` or a restart helps. Reachable through ACP's closed sink (`retinue-adapter-acp/src/lib.rs:123-149`) and any reader-task panic. **Do not touch** the silence-watchdog branch above it. **Test.** A unit test that drops the sender mid-turn and asserts state, event and `active_turns`. **Gate.** `cargo test -p retinue-daemon turn`.

### 2. Give Stop a deadline and an honest answer — Lane A

**Task.** In `cancel_session_turn_matched` (`crates/retinue-daemon/src/sessions.rs:730-840`), bound `active.adapter.cancel(…)` at `:825` the way the checked path already bounds it at `:746` (6 s), and when the bound expires restore the state and return a timeout error rather than leaving `cancelling`. Add a `cancelling` watchdog (~10 s) that finalises the turn as cancelled if no adapter event arrives, and return `{cancellationRequested:true, retryCancelled:true}` when there was no live turn but `retry::cancel_pending` (`:690-693`) removed one. **Why.** `cancelling` has no timer and the only reset is `restore_cancel_state*` (`turn_events.rs:24-39`); a Stop after a crash, or with a Codex turn id the adapter has forgotten (`retinue-adapter-codex/src/lib.rs:1831`), ends in a session that can never work again — and the window swallows the error (`App.tsx:2558`). **Do not touch** the delegation path's 6 s behaviour. **Test.** Extend `phase1_tests.rs` stop tests: a cancel that never confirms, and a cancel with no live turn. **Gate.** `cargo test -p retinue-daemon cancel`.

### 3. Retire a dead provider handle — Lane A

**Task.** Make a provider process that has died be evicted and, on the next send, restarted. Two parts: (a) `ClaudeAdapter::prompt` should check `closed`/`try_wait` before writing (`crates/retinue-adapter-claude/src/lib.rs:1195-1253`) and return a `Process` error it can name, or adopt the `resume_after_crash` shape Codex (`retinue-adapter-codex/src/lib.rs:629`) and ACP (`retinue-adapter-acp/src/lib.rs:1625`) already have; (b) classify a crash from evidence, not message text — `retry::note_failure` matches a fixed phrase list (`retry.rs:586`) and `adapter_failure_class` maps `AdapterError::Process` to `"other"` (`provider_errors.rs:22-23`), so Pi's "Pi stopped before the turn finished" (`retinue-adapter-pi/src/lib.rs:481`) and Claude's idle exit never set `watchdogCrashed`, which is the only cleanup `finish_turn_failed` has (`turn_events.rs:53-56`). **Why.** The conversation then fails every send ("The turn could not be completed") until the app restarts; no UI path calls `session.close`. **Do not touch** the mid-turn Error emission, which works. **Test.** A fake adapter that exits between turns, then a prompt that must succeed on a fresh process. **Gate.** `cargo test -p retinue-adapter-claude -p retinue-daemon retry`.

### 4. Add a heartbeat to the loopback socket — Lane A

**Task.** Send a client Ping every 20-30 s from the shell's socket loop and impose a read deadline; treat a missed window as a disconnect (`apps/desktop/src-tauri/src/lib.rs:1292-1305`). Have the daemon answer Pings and optionally send its own (`crates/retinue-daemon/src/main.rs:656-671`). Consider polling `daemon.health` (`router.rs:318`) from the window as a second signal. **Why.** After sleep/resume or a Wi-Fi flap a TCP socket can stay open and silent, so no close fires, the banner never appears and the transcript freezes while the owner keeps approving cards. **Do not touch** the supervisor's process backoff. **Test.** A fake server that accepts the socket and then goes silent; the shell must emit `daemon-connection false` within one window. **Gate.** `cargo test -p retinue-desktop` (short path worktree) and `cargo test -p retinue-daemon ws`.

### 5. Tell the owner when a turn has gone quiet, and when Stop failed — Lane B

**Task.** Two changes in the window. (a) When a session is `working`/`starting`/`cancelling` and `sessionActivity.lastSessionActivity(id)` is older than a threshold (start at 3 minutes), show a quiet line beside Stop — "No word from the agent for 3 min" — and offer Stop and Close (Close needs the daemon RPC `session.close`). (b) Stop must not fail silently: `cancelTurn` (`apps/desktop/src/ui/App.tsx:2558`) currently swallows every error, and the companion's `onCancelTurn` (`:3266`) chains `.then()` with no catch; surface the error the way the composer already does and keep the turn live. **Why.** Every daemon-side hang (items 1, 2, 3) reaches the owner as an eternal "Working for 3h 12m" (`RunningNow.tsx:13,34`); this is what turns a rare daemon defect into "it just sits there". **Do not touch** the elapsed timer's format. **Test.** Extend `RunningNow.mounted.test.tsx`; add a cancel-rejection case to `App.companion.mounted.test.tsx`. **Gate.** `npm test --workspace @retinue/desktop`.

### 6. Handle `replay.gap` before the cursor check — Lane B

**Task.** In `apps/desktop/src/remote/remoteTransport.ts:512-519`, test `message.type === 'replay.gap'` (or `replayAvailable === false`) before the `sequence <= cursor` early return, as `webTransport.ts:108` already does; then resync. Add a test with the real frame shape, `"sequence": 0` (`crates/retinue-daemon/src/remote/web.rs:1117-1126`); the existing test uses a gap frame with no sequence (`remoteTransport.test.ts:398-400`). **Why.** A phone offline longer than the 3-day event retention receives a gap, ignores it, reconnects with the same persisted cursor and loops "Reconnecting…" forever, including after a restart. **Do not touch** the backoff schedule or the cursor storage. **Test.** The unit test above. **Gate.** `npm test --workspace @retinue/desktop remoteTransport`.

### 7. Retire idle sessions and stop the 10 Hz poll — Lane A

**Task.** (a) When no turn is active, poll the adapter channel at 1-2 s instead of 100 ms (`crates/retinue-daemon/src/turn_events.rs:363-366`); the delta buffer already forces an earlier wake when text is pending. (b) Give Claude the idle shutdown that Codex (`retinue-adapter-codex/src/lib.rs:582`) and ACP (`retinue-adapter-acp/src/lib.rs:523`) have, or close a session after N idle minutes in `sessions.rs` using the existing `close_session`. **Why.** Every conversation that ever activated a provider keeps its CLI process and a 10 wake-ups-per-second loop for the life of the app; a day of use leaves many processes and much memory. **Do not touch** `WARM_MAX` (2) or the warm-up path. **Test.** A test that an idle session is closed after the injected idle period and that a new prompt reactivates it. **Gate.** `cargo test -p retinue-daemon session`.

### 8. Interrupt a Codex turn before detaching it — Lane A

**Task.** In `CodexAdapter::close_session` (`crates/retinue-adapter-codex/src/lib.rs:1917-1923`), when a turn is unfinished, send `turn/interrupt` (the machinery exists at `:1833-1842`) before `detach_route`. **Why.** On a silence timeout the daemon closes then resumes the session (`turn_events.rs:302-321`); the app-server turn keeps running, its notifications are dropped, tokens keep being spent, and the retry prompt lands in a still-busy thread. **Do not touch** the normal completion path. **Test.** Fake app-server that records an interrupt on close-with-turn. **Gate.** `cargo test -p retinue-adapter-codex`.

### 9. Make a backup one moment in time — Lane A

**Task.** In `export` (`crates/retinue-daemon/src/backup.rs:377-429`), take the bot list, memory, skills, automations and settings from one serialized read (a single read transaction or one snapshot query) rather than six independent transactions, and replace `custom_model_all().unwrap_or_default()` (`:423`) with `?` so a failed read fails the export. **Why.** Today a bot deleted or renamed between two reads produces a document that passes its checksum and silently drops the memory and schedules that referenced it (`backup.rs:795, 823`); a read failure silently writes an empty section while `stats` reports success. **Do not touch** the document format, the checksum or the template (`kind:"template"`) path. **Test.** A read that fails mid-export must return an error, not a partial document. **Gate.** `cargo test -p retinue-daemon backup`.

### 10. Take a verified copy before an import — Lane A

**Task.** Call `verified_backup_named(…, "retinue-pre-import")` (`crates/retinue-storage/src/lib.rs:2668`, used today only by migrations) at the start of the import path in `backup.rs`, before `st.db.backup_import(&plan)` (`:907`), and report its path in the result. **Why.** "Replace" rewrites bots in place (`lib.rs:8615-8636`); a successful wrong import (the wrong file, or replace instead of add) is irreversible today. **Do not touch** the single-transaction application of the plan, which is correct. **Test.** An import that rewrites a bot leaves a verified copy on disk. **Gate.** `cargo test -p retinue-daemon import`.

### 11. Report provider output that is not protocol — Lane A

**Task.** Count lines each adapter's reader cannot parse (Claude `:889`, Codex `:358-360`, ACP `:400-402`, Pi `:624`), keep the last one bounded and redacted, and include it in the adapter diagnostic used by the timeout detail (`provider_errors.rs:161-184`). **Why.** A CLI that prints its failure as text, or drifts off its protocol, produces no error at all and is reported as "sent nothing for 5 minutes", which hides the real cause. **Do not touch** the Claude stderr tail, which already works. **Test.** A fake adapter that prints one text line then goes quiet; the timeout detail must name it. **Gate.** `cargo test -p retinue-adapter-acp -p retinue-daemon provider_errors`.

### 12. Do not retry a timeout three times — Lane A

**Task.** In `retry.rs:594`, stop mapping `timeout` onto an `Overloaded` hint (keep `process_error`). Timeouts get at most one continuation, or none. **Why.** With `autoRetry` on, a 300 s silence failure is retried three times at 5/10/20 s with "Please continue." (`retry.rs:16, 167, 373`) before the owner sees a failure — about 17 minutes for a turn that already hung once. **Do not touch** the overloaded/rate-limited policy for real provider signals. **Test.** `retry::decide` with a timeout hint declines. **Gate.** `cargo test -p retinue-daemon retry`.

### 13. Never read a failed git command as "clean" — Lane A

**Task.** In `crates/retinue-daemon/src/worktree_cleanup.rs:226-227`, make the dirty and ahead counts `Option<u64>` and treat `None` as "unknown, refuse to proceed" rather than 0; re-check dirty/unpushed immediately before any `--force` removal (including the merge path, `proposals.rs:907-915` → `worktree.rs:294`). **Why.** A git failure (missing binary after an update, a stale `index.lock`, an ACL change) silently removes the "… would be lost" confirmation, and on a forced path deletes the copy and then the branch with `-D` (`:313-314`). **Do not touch** the recomputed-list guard or the `retinue/` branch check, which are correct. **Test.** A scan with a broken git path must mark the entry unknown and refuse. **Gate.** `cargo test -p retinue-daemon worktree`.

### 14. Separate "RPC reachable" from "socket live", and loop the replay — Lane B

**Task.** (a) Keep `rpcReachable` apart from `socketLive`: `refresh()` must not set `connected` before a `daemon-connection true` (`App.tsx:1098, 1390-1398`). (b) Loop `events.replay` until a short batch, or have the daemon return `truncated:true` (`router.rs:304-316`) and refetch the snapshot when it is set. **Why.** Today one successful RPC flips the banner to "Back online" and stops the poll even when the event socket never came back; and a window that missed more than 1,000 events applies the first 1,000 and calls itself current. **Do not touch** the snapshot-then-replay order or `applyEvent`'s dedupe. **Test.** `App.lifecycle.mounted.test.tsx`: a socket that stays down while RPCs succeed must keep the banner and the poll.

### 15. Fix the ten worst timing-dependent tests — Lane A, plus one in B

**Task.** Work [05-flaky-tests.md](05-flaky-tests.md) top to bottom: replace fixed sleeps with the ordering or barrier the test actually means (explicit timestamps, injected clocks, fake timers, awaited signals). The nine Rust ones are Lane A files (`team_p7_tests.rs`, `phase1a_tests.rs`, `phase1_tests.rs`, `phase2a_tests.rs`, `machines_tests.rs`, `subbots_tests.rs`, `channels_tests.rs`, `handoff_tests.rs`, `preview.rs`); item 5 there is Lane B (`ComposerControls.mounted.test.tsx:301,311`). **Why.** Red builds with no product cause, and two of them (orderings) can hide a real regression as "flaky". **Do not weaken any assertion**; make the timing explicit instead. **Gate.** `cargo test -p retinue-daemon` (full) and `npm test --workspace @retinue/desktop`.

## 4. Worth doing next, lower rank

Same format, one line each: usage written but announced even when the write failed (`turn_events.rs:701,740,748`); no `busy_timeout` on the writer (`lib.rs:2769`); `update_turn_outcome` in three autocommit statements (`lib.rs:7244-7267`, mitigated by restart recovery); streamed text read-modify-write (`lib.rs:7073-7079`); skills land after the import commit (`backup.rs:917-937`); three event types never trimmed (`maintenance.rs:59`); four ledgers never deleted (`vault_activity`, `channel_inbox`, `task_run_events`, `delegations`); per-session maps never emptied (`activation_locks`, `deleted_sessions`, `session_gates`); diagnostics failure list uncapped (`diagnostics.rs:144-151`); catalog cache Maps uncapped (`catalogCache.ts:22,168`); the desktop connection listener does not replay its current value (`tauri.ts:331-334`); both windows run the reconnect poll (`App.tsx:1390-1398`).

## 5. What I could not verify

- **Nothing was run.** No app, no `cargo test`, no `npm test`, no database opened. Every statement is source-read; the failure *modes* are certain from the code, the *frequencies* are my judgement.
- **Whether Claude Code's process actually exits while idle** is unverified. The trap (item 3) needs one real exit — a crash, OOM, antivirus kill, or a dead pipe. The consequence is verified; the trigger rate is not.
- **The ACP closed-sink path** (`retinue-adapter-acp/src/lib.rs:123-149`) is reachable only if the daemon's receiver drops an event; I did not construct that case.
- **Whether `session.cancel`'s unbounded await actually hangs** depends on the adapter. ACP's cancel is bounded internally (2 s + 2 s) and always emits `TurnCancelled`; Claude's is a kill; Codex's is 2 s + 2 s. The missing daemon-side deadline is certain; the hang is most likely on Claude's already-dead process and Codex's "no active turn" branch.
- **The phone gap loop** requires a cursor older than the 3-day retention; the code path is certain, the frequency is not.
- **Real flake rates**: no CI history was reviewed, so the ranking is by construction, not by observed red builds.
- **The owner's actual database size and table shares**: not measured (a previous wave recorded 1.3 GB before the cleanup).
- **Machine-link gap handling end to end**: `machine_stream.rs` timing looks healthy and is tested, but I did not trace a far-side gap through the taking machine.

## 6. Proposed skill text

For `.claude/skills/retinue-development/references/lessons/daemon.md`, at the top (the skill is living; the Director applies this because this lane changed no product code):

> ## 2026-12-10 · Daemon · a turn that ends without a terminal event is never finalised
>
> **Symptom.** A conversation stays "Working" indefinitely; every message is refused as "this session already has an active turn"; Stop does nothing. Only a restart helps.
>
> **Root cause.** `turn_events.rs:368` breaks out of `forward_events_with_timeouts` when the adapter channel closes and finalises nothing. Every adapter reports a mid-turn child exit, so this is only reached when that report is lost — the ACP sink turns `enqueue` into a no-op after one refused event (`retinue-adapter-acp/src/lib.rs:123-149`), a reader task panics, or a new adapter forgets the contract.
>
> **Fix.** Treat a channel end with a live `watched_turn` as a failed turn: same fields as `finish_turn_failed` (`turn_events.rs:44-73`). Do not rely on the sender-side guarantee.
>
> **How to avoid.** When you add an adapter, emit `AgentEvent::Error` on any exit with a turn in flight **and** prefer a class the daemon maps to `process_error`; a `Process` error is currently classed `"other"` (`provider_errors.rs:22`), so `finish_turn_failed` never evicts the dead handle.

For `references/verification.md`, a short note under the flaky-test guidance:

> **Timing tests.** Never separate two writes with `sleep` to make an ordering assertion; write the timestamp explicitly. Never prove "nothing happened" with one fixed wait; await a barrier and then a quiescence tick. `crates/retinue-daemon/src/team_p7_tests.rs:443` and `phase1a_tests.rs:81` are the current examples of what not to do.

## 7. Lane B, implemented (10 December 2026)

Items 5, 6 and 14 of section 3 are implemented in this worktree. No product Rust changed.

| Item | Files | Tests |
|---|---|---|
| **5 · a quiet turn, and a Stop that reports** | `apps/desktop/src/ui/turnQuiet.ts` (new: the window, the sentence, the hook), `ui/turnStop.ts` (new: the one stop path), `ui/PromptQueue.tsx` (`quiet` on `ComposerStatus`), `ui/composer.css` (one rule), `ui/App.tsx` (wiring, four stop call sites) | `ui/turnQuiet.test.ts`, `ui/turnStop.test.ts`, `ui/PromptQueue.mounted.test.tsx`, `ui/App.lifecycle.mounted.test.tsx` (the quiet line appears after 3 minutes and Stop is still there; a refused Stop shows one sentence) |
| **6 · the phone handles `replay.gap`** | `apps/desktop/src/remote/remoteTransport.ts` (the gap is checked before the cursor) | `remote/remoteTransport.test.ts` — the real frame, `sequence: 0`, after a cursor of 7 |
| **14 · "connected" from the socket; a replay applied in chunks** | `apps/desktop/src/ui/replay.ts` (new: page reading, chunked apply, paint yield), `ui/App.tsx` (`settleConnection`, the socket ref, the chunked replay, the late-event drain, the slower fallback poll) | `ui/replay.test.ts` (paging, chunk sizes, one publish per chunk, a bounded loop), `ui/App.lifecycle.mounted.test.tsx` (an RPC success never clears a dropped socket; 1,001 events are read `20 → 1020` and the last one lands) |

Demos, both on the existing live `stoppable` fixture:

- `turn-quiet` — `/?…&demo-live=stoppable&demo-quiet-turn`: the composer says "No word from the agent for a while. Stop ends it." and the Stop button stays beside it. The flag shortens the quiet window to three seconds and the clock to one second, so nothing waits on real minutes.
- `workflow-session.cancel-timeout` — Stop on a live turn, with the daemon's own refusal: "Stop failed. The agent did not confirm the stop. The turn may still be running." It is generated from `workflowRoutes['session.cancel']`, so `demoCoverage` checks it like the other workflow demos.

Two corrections to the audit, found while implementing:

1. **The failed Stop was not swallowed.** `cancelTurn` went through `doRpc`, which sets the window's error line before rethrowing (`ui/App.tsx:1759-1766`). The real defects were the companion and the session rail chaining `.then()` with no catch (an unhandled rejection) and four copies of the same call. The fix keeps the visible error and removes the rest.
2. **Item 14's second half is about painting, not correctness.** The old one-shot apply was correct but ran 1,000 events in one task; the new path pages and yields, and the late-event drain closes a gap the chunked apply would otherwise open.

Not verified: any of it at runtime. No browser was available, so the two demos are registry-checked, not seen; and the phone fix is proven at the transport unit level, not against a phone.
