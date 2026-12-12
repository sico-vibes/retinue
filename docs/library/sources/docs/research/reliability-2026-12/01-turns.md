# 01 · Turns that hang or die silently

Area 1 of the reliability audit. Evidence key and scope are in [README.md](README.md).

The path a turn takes: `prompting.rs` reserves a turn, activates (or resumes) a provider process, writes the prompt, and spawns `turn_events.rs::forward_events` to translate the adapter's event stream into database rows and daemon events. Every adapter (`claude`, `codex`, `acp` — which is OpenCode, Grok Build, Cursor, Qwen and Antigravity in this tree; the 3 December amendment keeps Grok Build and Antigravity — and `pi`) owns a child process and a reader task that feeds that stream.

## What already works

Worth stating first, so nobody rebuilds it.

- **The silence watchdog is sound.** `TURN_START_LIMIT` 45 s, `RESUMED_TURN_START_LIMIT` 180 s, `TURN_SILENCE_LIMIT` 300 s, widened ×6 (`RUNNING_TOOL_FACTOR`) while a provider tool is open, suspended while the session is `waiting_permission`. Its failure path clears `active_turns`, removes and closes the session, records `watchdogInterrupted`, and emits `turn.error` with a sentence naming the agent and the window (`crates/retinue-daemon/src/turn_events.rs:104-117, 203, 251-269, 296-355`). [V]
- **A child that dies mid-turn is reported by every adapter**, not swallowed into silence: Claude `lib.rs:976-985`, Codex `lib.rs:568-575`, ACP `lib.rs:471-491`, Pi `lib.rs:480-483`. [V]
- **Auto-retry cannot spin.** `after_failed_turn` is called from several places for one turn (`turn_events.rs:68`, `:353`, `:960`; `prompting.rs:858`; `sessions.rs:661`), but it returns when `retryDecision` is already set and claims atomically (`retry.rs:229-235, 263`), and the attempts are capped at 3 (overloaded) and 2 (rate-limited) with exponential backoff (`retry.rs:16-20, 164-192`). [V]
- **Restart recovery rewrites every volatile state** to `error`/`offline`, deletes stale reservations and closes cards owned by a dead adapter (`crates/retinue-storage/src/lib.rs:6807-6835`), and a global sweep closes tool rows left `running` by an ended turn (`lib.rs:363-367`, called at `:374`). [V]

## Findings

### T1 · The event stream can end without finalising its turn — high impact, small fix

`forward_events_with_timeouts` breaks out of its loop whenever the adapter channel ends: `let Some(ev) = received else { break; };` (`crates/retinue-daemon/src/turn_events.rs:368`). After the loop it flushes buffered text and clears the "now" note (`turn_events.rs:966-967`) and nothing else. There is no check of `watched_turn`: no `update_turn_outcome`, no `update_session_state`, no `st.active_turns.remove`, no `turn.error`.

What that leaves behind, if a turn was live:

- the session row stays `working` (or `starting`), so the transcript's Stop button keeps ticking up;
- `active_turns` keeps the mapping, so `session_prompt_impl` refuses every new message with "this session already has an active turn" (`prompting.rs:422`), and `session.resume` answers "already active";
- queued prompts never drain, because the queue is released from the terminal-event paths;
- the dead handle stays in `st.sessions`, so `activate_session` short-circuits (`sessions.rs:614`).

Recovery in-process: none. Only `session.close` (`sessions.rs:844`) or a daemon restart repairs it, which is what restart recovery exists for (`lib.rs:6807`).

How it is reached, given every adapter does send `Error` on a mid-turn exit:

- **R2 · the ACP sink can swallow the exit event.** `retinue-adapter-acp/src/lib.rs:123-127` sets `closed` when the daemon's receiver refuses an event, and `:146-149` then makes every later `enqueue` return `Err(())` without sending. The exit `Error` and `UsageReport` at `:483`/`:490` are `let _ = ...enqueue(...)`, so they disappear. [V]
- **A panic** in an adapter reader task, or in a future adapter that forgets the guarantee, drops the sender with no event.

Owner-visible failure: the conversation says "Working" for hours; every message the owner sends is rejected as "already has an active turn"; Stop does not clear it (see T2). Likelihood **medium** (low per turn, but permanent once hit). Fix **small**: at `:368`, if `watched_turn.is_some()`, run the same finalisation `finish_turn_failed` runs, with a sentence like "The agent stopped sending updates, so Retinue closed this turn."

