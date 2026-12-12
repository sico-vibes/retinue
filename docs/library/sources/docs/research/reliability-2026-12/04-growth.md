# 04 · Unbounded growth

Area 4 of the reliability audit. Evidence key and scope are in [README.md](README.md).

## The headline

This area is in much better shape than a first look suggests. Retinue already has a background upkeep loop born from a 1.3 GB database (`crates/retinue-daemon/src/upkeep.rs:1-22`): a verified pre-cleanup copy, 200-row batches, a resumable cursor, and a `VACUUM` left to the owner. Logs rotate daily with a 14-file and 20 MB total cap (`diagnostics.rs:306-313, 32, 367`). Remote activity is capped at 500 (`lib.rs:7840`). Memory versions are capped at 10 per note (`lib.rs:8228`). Drafts are capped at 40 with a 2-hour TTL (`draftStore.ts:18-21`). [V]

So the useful output here is a short list of what the loop **does not** cover.

## What the upkeep loop does

| Job | Cadence | Effect |
|---|---|---|
| `slim_old_rows` | first pass 45 s after boot, then every 6 h | strips provider `raw` from old `tool_calls`/`file_changes`/`permission_requests` rows (`upkeep.rs:69-125`) |
| `trim_old_events` | same | deletes `app_events` older than 3 days, in batches (`upkeep.rs:130-156`, `maintenance.rs:247-267`) |
| `vacuum_steps` | same | `PRAGMA incremental_vacuum` a few pages at a time (`upkeep.rs:161-179`) |

## Findings

### G1 · Three event types are never trimmed, so `app_events` still grows forever — medium impact, small fix

`PROTECTED_EVENTS = 'turn.error','session.context.updated','session.context.reset'` (`crates/retinue-storage/src/maintenance.rs:59`), and the delete excludes them (`:255-267`). Every failing turn adds one row for the life of the database, and `session.context.updated` is emitted on most turns that report usage (`turn_events.rs:727`). Retention is age-based only on the rest (`:50`). [V]

The comment at `maintenance.rs:19-21` says the *newest* context rows are kept; the code keeps all of them.

Owner-visible: steady, unbounded growth on a long-lived install, and a `storage.maintenance` page that keeps recommending compaction. Fix **small-medium**: a row cap per protected type (e.g. keep the newest 5,000), or drop `session.context.updated` from the protected list.

### G2 · Four ledgers are never deleted at all — medium impact, medium fix

| Table | Created | Deleted |
|---|---|---|
| `vault_activity` (every fill, reveal and refusal — the audit ledger) | `vault.rs:42` | never |
| `channel_inbox` (every inbound Telegram/WhatsApp message) | `channels.rs:38` | never (`UPDATE` only, `channels.rs:154`) |
| `task_run_events` (every board-task run step) | `lib.rs:1345` | never |
| `delegations` (one per assignment, kept at `completed`) | `lib.rs:1389` | never (state update only, `lib.rs:5177`) |

`app_events` is trimmed on purpose because the window replays it; these four are history with no reader that needs all of it. [V]

Owner-visible: slow growth, mostly invisible until a backup or compaction is slow. Fix **medium**: add these to the upkeep pass with an age cap (90 days for run events and inbox, 180 for activity), or a per-conversation cap.

### G3 · The usage ledger and every message are kept forever, by design — state the policy, do not change it silently

`usage_events` and `messages` have no retention and no delete except `session_delete` (`lib.rs:4621, 4626`). That is defensible (the Analytics page and the transcript need them), but it is the reason a heavy user's database keeps growing after the one-off 1.3 GB cleanup. [V]

Recommendation: not a bug; decide and document a policy (e.g. Analytics keeps 24 months of daily aggregates, not per-turn rows). Fix **large**, and it is a product decision, not a reliability patch.

### G4 · Three per-session maps are never emptied — small impact, small fix

| Map | Inserted | Removed |
|---|---|---|
| `activation_locks` | one `Arc<Mutex>` per activated conversation (`sessions.rs:599-601`) | never — no `remove`/`retain` exists |
| `deleted_sessions` | one id per deleted conversation (`router.rs:271, 534`) | never |
| `session_gates` | one gate per gated conversation (`turn_events.rs:6-9`) | only in `close_session` (`sessions.rs:860`), not in `session.delete` (`router.rs:271`) |

Each entry is tiny, so this is a slow leak, not a crash — but it is unbounded for the process lifetime and trivially fixable in the same place the delete already runs. [V]

Fix **small**: remove all three on `session.delete` (and let `activation_locks` be removed when its guard drops).

### G5 · `diagnostics` failure records have no cap — small impact, small fix

`crates/retinue-daemon/src/diagnostics.rs:144-151` pushes a `FailureRecord` for every recorded failure and never trims. The bundle itself is capped at 200 events (`:36`), but the in-memory list is not. [V]

Fix **small**: a ring buffer of the newest N (say 200).

### G6 · Frontend caches that outlive their keys — small impact, small fix

`catalogCache` keeps an in-memory `entries` Map keyed by `(method, runtimeId, …)` (`catalogCache.ts:22`) and a separate `errors` Map (`:168`) that is only deleted on an explicit revalidate. The localStorage mirror is capped at 40 (`:19, 46`); the Maps are not. A session that switches runtimes all day grows them without bound. [V]

Fix **small**: cap both Maps (the localStorage cap is the natural number), or clear `errors` when its key succeeds.

## What I did not measure

No database was opened and no app run, so every size here is inferred from the schema and the write sites, not from the owner's file. The one measured figure available from a previous wave is in `docs/research/performance-2026-11.md` (1.3 GB before the cleanup, 982 MB of tool payload, 166 MB of events). [U]
