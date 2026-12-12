# 05 · Flaky tests

Area 5 of the reliability audit. Evidence key and scope are in [README.md](README.md).

Method: searched every `*.rs` and `*.test.ts(x)` in `crates/` and `apps/desktop/src` for `sleep`, `setTimeout`, `waitFor`, `elapsed()`, fixed timeouts and "absence after a wait" assertions — 240 sleep sites in Rust and 70 timer sites in TypeScript. Only tests whose **pass depends on wall-clock timing** are listed. Each cited line was read; the flake is an inference from the timing, not an observed failure. No `#[ignore]`, `serial_test` or `it.skip` exists in either tree; the only serialisation is `scaffold::GH_TEST_LOCK` for tests that call the real `gh` (`scaffold.rs:38`). [V]

The ten worst, ranked by (chance of flaking on a loaded CI × cost when it does):

### 1. `team_p7_tests.rs:443` — 105 renames, 2 ms apart, then a tie-sensitive order assertion

`std::thread::sleep(std::time::Duration::from_millis(2));` inside a 105-iteration rename loop (`crates/retinue-daemon/src/team_p7_tests.rs:437-444`), then `ids.iter().position(…)` asserts newest-first and the top-100 boundary (`:448-451`). Windows clock granularity is about 15.6 ms, so many rows share an `updated_at` millisecond and `ORDER BY updated_at` breaks the expected order. **Fix:** stamp an explicit monotonic `updated_at`, or order by `rowid` in the query under test.

### 2. `phase1a_tests.rs:81` — five 15 ms sleeps to make "most recent project" win

`:81, :84, :90, :106, :109` sleep 15 ms purely to separate `lastProjectId` timestamps before asserting "the last project wins". Two writes in the same millisecond and the assertion picks the wrong row. **Fix:** write distinct `updated_at` values directly.

### 3. `phase1_tests.rs:538` — a flat 6 s wait to prove a killed script wrote nothing

`tokio::time::sleep(std::time::Duration::from_secs(6)).await;` then `assert!(!worktree.join("late.txt").exists())` (`:538-539`); the script itself runs `sleep 5`. Costs 5 s per run, and on a loaded machine the assertion can fail for a reason unrelated to the fix. **Fix:** have the script write a "started" file, kill it, then poll for a bounded window.

### 4. `phase2a_tests.rs:1534` — a 50 ms sleep to force an ordering the test is about

Sleeps so that `SubagentText` is processed **before** `ToolStarted` (`:1533-1535`). If the forwarder is slow, the ordering the name promises never happens and the "nothing is dropped" path is not exercised. **Fix:** a test hook that awaits the pending-text map, instead of a sleep.

### 5. `ComposerControls.mounted.test.tsx:301` — a real 900 ms timer for a retry backoff

`await act(async () => { await new Promise((resolve) => setTimeout(resolve, 900)) })` at `:301` and `:311`, then an exact call count. On a slow runner the retry lands after the window and the count is wrong. **Fix:** `vi.useFakeTimers()` + `advanceTimersByTimeAsync`.

### 6. `machines_tests.rs:1855` — 300 ms to prove a duplicate never arrives

`sleep(300ms)` then `assert_eq!(changed_events(…).len(), 1)` (`:1855-1856`). Too short on a loaded runner (the duplicate arrives late → 2), and trivially true on a fast one — it proves nothing either way. **Fix:** wait for a quiescence marker (`status.lastSequence` stable across two ticks), then assert.

### 7. `subbots_tests.rs:463` — 300 ms to prove the parent queue is unchanged

`sleep(300ms)` then `assert_eq!(queue_len, 1)` (`:463-464`). Same shape as 6: a negative proof on a fixed wait. **Fix:** await the explicit "turn finished, nothing queued" barrier.

### 8. `channels_tests.rs:303` — 400 ms before asserting absence

`sleep(400ms)` before asserting no second turn and `:313` before the stranger case (`:303-315`). Can false-pass (nothing processed yet) or fail if the first turn it depends on is slower than the wait. **Fix:** poll for the inbox row's terminal state, assert the claim count.

### 9. `handoff_tests.rs:269` — a 150 ms margin on a 500 ms lease

`set_lease_len(500ms)` (`:266`) then `sleep(650ms)` (`:269`) to assert the lease expired (`:270`). A wide clock step or a paused task makes the margin shrink or grow arbitrarily. **Fix:** inject the clock and advance it.

### 10. `preview.rs:720` — a full scan interval of real time for a negative assertion

`sleep(SCAN_INTERVAL + 250ms)` then abort the sweep and assert nothing was announced (`crates/retinue-daemon/src/preview.rs:720-721`). A starved task makes the assertion vacuous. **Fix:** call one sweep step directly.

## Also worth fixing, not in the ten

- `owner_computer_tests.rs:110, 132` — 25 ms and 20 ms sleeps against 10 ms and 5 ms limits: margins that a busy machine eats.
- `model_title_tests.rs:159, 295, 314` — 150-300 ms sleeps to prove "no second call".
- `external_tests.rs:976` — 100 × 20 ms bounded poll (2 s) for a condition that is usually instant.
- `phase1b_tests.rs:457` — 30 ms before a 5 ms prune check.
- `RemoteApp.mounted.test.tsx:101-102` — a real 3 s poll with a 50 ms flush.

## Why this matters beyond CI noise

Every one of these is a red build with no product cause, and the two that involve *ordering* (1 and 4) can hide a real regression: if the ordering under test changes, the test fails only sometimes, so the change looks flaky rather than broken. The fix in each case is the same shape — make the ordering or the barrier explicit and inject the clock — and none needs product code.