### T2 · Stop has no deadline, no retry and no honest result — high impact, small fix

`session.cancel` reaches `cancel_session_turn_matched(.., expected = None, ..)`. That function writes `cancelling` (`sessions.rs:787-788`) and then awaits the adapter with **no timeout**: `let cancelled = active.adapter.cancel(&active.handle).await;` (`sessions.rs:825`). The checked variant used by `delegation.cancel` does bound it at 6 s (`sessions.rs:746`). [V]

Consequences:

- **`cancelling` has no watchdog.** The only reset is `restore_cancel_state*` (`turn_events.rs:24-39`), called from the error and timeout arms (`sessions.rs:762, 768, 830`). If `cancel()` returns `Ok` but no `TurnCancelled` ever arrives — e.g. Claude's cancel is "kill the process" (`retinue-adapter-claude/src/lib.rs:1335-1347`) and the reader task has already ended — the session stays `cancelling` for the life of the daemon.
- **A stop with no live turn fails and drops the retry first.** `cancel_session_turn` calls `retry::cancel_pending(.., notify=false)` before it looks for a live turn (`sessions.rs:690-693`); with none it answers `not_found` (`sessions.rs:797-799`). The pending auto-retry is gone, no notice is appended, and the RPC fails.
- **Codex refuses in one branch.** With no recorded turn it returns `Unsupported("there is no active Codex turn")` (`retinue-adapter-codex/src/lib.rs:1831`), which the daemon turns into "restore to working" plus a 400 (`sessions.rs:829-831`).

The window never sees any of it: `cancelTurn` is `try { await doRpc('session.cancel', …) } catch { /* inline */ }` (`apps/desktop/src/ui/App.tsx:2558`), and the companion's `onCancelTurn` chains `.then()` with no catch (`App.tsx:3266`). [V]

Owner-visible: "Stopping…" forever, or a Stop that does nothing and says nothing. Likelihood **high** (any stop after a crash or a start/turn race). Fix **small**: the same 6 s bound on this path; a `cancelling` watchdog (~10 s) that finalises the turn as cancelled; and return `{cancellationRequested:true, retryCancelled:true}` when only a retry was dropped.

### T3 · A dead provider process is never retired (Pi, and Claude while idle) — medium impact, small fix

Adapters that self-heal: Codex `resume_after_crash` (`retinue-adapter-codex/src/lib.rs:629-637`), ACP the same (`retinue-adapter-acp/src/lib.rs:1625-1627`). Claude's `prompt` does not check `closed` at all (`retinue-adapter-claude/src/lib.rs:1195-1253`); it writes into a pipe whose writer task has ended and fails at `:1245`.

Whether the dead handle is then evicted depends entirely on `retry::note_failure`, which decides "crashed" from the failure class and a list of message fragments (`retry.rs:586`): `"process exited"`, `"app-server exited"`, `"stream disconnected"`, …:

- **Pi** says `"Pi stopped before the turn finished."` (`retinue-adapter-pi/src/lib.rs:481`), matches none, so `watchdogCrashed` is never set and `finish_turn_failed` skips its only cleanup (`turn_events.rs:53-56`). The dead session stays installed; every later turn fails at `retinue-adapter-pi/src/lib.rs:600` ("Pi is not reading its input"). [V]
- **Claude** exits while idle (crash, OOM, antivirus, a killed pipe) and emits nothing, because the exit reporter only fires `if reader.active_turn` (`lib.rs:976`). The next prompt fails with a `Process` error, which `adapter_failure_class` maps to `"other"` (`provider_errors.rs:22-23`) — not "crashed" — so the session stays and every later send fails with "The turn could not be completed." [V]

No UI path calls `session.close` (no `session.close` anywhere in `apps/desktop/src`), so the conversation is unusable until the app restarts. Likelihood **medium**. Fix **small**: check `closed`/`try_wait` in Claude's `prompt` (and Pi's) and return a class the daemon treats as a crash, or reuse the `resume_after_crash` shape the other two adapters already have.

> Note, 10 December 2026: the 3 December amendment to `AGENTS.md` retires Pi, Qwen and Cursor (Cursor becomes Grok Build) and keeps five agents. This entry describes the tree this audit read, which still contains `retinue-adapter-pi`; the Pi half of the finding disappears with that adapter, and the Claude half — no `closed` check, `Process` classed as `"other"` — stands for as long as Claude Code is supported.

