# 03 · Data safety

Area 3 of the reliability audit. Evidence key and scope are in [README.md](README.md).

## What already works (do not spend effort here)

- **WAL is enforced and its absence is fatal**, not silently ignored: `lib.rs:2818-2822` returns an error when `PRAGMA journal_mode=WAL` does not answer `wal`, and the schema batch repeats `journal_mode=WAL; synchronous=FULL` (`crates/retinue-storage/src/lib.rs:2929`). [V]
- **Every numbered migration is one `Immediate` transaction with the version bump inside it**: backup → transaction → DDL → `schema_migrations` row → `PRAGMA user_version` → commit (`lib.rs:2165-2184`; same shape at `:2244-2261`, `:2687-2721`, `:495-505`). A kill mid-migration rolls back; a newer file is refused (`lib.rs:2828`). [V]
- **A verified copy is taken before each migration** (`lib.rs:2668-2684`) and a failed migration is restored from it, with the broken file kept as `failed-migration-*.db` (`lib.rs:2728-2745`). [V]
- **Restart recovery is one transaction** that settles live sessions, turns, stale reservations and adapter-owned cards (`lib.rs:6807-6835`). [V]
- **Revert copies before it destroys**: the safety copy is written and length-checked before the destructive git command, over-size and special files are refused (`crates/retinue-daemon/src/git_ops.rs:247-280, 314`). [V]
- **Worktree removal is guarded** by a recomputed list, a family check (`retinue/` branches under `<repo>-retinue/`), a locked-copy check, and branch deletion only after the folder is gone (`worktree_cleanup.rs:209-228, 286-314`). [V]

## Findings

### S1 · A swallowed usage write still announces the numbers — low-medium impact, small fix

`let _ = st.db.insert_usage(&usage);` (`turn_events.rs:701`, `:740`) is followed by a returned `("usage.updated", …)` carrying those token counts (`:704`, `:748`). `insert_usage` can also decline without an error: it is `INSERT OR IGNORE` (`lib.rs:6492`) and returns early on some paths (`lib.rs:6476, 6483`). [V]

Owner-visible: the usage bar and a turn's cost show numbers now, and after a restart the totals differ. Likelihood **low-medium** (needs a busy/failed write on an otherwise live app). Fix **small**: emit only on `Ok`, and log the failure as a content-free line.

### S2 · The writer connection has no busy timeout; every reader has 5 s — low impact, small fix

The writer is opened bare: `let conn = Connection::open(path)?;` (`lib.rs:2769`). Readers get `busy_timeout(5s)` (`lib.rs:2506`), compaction raises 30 s then resets it (`maintenance.rs:344-346`). If a second process holds a write lock — a second app instance, an external SQLite tool, a sync agent — the daemon's first write fails instantly with `SQLITE_BUSY` instead of waiting, and per S1 that failure is usually discarded. [V]

Fix **small**: `conn.busy_timeout(Duration::from_secs(5))` on the writer.

### S3 · `update_turn_outcome` is three autocommit statements — low impact, small fix

`UPDATE turns …` then `DELETE FROM active_turn_reservations …` then `close_open_tool_calls(…)` (`lib.rs:7244-7267`), with no transaction. A crash between them leaves a reservation and open tool rows for an ended turn. Restart recovery deletes stale reservations and a global sweep closes tool rows (`lib.rs:6819`, `:363-367` called at `:374`), so the damage is bounded to the session that crashed. [V]

Fix **small**: wrap in one `Immediate` transaction. Downgraded from the severity it first appeared to have, because both repairs exist.

### S4 · Streamed text is read-modify-write outside a transaction — structural, small fix

`append_message_delta` selects the row, concatenates in Rust, then updates (`lib.rs:7073-7079`); a new message computes `MAX(sequence)+1` and inserts (`lib.rs:6970-6977`). This is safe **only** because every write goes through one mutexed connection; a second writer would clobber text, and only the insert case is caught by `UNIQUE(session_id, sequence)`. [V]