### T4 · Non-JSON stdout is dropped without a trace — medium impact, small fix

Every adapter parses each line and silently skips what is not JSON: Claude `lib.rs:889`, Codex `lib.rs:358-360`, ACP `lib.rs:400-402`, Pi `lib.rs:624`. None counts the skipped lines. A CLI that prints its failure as text, or drifts off its protocol version, produces no error; the turn ends on the silence watchdog and is reported to the owner as a *timeout* ("X sent nothing for 5 minutes"), which is the wrong sentence and hides the real cause. Claude already keeps a bounded stderr tail for exactly this (`lib.rs:29-45, 977`) and folds it into the timeout diagnostic (`provider_errors.rs:161-184`); the other three do not. [V]

Likelihood **medium**. Fix **small**: count skipped lines and keep the last one in the adapter diagnostic; add it to the timeout detail.

### T5 · Codex discards its own output if `turn/started` is missed — low impact, medium fix

`retinue-adapter-codex/src/lib.rs:420-427` records the turn id only when the thread id matches; `:429-437` drops every `item/*` event while the id is unknown; `:468` honours `turn/completed` only when the id matches. If `turn/started` is missed (a resumed thread, a reconnect, an app-server restart), Codex's real work is discarded and the old turn never ends on the adapter side, so the daemon kills it on the 45 s window and the owner reads "Codex did not start answering within 45 seconds" while Codex was answering. [V]

Likelihood **low-medium**. Fix **medium**: accept `turn/completed` for the routed thread when no turn id is known.

### T6 · A timed-out Codex turn keeps running on the provider — medium impact, small fix

On a silence timeout the daemon closes the session and resumes it (`turn_events.rs:302-321`). Codex's `close_session` only detaches the route (`retinue-adapter-codex/src/lib.rs:1917-1923`); it never sends `turn/interrupt`. The app-server turn keeps going, its notifications are dropped because the route is gone (`:373`), tokens keep being spent on work nobody will see, and the resumed process receives the retry prompt into a thread that is still busy. [V]

Likelihood **medium**. Fix **small**: interrupt an unfinished turn before detaching.

### T7 · A timeout is retried as "overloaded", so one stuck turn costs ~17 minutes — medium impact, small fix

`retry.rs:594` turns any `timeout` or `process_error` into an `Overloaded` hint, and `:16, 167` grant 3 attempts at 5/10/20 s. With `autoRetry` on, a 300 s silence failure is retried three times with "Please continue." (`retry.rs:373`) before the owner sees a final failure — and for T3-style dead handles each retry fails immediately. [V]

Likelihood **medium** (experiment on). Fix **small**: timeouts get at most one continuation, or none.

### T8 · The window never times out a silent turn — high impact as a multiplier, small fix

*Implemented 10 December 2026 (see README §7): a quiet turn now says so in the composer, with Stop beside it.*

`RunningNow.tsx` treats `starting`/`working`/`cancelling` as moving (`apps/desktop/src/ui/RunningNow.tsx:13, 34`) and its elapsed timer only counts up; the companion does the same (`Companion.tsx:727`). `sessionActivity.ts` records the last thing heard per conversation (`sessionActivity.ts:5, 15-17`) but nothing reads it to decide staleness. So T1, T2 and T3 all present the same way to the owner: "Working for 3h 12m", forever, in both the window and the pill. [V]

Fix **small-medium**: after N minutes of local silence on a `working` session, show "No word from the agent" beside Stop, using the map that already exists.

### T9 · The event forwarder busy-polls every open conversation — low impact, small fix

With no active turn, the loop wakes every 100 ms per session: `tokio::time::timeout(Duration::from_millis(100), rx.recv())` then `continue` (`turn_events.rs:363-366`). That is 10 wake-ups a second for every conversation that ever activated a provider, for the life of the process. Combined with the fact that sessions are never idle-closed except by the CLIs' own shutdown (`schedule_idle_shutdown` in Codex `:582` and ACP `:523`; Claude has none), a day of use leaves N agent processes and N polling loops. [V]

Fix **small**: poll at 1-2 s when idle (the flush window already forces a wake when text is buffered), and retire a session after a long idle period.