Fix **small**: `SET content = content || ?2` in one statement, or one `Immediate` transaction.

### S5 · A backup is not a snapshot: sections can disagree and one can vanish silently — medium impact, medium fix

`export` reads `agent_list` (`backup.rs:383`), `project_list` (`:388`), `memory_all_live` (`:390`), skills (`:401-407`), automations (`:408`) and settings (`:409`) as separate calls, each in its own read transaction. Memory and automations are filtered against the bot list captured earlier, so a bot deleted or renamed between reads yields a document that passes its checksum but references a bot it does not contain; import then drops those entries without a word (`backup.rs:795, 823`). [V]

`"customModels": st.db.custom_model_all().unwrap_or_default()` (`backup.rs:423`) turns a read failure into an empty section while `stats` still reports success (`:410-416`). [V]

Owner-visible: "I backed up 12 bots and 9 schedules; restoring gave me 8 schedules and no warning", or a restore with no custom model names. Likelihood **medium** on a busy machine. Fix **medium**: one serialized read for the whole export (a single read transaction or one snapshot query), and `?` instead of `unwrap_or_default()`.

### S6 · Import has no pre-import copy, and "replace" rewrites in place — medium impact, medium fix

`backup.rs:907` applies the plan in one `Immediate` transaction (`lib.rs:8595`), which is good for atomicity but not for reversibility: "replace" merges into the existing row's instructions, name and model (`lib.rs:8615-8636`). The verified-copy helper (`verified_backup_named`, `lib.rs:2668`) is used by migrations only — never before an import. [V]

Owner-visible: "I restored the wrong backup and my bots' instructions, personalities and models are gone." Likelihood **medium** (the UI offers replace). Fix **medium**: take `verified_backup_named(…, "retinue-pre-import")` before applying.

### S7 · Imported skills land after the commit, in a second non-atomic phase — low impact, medium fix

`backup.rs:917` "Place the staged skills now the transaction has committed", then a loop that commits files and upserts the registry row one skill at a time (`:919-937`). A kill between `:907` and `:920` completes a bots-only import; a kill inside the loop leaves skill folders on disk with no registry row, and nothing sweeps them later. [V]

Fix **medium**: write the registry rows inside the transaction as "pending files", then flip them after placement.

### S8 · A failed git read counts as "no work to lose" — low likelihood, permanent consequence, small fix

Both safety numbers fall back to zero on error:

```rust
// crates/retinue-daemon/src/worktree_cleanup.rs:226-227
git(&path, &["status","--porcelain"]).…unwrap_or(0);
git(&root, &["rev-list","--count", …]).and_then(…).unwrap_or(0);
```

and `remove` decides from exactly those numbers (`:288`). If `git status` fails (git missing after an update, a stale `index.lock` from a dead agent, an ACL change) the entry reads clean, no "… would be lost" confirmation is produced, and:

- with `force:false`, `git worktree remove` still refuses a dirty tree, so the removal fails safely;
- with `force:true` — which the merge path always passes (`worktree.rs:294`, reached from `proposals.rs:907-915`) — the copy is deleted, and the branch is then deleted with `-D` (`worktree_cleanup.rs:313-314`) even though commits may be unmerged.

There is a second, smaller race: `commit_all` → `close_agent` → `--force` removal (`proposals.rs:907-915`) has a gap in which a queued prompt or the owner's editor can write into the copy. [V]

Owner-visible: "Clean up abandoned copies" (or a merge) deletes a copy holding an uncommitted fix. Fix **small**: distinguish "0" from "unknown" and refuse when unknown; re-check dirty/unpushed immediately before a forced removal.

### S9 · Imported-conversation and task ledgers grow without a bound — see 04

`task_run_events`, `vault_activity`, `channel_inbox` and `delegations` are never deleted; the details are in [04-growth.md](04-growth.md).
