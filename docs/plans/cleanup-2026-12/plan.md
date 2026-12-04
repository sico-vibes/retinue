# Codebase Cleanup, Bug-Fix, Organization, and Performance Plan (2026-12-03)

**Goal:** Eliminate confirmed security/concurrency/correctness bugs, accelerate daemon/UI runtime performance and Rust/Vitest build/test speed, remove dead code and duplication, and split the repository's largest monoliths — in small, independently reviewable changes that preserve every invariant in `docs/reference/invariants.md` and `AGENTS.md`.

**Companion Audit Files:**
- `docs/plans/cleanup-2026-12/inventory.md` — tracked sizes, largest files, measured test/build bottlenecks, duplicated helpers, dead modules/exports, Cargo/npm deps, and redundant/broken tests.
- `docs/plans/cleanup-2026-12/bugs.md` — 51 confirmed bugs (`B-01`–`B-51`) with exact `file:line`, failure mechanism, severity, and certainty.
- `docs/plans/cleanup-2026-12/performance.md` — 15 evidence-backed daemon, storage, shell, frontend, bundle, and build hot paths (`P-01`–`P-15`).

---

## Global Constraints (Never Violate)

1. **Active-lane boundary (3 December 2026):** Four backend lanes are currently in flight:
   - **Lane A (Pi, Cursor, Qwen removal):** Already handles removing `crates/retinue-adapter-pi/`, `crates/retinue-daemon/src/pi.rs`, `pi_tests.rs`, `apps/desktop/src/ui/PiPage.tsx`, `ProtocolFamily::PiRpc`, `providers.rs` Pi/Cursor/Qwen rows, `provider_install_tests.rs` Pi/Cursor/Qwen fixtures, `scripts/check-architecture.mjs` Pi row, and `preview/fixtureBridge.ts` Pi/Cursor/Qwen fixtures. **No wave below duplicates Lane A work.**
   - **Lanes B/C/D (coding-agent updates, to-do lists, in-app sign-in):** Merge all four active lanes to `main` (Wave 0) before starting Wave 1 worktrees touching `router.rs`, `agent_install.rs`, `accounts.rs`, `turn_events.rs`, `CliUpdatesNotice.tsx`, `ProviderSignIn.tsx`, or `ProposalCard.tsx`.
2. **Security invariants stay intact (`docs/reference/invariants.md`):**
   - Never weaken `apps/desktop/src/remote/tiers.json`, `remote/policy.rs`, `web/mod.rs`, `owner_computer.rs`, `vault.rs`, `sandbox.rs`, `secrets.rs`, or `scripts/check-architecture.mjs`.
   - Keep `budget.*` returning `unsupported` and keep retired-look migration (`frost`/`legacy`/`pop`/`dot` → `haze`) in `index.html`, `blob/retinue.ts`, and `retinue-storage`.
   - Keep all look stylesheets (`themes/haze*.css`) as static imports in `apps/desktop/src/main.tsx` (`themeBuild.test.ts`).
3. **Everything is demoable (`AGENTS.md`, 21 Nov 2026):** Every live screen, state, and error keeps its preview fixture and `demoRegistry.ts` entry; `src/preview/demoCoverage.test.ts` and `fixtureBridge.parity.test.ts` must pass after every frontend task.
4. **Never weaken a test to make a build pass (Golden Rule 8):** Only fix broken tests (`FIX37.updateBadge`), remove exact duplicates, fix tautologies (`Claude` `prompt_sent`), or delete tests strictly alongside the dead production component they exclusively tested.
5. **Process rules:** Each parallel task runs in its own git worktree; lanes never commit (`AGENTS.md`); Director reviews diffs, runs gates, merges, and commits.

---

## Wave 0 — Pre-Flight Coordination (~15 min)

- **Wait for active 4 lanes** (Lane A Pi/Cursor/Qwen removal, coding-agent updates, to-do lists, in-app sign-in) to merge into `main`.
- **Confirm Lane A closed:** `crates/retinue-adapter-pi/`, `pi.rs`, `pi_tests.rs`, `PiPage.tsx`, `ProtocolFamily::PiRpc`, `Cursor`/`Qwen` rows in `providers.rs`, `check-architecture.mjs` Pi entry, and `FirstRunOnboarding.mounted.test.tsx:80` (5-agent count).
- **Fix uncommitted corner lint before branching:** `apps/desktop/src/ui/proposalCard.css` currently reports `1 pixel radii, 0 allowed` under `npm run check:corners` — resolve in the active merge-card work before Wave 1 branches cut.

---

## Wave 1 — Security & Critical Correctness Fixes

All **6 tasks (1A–1F)** touch **strictly disjoint files** and can run in parallel across 6 worktrees.

| Task | Parallel With | Risk | Scope (Bug IDs) |
|---|---|---|---|
| **1A** | 1B, 1C, 1D, 1E, 1F | High (core approval/turn paths) | B-01, B-11, B-12, B-13, B-16 |
| **1B** | 1A, 1C, 1D, 1E, 1F | High (Remote/Web/MCP/OwnerComputer gates) | B-02, B-03, B-06, B-10 |
| **1C** | 1A, 1B, 1D, 1E, 1F | Medium-High (network/logging/connectors) | B-04, B-05, B-07, B-17, B-19, B-20 (Remote) |
| **1D** | 1A, 1B, 1C, 1E, 1F | Medium (SQLite maintenance & queries) | B-24, B-25, B-26, B-27 |
| **1E** | 1A, 1B, 1C, 1D, 1F | High (desktop supervisor, bootstrap, speech) | B-37, B-38, B-39, B-40, B-41 |
| **1F** | 1A, 1B, 1C, 1D, 1E | Medium (Web/Remote resync, UI hooks, CSS) | B-42, B-43, B-46, B-47 (`terminalHub`), B-48, B-51 (CSS) |

### Task 1A — Daemon Permission Classifier, Auto-Resume, and CEO Full-Access Fixes
- **Files:** `crates/retinue-daemon/src/exec_rules.rs`, `crates/retinue-daemon/src/turn_events.rs`, `crates/retinue-daemon/src/proposals.rs`
- **Changes:**
  1. **B-01 (`exec_rules.rs:216-219`):** Replace `raw.to_string().contains(...)` in `is_team_tool_permission` with structured inspection of the parsed tool-name field only (`toolName`/`name`/`tool`, exact prefix `"mcp__retinue__"` or exact team tool name allowlist); never inspect command/argument text.
  2. **B-11 (`turn_events.rs:617-688`):** Re-assign `event_guard = Some(gate.lock().await)` after `reply_permission().await` (both auto-approve and auto-deny branches); track `let mut auto_approved = false;` and set `true` only after `reply_result.is_ok()`, so failed auto-approvals fall through to automation auto-deny (`644`) and CEO attention (`679`).
  3. **B-12 (`turn_events.rs:309-328`):** Call `secrets::add_to_environment(&st, row["agentId"].as_str(), &mut options.env)` on timeout auto-resume and store `launch_approval_mode: options.approval_mode`.
  4. **B-13 (`proposals.rs:315-319`):** Check `approval_mode_for_session(st, &row) == ApprovalMode::Bypass` and `!is_unattended(&row["link"])` in `full_access_applies`.
  5. **B-16 (`turn_events.rs:353`):** Remove the duplicate `retry::after_failed_turn` call after `finish_turn_failed`.
- **Tests that prove it:** Add unit tests proving: (a) shell command `echo mcp__retinue__` is NOT auto-approved in `ask`/`plan`/`auto`/automation modes; (b) failed `reply_permission` in automation mode falls back to auto-deny under `gate`; (c) timeout auto-resume preserves `envRefs`; (d) CEO conversation in `bypass` auto-applies while CEO bot in `bypass` with conversation pinned to `ask` raises a card; (e) stalled turn records one retry decision, not two.
- **Gate:** `$env:RUST_MIN_STACK='33554432'; cargo test -p retinue-daemon --bin retinued -- permission proposal retry watchdog`

### Task 1B — Fence `owner_computer` Cards, Close Revoked Web Sockets, Fix `owner_computer` Lifecycle & External MCP ACLs
- **Files:** `crates/retinue-daemon/src/router.rs`, `crates/retinue-daemon/src/owner_computer.rs`, `crates/retinue-daemon/src/web/mod.rs`, `crates/retinue-daemon/src/web/server.rs`, `crates/retinue-daemon/src/remote/policy.rs`, `crates/retinue-daemon/src/external.rs`, `apps/desktop/src/remote/tiers.json`, `apps/desktop/src/remote/remoteTiers.ts`, `docs/fixtures/policy-goldens.json` (or `crates/retinue-daemon/fixtures/policy-goldens.json`)
- **Changes:**
  1. **B-02:** Drop `permission.requested` in `remote/policy.rs` & `remoteTiers.ts` when `kind` is `"owner_computer"` or `"connector"`; tag Remote/Web/External MCP callers (or split internal `permission_reply_desktop` vs `permission_reply_remote`) so `router.rs:675-687` refuses `owner:` and `connector:` cards from Remote, Retinue Web, and External MCP; update `external.rs:660-662` (`is_approval`) to exclude `"owner_computer"` and `"connector"`.
  2. **B-03 (`web/mod.rs`, `web/server.rs:315-410`):** Add a per-web-session `mpsc::Sender<()>` kick registry to `WebState` (mirroring `remote/web.rs:1012`); `events_loop` selects on `kick.recv()`; `web.sessions.revoke`, `POST /web/signout`, and `web.disable` kick and close matching sockets immediately.
  3. **B-10 (`owner_computer.rs`):** Record spawned driver PID via `remember_child(session_id, child.id())`; guard `Pending` entry with an RAII drop guard so timeout/cancel always cleans it; check `enabled(st)` *before* removing `Pending` in `reply_consent`; emit `owner_computer.grant` once; fail closed in `attendance()` on storage error.
  4. **B-06 (`external.rs:180-186`):** Apply `0600` / owner-only permissions when writing `mcp-external.json` (matching `computer.rs:1500-1514`).
- **Tests that prove it:** Add tests in `remote/policy.rs` + `remoteTiers.parity.test.ts` (owner_computer/connector `permission.requested` dropped, `permission.reply` refused), `web` tests (revoked session closes live `/v1/events` WebSocket immediately), `owner_computer_tests.rs` (Stop kills driver PID; timeout/cancel allows retry; switch-off leaves no wedged card), `external_tests.rs` (`answer_approval` refuses `owner_computer`; endpoint file mode `0600` on Unix).
- **Gate:** `cd apps/desktop; npx vitest run src/remote/remoteTiers.parity.test.ts src/remote/policyGoldens.test.ts` + `cargo test -p retinue-daemon --bin retinued -- owner_computer web external policy`

### Task 1C — Network DoS, Loopback Validation, Log-Path Privacy, Connector Lockout, and Remote Shutdown/OOM Fixes
- **Files:** `crates/retinue-daemon/src/remote/native.rs`, `crates/retinue-daemon/src/remote/mod.rs`, `crates/retinue-daemon/src/remote/web.rs`, `crates/retinue-daemon/src/upkeep.rs`, `crates/retinue-daemon/src/connectors.rs`, `crates/retinue-daemon/src/vault.rs`, `crates/retinue-daemon/src/fix39_p12_tests.rs`
- **Changes:**
  1. **B-04 (`remote/native.rs:443-455`):** Move TLS handshake off the accept loop (or wrap with a short handshake timeout inside a spawned connection task) so one slow TCP client cannot block `accept()`.
  2. **B-05 (`connectors.rs:88-90`, `vault.rs:172-175`):** Parse `host` as `IpAddr` and require `ip.is_loopback()` (or exact `"localhost"`), rejecting `127.evil.example`.
  3. **B-07 (`remote/web.rs:1189-1192`, `upkeep.rs:97`, `fix39_p12_tests.rs:152-192`):** Replace `root.display()` and `backup["backupPath"]` with content-free static messages; add `display()`, `backupPath`, `path` checks to `every_log_call_site_is_a_fixed_message`.
  4. **B-17 (`connectors.rs:884-922`):** Add RAII drop guard around static `pending()` entry in `ensure_allowed`.
  5. **B-19 & B-20 (`remote/mod.rs`, `remote/native.rs`):** Close all device sockets *before* awaiting `stop_server`; serialize `remote.enable`/`disable` with a `Mutex`; cap/evict stale entries in `AbuseState.buckets`/`per_source`/`locked` and remove revoked IDs from `RemoteState.rate`.
- **Tests that prove it:** Tests for `http://127.evil.example` refused in connectors & vault; stalled TCP connection does not block a second TLS handshake; `every_log_call_site_is_a_fixed_message` passes with path tokens added; cancelling `ensure_allowed` does not block next call; `remote.disable` returns promptly with an open WebSocket; `AbuseState` stays bounded under >10,000 distinct IPs.
- **Gate:** `cargo test -p retinue-daemon --bin retinued -- remote connectors vault fix39_p12 upkeep`

### Task 1D — Storage Maintenance & Query Correctness Fixes
- **Files:** `crates/retinue-storage/src/maintenance.rs`, `crates/retinue-storage/src/phase6.rs`, `crates/retinue-storage/src/phase5.rs`, `crates/retinue-storage/src/phase8.rs`
- **Changes:**
  1. **B-24 (`maintenance.rs:344-347`):** Restore `c.busy_timeout(DEFAULT_BUSY_TIMEOUT)` (instead of `Duration::ZERO`) in a drop guard around `VACUUM`.
  2. **B-25 (`maintenance.rs:179-232`):** Wrap each 200-row batch + cursor update in `slim_storage_batch` inside a single `IMMEDIATE` transaction.
  3. **B-26 (`phase6.rs:106-116`):** Join `agents a ON a.id = s.agent_id` in `session_agent_name`.
  4. **B-27 (`phase5.rs:190, 198`, `phase8.rs:58-67`):** Map only unique/constraint errors to `AgentConflict` in `custom_model_save`; hold one `self.conn` (or `read_conn`) lock across `subbot_agents` and skip purged IDs gracefully.
- **Tests that prove it:** Unit tests in `retinue-storage` proving `busy_timeout` remains non-zero after `compact_database`, `slim_storage_batch` is atomic, `session_agent_name` returns the real bot name for standard sessions, and `subbot_agents` tolerates concurrent purge.
- **Gate:** `cargo test -p retinue-storage`

### Task 1E — Desktop Shell Supervisor, Bootstrap Deadlock, Dictation Cancel, and Async Dialogs
- **Files:** `apps/desktop/src-tauri/src/lib.rs`, `apps/desktop/src-tauri/src/speech.rs`, `apps/desktop/src-tauri/src/updates.rs`, `apps/desktop/src-tauri/src/harness_updates.rs`
- **Changes:**
  1. **B-37 (`lib.rs:1143-1231`):** Track `restarting`/`pending_retry` state in the supervisor loop when `start_daemon` fails so subsequent iterations retry with exponential backoff and transition to `"gave_up"` after 5 failures.
  2. **B-38 (`lib.rs:558-670`):** Spawn the stderr drainer thread immediately after `child.stderr.take()` (`600`), *before* calling `await_bootstrap`.
  3. **B-39 (`speech.rs:357-393, 531-557, 698-710, 801-820`):** Add `WorkerCommand::Cancel` that discards buffered audio without transcribing or calling ChatGPT; call `lifecycle.cancel_start()` when `spawn_worker` fails; return `false` from `fallback_to_local` when zero transcript text was emitted.
  4. **B-40 (`lib.rs:1440-1569, 1793-1869`, `speech.rs:245-430`):** Convert the 6 sync file-dialog commands to `async` + `spawn_blocking` (matching `select_project_folder`), wrap `save_generated_image`'s dialog in `spawn_blocking`, and offload dictation worker teardown `join()` off the UI thread.
  5. **B-41 (`lib.rs:822, 1326-1340`, `updates.rs:677-863`, `harness_updates.rs:94-191`):** Use `event_cursor.fetch_max(sequence)` on snapshot; backoff `replay.gap` wait until snapshot updates cursor; clear `service.set_available(None)` on channel change; serialize update check/install with an async mutex; skip background downloads when `!updates_itself()`; attach `ProcessTree` in `harness_updates.rs`.
- **Tests that prove it:** Unit tests in `src-tauri` (run from a short-path worktree per `SKILL.md` Golden Rule 9) proving: failed `start_daemon` retries and reaches `gave_up`; >16 KiB bootstrap stderr does not deadlock; `WorkerCommand::Cancel` skips transcription; `event_cursor` never regresses; channel change clears `available`.
- **Gate:** (short path) `$env:TAURI_CONFIG='{"bundle":{"externalBin":[]}}'; cargo test -p retinue-desktop --lib`

### Task 1F — Frontend Web Config, `replay.gap` Resync, Remote PWA, `terminalHub`, `useTasks`, `subbots`, and Broken CSS
- **Files:** `apps/desktop/vite.web.config.ts`, `apps/desktop/tsconfig.json`, `apps/desktop/src/web/webTransport.ts`, `apps/desktop/src/web/webTauri.ts`, `apps/desktop/src/remote/remoteTauri.ts`, `apps/desktop/src/remote/RemoteApp.tsx`, `apps/desktop/src/ui/terminalHub.ts`, `apps/desktop/src/ui/useTasks.ts`, `apps/desktop/src/ui/subbots.ts`, `apps/desktop/src/ui/themes/haze-polish.css`, `apps/desktop/src/ui/retinueUi.css`, `apps/desktop/src/ui/schedules.css` (or `SchedulesView.tsx`'s CSS)
- **Changes:**
  1. **B-42:** Remove duplicate imports at `vite.web.config.ts:8-9`; add `"vite.web.config.ts"` to `apps/desktop/tsconfig.json:20`.
  2. **B-43:** In `webTransport.ts:108`, forward `replay.gap` to `onEvent` (or wire `resyncHandlers` into `App.tsx` / emit synthetic `replay.gap` after updating cursor in `webTauri.ts` & `remoteTauri.ts`), and remove the dead unexported `resyncHandlers` `Set` if superseded.
  3. **B-46 (`RemoteApp.tsx`):** Re-fetch active conversation when its `updatedAt`/revision changes after `refresh()`, preserve scroll position when prepending "Earlier messages", add `cancelled` guard on `listenForDaemonEvents`, and match optimistic echo only against messages newer than send time (and prune `sent`).
  4. **B-47 (`terminalHub.ts:78-107`):** Always call `resyncing.delete(id)` in `finally` inside `repaint()`; clear cached start promise on failure so `startTerminalHub` can retry.
  5. **B-48 (`useTasks.ts:51-54`, `subbots.ts:85-100`):** Track known task IDs in a ref instead of mutating `known` inside `setTasks`; guard `subbots.ts:97` with `(sessionId !== null && payload.sessionId === sessionId) || ...` and add a request-generation guard on `reload()`.
  6. **B-51 (CSS):** Fix all 7 `border-radius: var(--corner));` typos (`haze-polish.css:36-40, 50`, `retinueUi.css:20`); move `.schedules-templates` (`retinueUi.css:55-57`) into `SchedulesView`'s own stylesheet.
- **Tests that prove it:** Add/update Vitest tests in `src/web/`, `src/remote/RemoteApp.mounted.test.tsx`, `src/ui/terminalHub.test.ts`, `src/ui/useTasks` & `subbots` tests; run `npm run typecheck`, `npm run build:web`, `npm run build:remote`, `npm run check:corners`.

---

## Wave 2 — Adapter, Process, Speech, Runtime & Remaining Frontend Bug Fixes

All **5 tasks (2A–2E)** touch **disjoint files** and can run in parallel (after Wave 1 merges).

| Task | Parallel With | Risk | Scope (Bug IDs) |
|---|---|---|---|
| **2A** | 2B, 2C, 2D, 2E | High (process & Claude adapter) | B-08, B-29 (Claude), B-32, B-33 |
| **2B** | 2A, 2C, 2D, 2E | High (shared sink, Codex & ACP adapters) | B-28, B-29 (Codex/ACP), B-30, B-31, B-34 |
| **2C** | 2A, 2B, 2D, 2E | Medium (speech & runtime) | B-09, B-35, B-36 |
| **2D** | 2A, 2B, 2C, 2E | High (daemon locking & lifecycle) | B-14, B-15, B-18, B-21, B-22, B-23 |
| **2E** | 2A, 2B, 2C, 2D | Medium (App/Companion/Changes/TerminalDock) | B-44, B-45, B-47 (`TerminalDock`), B-49, B-50, B-51 |

### Task 2A — Process Crate & Claude Adapter Reliability
- **Files:** `crates/retinue-process/src/lib.rs`, `crates/retinue-adapter-claude/src/lib.rs`
- **Changes:** Fix `CreateToolhelp32Snapshot` `INVALID_HANDLE_VALUE` check (`273`), guard Unix `ProcessTree::drop` against signaling already-reaped children (`239-249`), add async `send` / larger channel + abort-on-timeout in `StdinWriter` (`96-135`); clean up `mcp_config_file`/`instruction_file` via RAII drop guard on `ProcessTree::attach` error (`claude:841`); implement `AgentAdapter::shutdown` on `ClaudeAdapter`; set `prompt_awaiting_ack` *before* `stdin.write`; remove dead `Conn` on restart failure; replace `lines()` with lossy UTF-8 bounded line reader; delete unreachable `else` (`692-699`) and duplicate `event_sender` field (`282`).
- **Tests:** `cargo test -p retinue-process -p retinue-adapter-claude` + new tests for invalid UTF-8 stdout survival, `shutdown()` reaping children, and temp-file cleanup on attach failure.

### Task 2B — Shared `SessionEventSink` + Codex & ACP Adapter Reliability
- **Files:** `crates/retinue-agent-core/src/lib.rs`, `crates/retinue-adapter-codex/src/lib.rs`, `crates/retinue-adapter-acp/src/lib.rs`, `crates/retinue-adapter-acp/src/catalog.rs`
- **Changes:** Move `SessionEventSink`/`SessionForwardQueue` into `retinue-agent-core` with `Drop` signaling task exit (fixes B-30 + eliminates ~225 lines of duplication); drain ACP stderr to EOF while retaining only the first/last 8 KiB in memory (fixes B-28 `SIGPIPE`); replace `lines()` in Codex & ACP with lossy UTF-8 bounded line readers (fixes B-29, skipping multi-MB `rawResponseItem/completed` before JSON parse); fail in-flight `session/prompt` oneshot in `detach_timed_out_cancel` (fixes B-31); pass `&resume_options` on Codex fallback and store `active_turn_id` before `PromptAccepted` (fixes B-34); use `acp_launch_args(&runtime.provider)` and await `initialize` response in `acp/src/catalog.rs` (fixes B-34); clean up `start_locks`/`instruction_context` on session close/shutdown.
- **Tests:** `cargo test -p retinue-agent-core -p retinue-adapter-codex -p retinue-adapter-acp` + tests for >16 KiB ACP stderr, `SessionEventSink` drop terminating relay task, non-UTF-8 line resilience, and Grok `acp_launch_args` in `catalog.rs`.

### Task 2C — Speech & Runtime Correctness
- **Files:** `crates/retinue-speech/src/utterance.rs`, `crates/retinue-speech/src/model_manager.rs`, `crates/retinue-speech/src/needle.rs`, `crates/retinue-speech/src/cloud.rs`, `crates/retinue-runtime/src/shell.rs`, `crates/retinue-runtime/src/account.rs`, `crates/retinue-runtime/src/lib.rs`, `crates/retinue-runtime/src/probe_cache.rs`
- **Changes:** Enforce `MAX_UTTERANCE_SECS` / silence reset in `UtteranceTracker` when `speech_samples < MIN_SPEECH_SECS`; check `response.status().is_success()`, delete oversized `.partial`, and move `sha256_file_blocking` to `spawn_blocking` in `model_manager.rs`; cap stdout & join reader thread in `needle.rs`; remove Cloudflare cookie replay/challenge retry loop from `cloud.rs` (per `AGENTS.md` 14 Oct — confirm with owner before deleting any live diagnostic flag); fix Unix `shell.rs` to keep tail 64 KiB + decode UTF-8 once + kill process group; `continue` on non-JSON banner lines in `account.rs:254`; use platform-aware `host_id`; use unique temp filename in `probe_cache.rs:163`.
- **Tests:** `cargo test -p retinue-speech -p retinue-runtime` + unit tests for brief-click silence cap, HTTP 404 `.partial` refusal, and non-JSON banner skip.

### Task 2D — Daemon Lock Ordering, Cancel Safety, and Lifecycle Races
- **Files:** `crates/retinue-daemon/src/sessions.rs`, `crates/retinue-daemon/src/prompting.rs`, `crates/retinue-daemon/src/turn_events.rs`, `crates/retinue-daemon/src/follow_up.rs`, `crates/retinue-daemon/src/connectors_oauth.rs`, `crates/retinue-daemon/src/handoff.rs`, `crates/retinue-daemon/src/team.rs`, `crates/retinue-daemon/src/channels.rs`, `crates/retinue-daemon/src/machine_stream.rs`, `crates/retinue-daemon/src/queue.rs`, `crates/retinue-daemon/src/automations.rs`, `crates/retinue-daemon/src/project_share.rs`, `crates/retinue-daemon/src/main.rs`, `crates/retinue-daemon/src/router.rs`
- **Changes:**
  1. **B-14:** Release `gate` before `adapter.cancel()`, `adapter.steer()`, `preflight_exec_options()`, and `adapter.close_session()`, re-acquiring and checking `session_gate_is_current` afterwards.
  2. **B-15:** Hold `st.active_turns` only for the atomic reserve/check swap in `session_prompt_impl`, never across disk I/O, SQLite, or `st.emit().await`.
  3. **B-18:** Call `st.follow_up.begin()` *before* `ask_for()` and attach a drop guard to temp files + `tree.terminate()` on cancellation.
  4. **B-20 (`AppState`/`router.rs`):** Clean `session_gates`, `activation_locks`, `FollowUp.epoch`, and call `terminal::close_for_session` in `agent.purge`; bound `deleted_sessions`.
  5. **B-21:** Guard `flush_delta_buffer` with `gate` + `session_is_deleted`.
  6. **B-22:** Reserve OAuth flow / Handoff lease / Team `dedupeKey` atomically before I/O; abort replaced OAuth task; use a per-connector refresh mutex; require exact `turn_id` match in `Channels::settle`; use `notify_one()` (stored permit) in `machine_stream::wake`; wire `st.stopping.notified()` into `channels` and `upkeep` loops.
  7. **B-23:** Allow ACP providers in `queue.rs:201, 309`; use `global_concurrency_limit(st)` in `automations.rs:629, 722`; add `Some("web")` to `cli_only()` (`main.rs:1126`); fix `project_share::inside` for drive/filesystem roots.
- **Tests:** `cargo test -p retinue-daemon --bin retinued` + regression tests for ACP queued images, `cli_only(["web"])`, root `project_share::inside`, `agent.purge` closing terminals, and `follow_up` cancel cleanup.

### Task 2E — Frontend Core Shell, Composer, TerminalDock, and Review Fixes
- **Files:** `apps/desktop/src/ui/App.tsx`, `apps/desktop/src/ui/Companion.tsx`, `apps/desktop/src/ui/TerminalDock.tsx`, `apps/desktop/src/ui/ChangesView.tsx`, `apps/desktop/src/ui/DiffBody.tsx`, `apps/desktop/src/ui/SettingsSheet.tsx`, `apps/desktop/src/ui/CliUpdatesNotice.tsx`, `apps/desktop/src/ui/queueOverview.ts`, `apps/desktop/src/ui/draftStore.ts`, `apps/desktop/src/ui/machines.ts`, `apps/desktop/src/ui/Collapse.tsx`, `apps/desktop/src/ui/catalogCache.ts`, `apps/desktop/src/types.ts`
- **Changes:** Fix `Ctrl+V` clipboard race (inspect clipboard in `onPaste` first, call native image paste only when no text/browser-image arrived and cancel pending read on text paste); fix `mergeHydratedSession` (preserve newer live messages/turns/tools and accept fresh session metadata); add `SHOW_THINKING_SETTING` to `App.tsx:618`; include `!localFile` in Send `disabled` (`App.tsx:3553`); return boolean from `setPlanMode` so `approvePlan` aborts on failure; eliminate duplicate `fetchSnapshot` in launch-screen effect; prevent draft double-Enter false error; retry startup RPCs on `connection === 'connected'`; fix `TerminalDock` mount guard, `watchRequest` reset, and pure state updaters; clear `failure` in `ChangesView` and add `key={diff.path}` to `<DiffBody>`; cap `snapshot.usage` and dedupe `permission.requested` in `types.ts`; clear `focused` in `draftStore.ts` on key change; clean all timers/rAFs and fix `catalogCache.ts:157`.
- **Tests:** Targeted Vitest runs across `App.*.mounted.test.tsx`, `ChangesView`/`Phase3.mounted.test.tsx`, `TerminalDock.liveTool.mounted.test.tsx`, `CliUpdatesNotice.mounted.test.tsx`, `draftStore.test.ts` + new unit tests for `mergeHydratedSession` & `showThinking` hydration.

---

## Wave 3 — Build Speed, Cargo Hygiene & Test Infrastructure Acceleration

Landing Wave 3 early makes Waves 4–6 dramatically faster to compile, link, and test. All **4 tasks (3A–3D)** are **file-disjoint** and run in parallel.

| Task | Parallel With | Risk | Expected Payoff |
|---|---|---|---|
| **3A** (Cargo Hygiene) | 3B, 3C, 3D | Low-Medium | Drops `aws-lc-rs`, drops workspace-wide `serde_json/arbitrary_precision`, trims `tokio` `"full"`, deletes dead `retinue-adapter-opencode` |
| **3B** (Daemon Test/Build Split) | 3A, 3C, 3D | Medium | Eliminates 20,513-line single-module `include!` bottleneck, 32 MiB `RUST_MIN_STACK`, flaky sleeps, and parallel env races |
| **3C** (Frontend Test Harness) | 3A, 3B, 3D | Low | Fixes `FIX37.updateBadge`, removes 85 duplicate `tauri` mocks, saves ~17 s lucide transforms & `App` mount timeouts |
| **3D** (CI, Scripts & Evals) | 3A, 3B, 3C | Low | Adds `build:web` + `evals:selftest` to CI, fixes dead `linuxDesktop` check, nightly gitleaks timeout, `check-format` ENOENT, removes 2 obsolete scripts |

### Task 3A — Cargo Dependency & Crate Hygiene
- **Files:** `Cargo.toml`, `crates/retinue-adapter-opencode/` (delete), `crates/retinue-security/Cargo.toml`, `crates/retinue-adapter-acp/Cargo.toml`, `crates/retinue-speech/Cargo.toml`, `crates/retinue-protocol/Cargo.toml`, `crates/retinue-agent-core/Cargo.toml`, `apps/desktop/src-tauri/Cargo.toml`, `apps/desktop/src-tauri/src/lib.rs:3317` (replace 1 `reqwest::blocking` call with async), `tools/retinue-hook/Cargo.toml`, `tools/retinue-hook/src/main.rs`, `scripts/check-architecture.mjs` (remove `retinue-adapter-opencode` row).
- **Changes:** Delete dead `retinue-adapter-opencode`; set `default-features = false` on `retinue-speech`'s `rustls`; remove `serde_json/arbitrary_precision` from `acp`; remove unused `tokio` (`security`), `futures-util`/`tracing` (`acp`), `tracing` (`speech`); align `webpki-roots` to `"1"`; replace `tokio = { features = ["full"] }` with minimal per-crate feature sets; inherit `.workspace = true` in `protocol`/`agent-core`; replace `tokio` in `retinue-hook` with `std::net::TcpStream`.
- **Gate:** `npm run check:architecture`, `cargo clippy --workspace --exclude retinue-desktop --all-targets -- -D warnings`, `cargo test --workspace --exclude retinue-desktop` (plus short-path `retinue-desktop` check).

### Task 3B — Daemon `lib.rs` Split, Boxed `dispatch()`, Real Test Modules & Flake Elimination
- **Files:** `crates/retinue-daemon/Cargo.toml`, `crates/retinue-daemon/src/lib.rs` (new), `crates/retinue-daemon/src/main.rs` (thin bin), `crates/retinue-daemon/src/router.rs`, `crates/retinue-daemon/src/test_support.rs` (new), `crates/retinue-daemon/src/phase2a_tests.rs`, `crates/retinue-daemon/src/machines_tests.rs`, `crates/retinue-daemon/src/{phase1,phase1a,phase1b,phase3,follow_up,owner_computer,browser,import,channels,provider_install}_tests.rs`, `crates/retinue-adapter-claude/src/lib.rs` (tests), `crates/retinue-adapter-codex/src/lib.rs` (tests), `crates/retinue-adapter-acp/src/lib.rs` (`TEST_REQUEST_TIMEOUT_MS`), `.github/workflows/ci.yml` (verify `RUST_MIN_STACK` reduction).
- **Changes:** Expose `retinue_daemon` library target with thin `main.rs`; box heavy async arms in `router::dispatch()` (`Box::pin(...)`); move shared test helpers (`state()`, configurable `StubAdapter`, RAII `TempDir`, `wait_until`, test HTTP server) to `test_support.rs`; convert the 33 `include!()` test files into normal `mod` declarations; replace unlocked `std::env::set_var` (`phase1b_tests`, `phase3_tests`), `await`-holding `StdMutex` (`import_tests`), and global `TEST_REQUEST_TIMEOUT_MS` (`acp`) with scoped/per-instance config; replace 6 s/1.5 s/1.2 s wall-clock sleeps (`phase1_tests`, `machines_tests`, `follow_up_tests`, `phase2a_tests:6545`) with channel/event synchronization; convert zero-`.await` `#[tokio::test]`s to `#[test]`; fix Claude `prompt_sent` tautology (`lib.rs:1712`) and Codex duplicate assertion (`lib.rs:2208`).
- **Gate:** `cargo test -p retinue-daemon` (verify passes *without* `RUST_MIN_STACK=33554432` and measure link-time improvement).

### Task 3C — Frontend Test Harness Consolidation & Broken/Duplicate Test Fixes
- **Files:** `apps/desktop/vitest.config.ts` (or `vite.config.ts` test block), `apps/desktop/src/ui/testSetup.ts` (new), `apps/desktop/src/ui/testTauriMock.ts` (new), `apps/desktop/src/remote/exportParser.ts` (new), `apps/desktop/src/remote/remoteTauri.parity.test.ts`, `apps/desktop/src/web/webTauri.parity.test.ts`, `apps/desktop/src/preview/fixtureBridge.parity.test.ts`, `apps/desktop/src/ui/FIX37.updateBadge.mounted.test.tsx`, `apps/desktop/src/ui/appearance.test.ts`, `apps/desktop/src/ui/ShellPolish.mounted.test.tsx`, `apps/desktop/src/ui/LaunchIntro.mounted.test.tsx`, `apps/desktop/src/ui/ComposerTags.mounted.test.tsx`, `apps/desktop/src/ui/App.*.mounted.test.tsx` (migrate to shared mock).
- **Changes:** Fix `FIX37.updateBadge.mounted.test.tsx:194-200` (mock before mount, or merge with `:115-121`); extract `exportedNames()` into non-test `exportParser.ts` so `webTauri.parity.test.ts` stops running `remoteTauri.parity.test.ts` twice; add `testTauriMock.ts` with static export-parity test and migrate the 85 duplicated `vi.mock('../tauri')` factories incrementally; add Vitest setup mocking `lucide-react/dist/esm/icons/index.js` by default; update `ShellPolish.mounted.test.tsx` to test real `haze.css`/`data-style="haze"` instead of retired `data-retinue` and lift static regex checks out of `describe.each`; merge `appearance.test.ts:51-60`; test `ComposerTags` directly without mounting full `<App />`; remove redundant `<StrictMode>` wrappers outside `App.lifecycle.mounted.test.tsx`.
- **Gate:** `cd apps/desktop; npx vitest run` (measure total duration before vs after; 0 failures).

### Task 3D — CI Workflows, Release Scripts & Evals Hygiene
- **Files:** `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `scripts/ci-scope.mjs`, `scripts/ci-scope.test.mjs`, `scripts/check-format.mjs`, `scripts/check-format.test.mjs`, `scripts/pre-push.mjs`, `scripts/release-shared.mjs` (new), `scripts/make-update-manifest.mjs`, `scripts/update-round-trip.mjs`, `scripts/linux-release.mjs`, `scripts/patch-bundle-type.mjs`, `scripts/run-cursor-delegate.ps1` (delete), `scripts/live-checks/live-cloud-dictation.mjs` (delete), `evals/run.mjs`, `evals/lib/runtime.mjs`.
- **Changes:** Fix dead `linuxDesktop` condition at `ci.yml:483`; add `npm run build:web` to CI `build` job & `release.yml`; add `evals/` rule to `ci-scope.mjs` and run `npm run evals:selftest` in CI; bound nightly `gitleaks` scan range so it doesn't hit the 15-min timeout; handle deleted-in-worktree files cleanly in `check-format.mjs`; align `pre-push.mjs` with CI hygiene (`check:corners`, `evals:selftest`); deduplicate `SEMVER` & `runningAsCli()` into `scripts/release-shared.mjs`; remove obsolete `run-cursor-delegate.ps1` and `live-cloud-dictation.mjs`; add `antigravity` and `grok` to `evals/`.
- **Gate:** `npm run test:scripts`, `npm run evals:selftest`, `npm run check:architecture`, `npm run check:format`.

---

## Wave 4 — Daemon, Storage & Native Performance Boost

All **4 tasks (4A–4D)** are **file-disjoint** and run in parallel.

| Task | Parallel With | Risk | Target Hot Paths |
|---|---|---|---|
| **4A** (Daemon Streaming & `session_detail`) | 4B, 4C, 4D | Medium | P-01, P-02, P-03, P-05 (`approval_mode_for_session`) |
| **4B** (Storage Reads & Maintenance) | 4A, 4C, 4D | Medium | P-04, P-05 (`migrate()` stamp) |
| **4C** (Startup, Async I/O & Fan-Out) | 4A, 4B, 4D | Low-Medium | P-05 (`mint_endpoints`, `warm_runtimes`, blocking I/O), P-06 |
| **4D** (Shell, Adapters, Runtime & Speech) | 4A, 4B, 4C | Medium | P-07 |

### Task 4A — Coalesce `ThinkingDelta`, Eliminate Idle 100 ms Polling, Replace `session_detail()` Over-Fetches
- **Files:** `crates/retinue-daemon/src/coalesce.rs`, `crates/retinue-daemon/src/turn_events.rs`, `crates/retinue-daemon/src/prompting.rs`, `crates/retinue-daemon/src/exec_rules.rs`, `crates/retinue-daemon/src/automations.rs`, `crates/retinue-daemon/src/tasks.rs`, `crates/retinue-daemon/src/proposals.rs`, `crates/retinue-daemon/src/browser.rs`, `crates/retinue-daemon/src/computer.rs`, `crates/retinue-daemon/src/external.rs`, `crates/retinue-daemon/src/delegations.rs`, `crates/retinue-daemon/src/sessions.rs`
- **Changes:** Make `DeltaBuffer` role-aware (`"assistant"` / `"thinking"`) and route `ThinkingDelta` through it; remove the 100 ms idle timeout loop in `forward_events_with_timeouts` (block on `rx.recv()` when idle, use an in-memory waiting flag, skip redundant per-token `session_exists` queries); replace the ~25 metadata-only `session_detail()` calls with `session_brief()`, `session_exists()`, or `running_tool_title()`; split pure `approval_mode_for_session()` from `exec_options_for_session()` so it never runs `team::attach`.
- **Tests:** `cargo test -p retinue-daemon` + `snapshot-timing` / `deltaTurn` benchmark proving 10–30× fewer writes on thinking bursts and 0 idle DB reads/sec.

### Task 4B — Storage Reader Scaling, `CONNECTOR_SQL`, Maintenance Scans & Schema Stamp
- **Files:** `crates/retinue-storage/src/lib.rs`, `crates/retinue-storage/src/connectors.rs`, `crates/retinue-storage/src/web_sessions.rs`, `crates/retinue-storage/src/secret_refs.rs`, `crates/retinue-storage/src/phase1b.rs`, `crates/retinue-storage/src/phase4_sessions.rs`, `crates/retinue-storage/src/phase5.rs`, `crates/retinue-storage/src/vault.rs`, `crates/retinue-storage/src/wave2.rs`, `crates/retinue-storage/src/maintenance.rs`
- **Changes:** Route read-only queries in submodules through `self.read_in(&self.read_conn, ...)`; drop discarded `tools_json` from `CONNECTOR_SQL`; skip `slim_candidates` full-table scans once `stage == 3`; add `idx_app_events_timestamp` (or sequence binary-search) for `trim_events_batch`; use `prepare_cached` in `push_event`; fetch single project row in `phase4_sessions.rs`; replace N+1 count in `account_list` with a single `LEFT JOIN`/`GROUP BY`; split `vault_activity` query so SQLite uses `idx_vault_activity_item`; gate steady-state `ensure_*_schema` behind a single schema stamp in `migrate()`.
- **Tests:** `cargo test -p retinue-storage` + `cargo run --release -p retinue-storage --example snapshot-timing -- <db copy> --plans` verifying index seeks and `npm run perf`.

### Task 4C — Lazy Endpoint Minting, Concurrent Prewarm, Offload Blocking I/O, Direct Web Serialization
- **Files:** `crates/retinue-daemon/src/team.rs`, `crates/retinue-daemon/src/main.rs`, `crates/retinue-daemon/src/catalog.rs`, `crates/retinue-daemon/src/upkeep.rs`, `crates/retinue-daemon/src/web/server.rs`, `crates/retinue-daemon/src/remote/web.rs`, `crates/retinue-daemon/src/terminal.rs`, `crates/retinue-daemon/src/owner_computer.rs`, `crates/retinue-daemon/src/project_clone.rs`
- **Changes:** Mint MCP endpoints lazily on session activation (keep `mint_endpoints` only for already-active/resumable sessions if needed, or on demand); warm launch providers concurrently in `catalog::warm_runtimes` (`futures_util::future::join_all`); wrap `upkeep.rs` backup/maintenance calls and `terminal.rs` PTY open/write in `spawn_blocking`; use `tokio::fs::read` in `web/server.rs:453` and `remote/web.rs:1262`; use `tokio::process::Command` for `taskkill` in `owner_computer.rs` & `project_clone.rs`; serialize directly via `serde_json::to_string` in `web/server.rs:373, 388, 395`.
- **Tests:** `cargo test -p retinue-daemon --test terminal`, `cargo test -p retinue-daemon --bin retinued -- readiness catalog web remote upkeep`, `npm run perf`.

### Task 4D — Native Shell Cold Launch, Claude Spawn, Runtime Probes, ACP Catalog & Speech Memory
- **Files:** `apps/desktop/src-tauri/src/lib.rs`, `apps/desktop/src-tauri/src/updates.rs`, `apps/desktop/src-tauri/src/harness_updates.rs`, `crates/retinue-adapter-claude/src/lib.rs`, `crates/retinue-runtime/src/lib.rs`, `crates/retinue-adapter-acp/src/catalog.rs`, `crates/retinue-speech/src/{capture,resample,utterance,cloud}.rs`
- **Changes:** Create hidden companion & dictation WebView2 windows lazily on first show/hotkey; deduplicate startup `settings.get` and make tray session fetch async; share one `reqwest::Client` in `updates.rs`/`harness_updates.rs` and avoid double-fetching `latest.json`; eliminate Claude's first-turn double spawn by passing instructions at `new_session` and replace `icacls.exe` calls with Win32 `SetNamedSecurityInfoW` / DACL; parallelize independent CLI probes in `retinue-runtime` and skip `codex login status` when `account/read` succeeds; key ACP catalog cache by binary version with longer TTL; reuse scratch buffers in `retinue-speech` `capture`/`resample` and stream/move cloud WAV buffer.
- **Tests:** `cargo test -p retinue-adapter-claude -p retinue-runtime -p retinue-adapter-acp -p retinue-speech`, `cargo run -p retinue-runtime --example probe-timing`, short-path `cargo test -p retinue-desktop --lib`.

---

## Wave 5 — Frontend Performance & Bundle Diet

All **4 tasks (5A–5D)** touch **disjoint file groups** (coordinate `App.tsx` edits carefully: 5A owns lazy imports/dialog splits, 5B owns hooks/state/tauri, 5C owns render/memoization — run **5A first**, then **5B, 5C, 5D in parallel** so `App.tsx` never has merge conflicts!).

| Task | Ordering | Risk | Expected Payoff |
|---|---|---|---|
| **5A** (Bundle Splitting & `BlobCanvas` Dead Imports) | Run first in Wave 5 | Medium | Cuts initial Desktop/Web JS by **~500–850 KB (25–40%)**, removes 58 dead SVGs from Remote PWA, cuts Web/Remote initial snapshot by ~55% |
| **5B** (React Compiler, IPC Multiplexing & `applyEvent`) | Parallel after 5A | Medium | Restores React Compiler on 9 hot components, cuts IPC listeners >90%, eliminates unhandled-event full-tree re-renders |
| **5C** (`SafeMarkdown`, Large Lists & Companion Paint) | Parallel after 5A | Low-Medium | O(1) streaming markdown, smooth 120+ convo & 1,000-msg scrolling, zero idle companion DOM walks |
| **5D** (Dead UI Modules & CSS Consolidation) | Parallel after 5A | Low | Removes 5 dead UI components, dead `retinueUi.css`, and redundant `haze-zephium.css` token overrides |

### Task 5A — Bundle Diet & Lazy Screens
- **Files:** `apps/desktop/src/blob/BlobCanvas.tsx`, `apps/desktop/src/ui/ConfirmDialog.tsx` (new, extracted from `BlobPage.tsx`), `apps/desktop/src/ui/SecretRequests.tsx` (new, extracted from `SecretsPage.tsx`), `apps/desktop/src/ui/VaultUseRequests.tsx` (new, extracted from `VaultPage.tsx`), `apps/desktop/src/ui/BlobPage.tsx`, `apps/desktop/src/ui/SecretsPage.tsx`, `apps/desktop/src/ui/VaultPage.tsx`, `apps/desktop/src/ui/WhatsNew.tsx`, `apps/desktop/src/ui/App.tsx`, `apps/desktop/src/main.tsx`, `apps/desktop/src/web/webTauri.ts`, `apps/desktop/src/remote/remoteTauri.ts`
- **Changes:** Remove unreachable `HazeMark`/`BitbotCanvas`/`ClassicBlobCanvas`/`PaintedBlob` imports and unused `useThemeStyle()` from `BlobCanvas.tsx`; convert `WhatsNew.tsx:10` `docs/releases/*.md` glob to lazy (or lazy-load `WhatsNewDialog`); extract `ConfirmDialog`, `SecretRequests`, `VaultUseRequests` into standalone files; `React.lazy` `Companion`, `DictationBubble`, `TasksView`, `TeamPage`, `ChangesView`, `BlobPage`, `FirstRunOnboarding`, `DocumentPane`, `MachineConversation`, `DiagnosticsDialog`, `ProjectSearchDialog`; pass `{ lazy: true }` in `webTauri.ts:45` and `remoteTauri.ts:63`.
- **Gate:** `cd apps/desktop; npm run build && npm run build:web && npm run build:remote`, `npx vitest run src/preview/demoCoverage.test.ts src/ui/themeBuild.test.ts src/remote/remoteBuild.test.ts` (verify `dist/assets/index-*.js` drops from 2.02 MB to <1.4 MB and `dist-remote` drops all 58 character SVGs).

### Task 5B — React Compiler Restoration, IPC Multiplexing & `applyEvent`
- **Files:** `apps/desktop/src/ui/withFinally.ts` (new), `apps/desktop/src/ui/Companion.tsx`, `apps/desktop/src/ui/SettingsSheet.tsx`, `apps/desktop/src/ui/ChangesView.tsx`, `apps/desktop/src/ui/TerminalDock.tsx`, `apps/desktop/src/ui/TasksView.tsx`, `apps/desktop/src/ui/useTasks.ts`, `apps/desktop/src/ui/delegations.ts`, `apps/desktop/src/remote/RemoteApp.tsx`, `apps/desktop/src/tauri.ts`, `apps/desktop/src/types.ts`, `apps/desktop/src/ui/busySend.ts`
- **Changes:** Share `withFinally` across the 9 components/hooks currently skipped by React Compiler; multiplex `daemon-event` through one `Set` in `tauri.ts:326-329`; return `snapshot` unchanged on unhandled events in `types.ts:630` (track `sequence` in a ref) and tail-scan `message.delta`; consolidate the 4 startup `settings.get` calls into one; route `busySend.ts:45` through `catalogCache.ts`.
- **Gate:** `npm run typecheck`, `cd apps/desktop; npx vitest run src/types.test.ts src/ui/busySend.test.ts src/remote/RemoteApp.mounted.test.tsx`.

### Task 5C — Streaming Markdown, Large List & Companion Rendering
- **Files:** `apps/desktop/src/ui/SafeMarkdown.tsx`, `apps/desktop/src/ui/ConversationsPanel.tsx`, `apps/desktop/src/ui/DiffBody.tsx`, `apps/desktop/src/ui/hazeSpotlight.ts`, `apps/desktop/src/ui/App.tsx` (render helpers: `quickSwitcherItems`, `useClock` isolation, preview effect deps, stable `onOpenLink`), `apps/desktop/src/ui/Companion.tsx` (remove no-dep `useLayoutEffect`, gate `useSessionRepository` on expanded mode, reuse clock).
- **Changes:** Memoize `parseMarkdownBlocks` + split completed blocks from trailing streaming block; memoize `ConversationsPanel` derivations on structural session keys (ignoring text deltas) and window long message/diff lists; pre-index `DiffBody` comments in a `Map` and use index-based keys; gate `quickSwitcherItems` on `quickSwitcherOpen`; add dependency arrays to preview effects (`App.tsx:1797, 1804`); scope `hazeSpotlight` to `[data-style="haze"]`.
- **Gate:** `npm run perf:render` (expect substantial drop below `perf-budgets.json`'s 8 s median), `cd apps/desktop; npx vitest run src/ui/SafeMarkdown.mounted.test.tsx src/ui/Phase3.mounted.test.tsx`.

### Task 5D — Dead UI Modules & CSS Consolidation
- **Files:** Delete `apps/desktop/src/ui/BotEditor.tsx`, `ComposerExecutionSwitch.tsx` (+ `.mounted.test.tsx`), `DensityControl.tsx` (+ `.mounted.test.tsx`), `TaskTree.tsx`, `PixelClouds.tsx`, `retinueUi.css` (after `.schedules-templates` moved in Wave 1F); update `apps/desktop/src/ui/taskViews.test.ts`, `apps/desktop/src/blob/retinue.ts` (remove always-false `legacyPixelEnabled`/`retinueEnabled`/`useRetinue`), `apps/desktop/src/ui/themes/haze.css`, `apps/desktop/src/ui/themes/haze-zephium.css`, `apps/desktop/src/ui/SettingsSheet.tsx` (remove `retinueUi.css` import).
- **Changes:** Remove dead components and dead always-false helpers (keeping `normalizeLook`/`normalizeTheme` retired-look migrations intact!); deduplicate overlapping token rules between `haze.css` and `haze-zephium.css` (keeping static imports in `main.tsx`).
- **Gate:** `npm run typecheck`, `npm run check:corners`, `cd apps/desktop; npx vitest run src/ui/themeBuild.test.ts src/blob/retinue.test.ts src/preview/demoCoverage.test.ts`.

---

## Wave 6 — Structural Organization, Shared Helpers & Documentation Sync

All **4 tasks (6A–6D)** are **file-disjoint** and run in parallel.

| Task | Parallel With | Risk | Scope |
|---|---|---|---|
| **6A** (Split `retinue-storage/src/lib.rs`) | 6B, 6C, 6D | Medium (pure refactor, big move) | 13,542-line monolith → ~10 focused modules |
| **6B** (Daemon & Adapter Shared Helpers) | 6A, 6C, 6D | Low-Medium | Eliminate 29× `invalid`, 18× `now`, 11× `one_line`, hand-rolled SHA-256/Base64, duplicated WS loop |
| **6C** (Split `App.tsx`, Unify Bridges & Split `fixtureBridge.ts`) | 6A, 6B, 6D | Medium | 4,026-line `App.tsx` → 5 focused modules; unify 3 bridges; split 3,402-line `fixtureBridge.ts` |
| **6D** (Docs & Skill Sync) | 6A, 6B, 6C | Low | Sync `README.md`, `invariants.md`, `architecture.md`, `docs/operations/`, fix 32 broken links, update `.claude/skills/` |

### Task 6A — Split `crates/retinue-storage/src/lib.rs` (13,542 Lines)
- **Files:** `crates/retinue-storage/src/lib.rs` → split into `schema.rs`, `migrations.rs`, `sessions.rs`, `messages.rs`, `agents.rs`, `projects.rs`, `permissions.rs`, `events.rs`, `usage.rs`, `tasks.rs`, `delegations.rs`, and `tests/` (behavior-preserving refactor; also remove duplicate `subscription_plans` DDL at `lib.rs:2948`).
- **Gate:** `cargo test -p retinue-storage`, `cargo clippy -p retinue-storage --all-targets -- -D warnings`.

### Task 6B — Daemon & Adapter Helper Deduplication
- **Files:** `crates/retinue-daemon/src/errors.rs` (new), `crates/retinue-daemon/src/time.rs` (new), `crates/retinue-daemon/src/ws_common.rs` (new), `crates/retinue-daemon/src/endpoints.rs` (new), daemon callers, `crates/retinue-agent-core/src/lib.rs` (use `sha2` crate), `crates/retinue-adapter-acp/src/sha256.rs` (delete, use `sha2`), `crates/retinue-adapter-claude/src/lib.rs` (use `base64` crate), `crates/retinue-speech/src/` (dedupe WAV & RMS helpers), `crates/retinue-daemon/src/{main.rs,remote/mod.rs,secrets.rs,project_clone.rs}` (remove obsolete `#[allow(dead_code)]` and `RETINUE_ || RETINUE_` typo).
- **Gate:** `cargo clippy --workspace --exclude retinue-desktop --all-targets -- -D warnings`, `cargo test --workspace --exclude retinue-desktop`.

### Task 6C — Split `App.tsx`, Unify Frontend Bridges, Deduplicate UI Helpers & Split `fixtureBridge.ts`
- **Files:** `apps/desktop/src/ui/App.tsx` → extract `useDaemonSnapshot.ts`, `useWindowSettings.ts`, `ComposerPane.tsx`, `ConversationTranscript.tsx`; `apps/desktop/src/transport/tauriTypes.ts` + `daemonReads.ts` (shared by `tauri.ts`, `webTauri.ts`, `remoteTauri.ts`); consolidate `formatBytes`/`messageOf`/`recordFrom`/`isRecord` & `BroadcastChannel` hook (`appText.ts`, `DiagnosticsDialog.tsx`, `SettingsSheet.tsx`, `SkillsPage.tsx`, `OwnerComputer.tsx`, `changesChannel.ts`, `MachineBots.tsx`); split `apps/desktop/src/preview/fixtureBridge.ts` into `preview/fixtures/*.ts` while keeping `fixtureBridge.ts` as the single re-exporting entry.
- **Gate:** `npm run typecheck`, `npm test`, `cd apps/desktop; npm run build && npm run build:web && npm run build:remote`, `npm run check:architecture`.

### Task 6D — Documentation, Broken Links, and Skill Synchronization
- **Files:** `README.md`, `docs/README.md`, `docs/reference/invariants.md`, `docs/reference/architecture.md`, `docs/operations/implementation-status.md`, `docs/operations/session-handoff.md`, `docs/library/content/guides/looks-and-appearance.md`, `docs/history/agents-amendments.md`, `docs/research/n8n-nod/09-system-prompt.md`, `crates/retinue-daemon/src/diagnostics.rs:12-13` (doc comment), `.claude/skills/retinue-development/{SKILL.md,references/codebase-map.md,references/verification.md,references/pipeline.md,references/lessons/gates.md,references/lessons/ui.md,references/lessons/daemon.md}`.
- **Changes:** Bring root & operations docs up to `0.2.0-beta.20` (5 coding agents, Haze/Stone looks, Retinue Web, daemon terminal, Linux, `RUST_MIN_STACK`); add 28 Nov–3 Dec rows to `invariants.md`; fix the 32 broken links in `docs/library/catalog.json`; fix the duplicate paragraphs in `codebase-map.md:194` & `lessons/gates.md:155`, corrupted `\x0c` byte in `pipeline.md:27`, and `verification.md:65` misdiagnosis; record the Wave 1–5 lessons; rebuild library with `npm run docs:build` and verify `npm run docs:check`.
- **Gate:** `npm run docs:check`, `npm run check:format`.

---

## Summary: Top 10 Highest-Payoff Changes & Wave Timings

### Ten Changes With the Biggest Payoff

| Rank | Change | Wave | Concrete Payoff |
|---:|---|---|---|
| **1** | **Fix `is_team_tool_permission` substring bypass (B-01)** | 1A | Closes a Critical arbitrary-approval bypass where any prompt-injected shell command containing `mcp__retinue__` auto-approves ahead of `ask`/`plan`/`auto`/automation. |
| **2** | **Fence `owner_computer` cards across Remote, Web & MCP + close revoked Web sockets (B-02, B-03)** | 1B | Restores core `invariants.md:19` & 28 Nov Retinue Web security boundaries; stops revoked browser tabs from streaming live terminal & daemon events. |
| **3** | **Fix Tauri daemon supervisor retry stall & bootstrap stderr deadlock (B-37, B-38)** | 1E | Eliminates permanent `"restarting"` hang after a single failed restart and 120 s startup deadlocks when `retinued` prints >4 KiB to stderr. |
| **4** | **Split `retinue-daemon` into `lib.rs` + real test modules & box `router::dispatch()` (P-14)** | 3B | Breaks the 20,513-line `include!` monolith (499 MB PDB, 92.5 MB test binary, ~20 min cold link) and removes the 32 MiB `RUST_MIN_STACK` workaround across local dev and CI. |
| **5** | **Fix Cargo triple TLS (`aws-lc-rs`) & workspace-wide `serde_json/arbitrary_precision` (P-06, P-14)** | 3A | Cuts Rust compile time (drops `aws-lc-rs` C/ASM build) and removes heap `String` allocation on every `serde_json::Number` across the entire daemon, adapters, and shell. |
| **6** | **Coalesce `ThinkingDelta`, stop 100 ms idle polling & eliminate ~25 `session_detail()` over-fetches (P-01–P-03)** | 4A | Cuts thinking-model SQLite commits by 10–30×, drops idle daemon DB queries to 0/sec, and saves 20–80 ms per prompt/turn/MCP call on long conversations. |
| **7** | **Strip unreachable imports from `BlobCanvas.tsx`, lazy-load `WhatsNew`/screens & `{ lazy: true }` in Web/Remote (P-13)** | 5A | Cuts initial Desktop/Web JS bundle by ~500–850 KB (25–40%), removes 58 dead SVGs + `robot-heads` from Remote PWA precache, and shrinks initial Web/Remote snapshot payloads by ~55%. |
| **8** | **Restore React Compiler on 9 hot components, multiplex Tauri `daemon-event` & stop `applyEvent` churn (P-08, P-09, P-12)** | 5B | Restores auto-memoization across `Companion`, `SettingsSheet`, `ChangesView`, `TasksView`, `TerminalDock`, and `RemoteApp`, cuts IPC event listeners by >90%, and stops unhandled events from re-rendering `App`. |
| **9** | **Fix `compact_database` `busy_timeout(0)` & move storage submodule reads to `read_conn` (B-24, B-25, P-04)** | 1D + 4B | Eliminates post-vacuum `SQLITE_BUSY` failures, 200-fsync unbatched maintenance loops, and writer-mutex contention on Web/connector/prompt reads. |
| **10** | **Fix ACP 8 KiB stderr close crash, non-UTF-8 stdout crash & `SessionEventSink` task leak (B-28–B-30)** | 2B | Stops shared OpenCode/Antigravity/Grok/Codex processes from crashing all active conversations on >8 KiB stderr or a single non-UTF-8 byte, and stops per-session relay task leaks. |

### Estimated Duration by Wave

| Wave | Focus | Parallel Lanes | Parallel Wall Time | Single-Agent Time |
|---|---|---:|---:|---:|
| **Wave 0** | Wait for active 4 lanes + corner check | 1 | 15 min | 15 min |
| **Wave 1** | Security & critical correctness (`1A`–`1F`) | 6 | 0.5–1 day | 2–2.5 days |
| **Wave 2** | Adapters, process, speech, runtime, daemon locks & UI bugs (`2A`–`2E`) | 5 | 0.5–1 day | 2–2.5 days |
| **Wave 3** | Cargo hygiene, daemon test split, Vitest harness & CI (`3A`–`3D`) | 4 | 1 day | 2.5–3 days |
| **Wave 4** | Daemon, storage & native performance (`4A`–`4D`) | 4 | 1–1.5 days | 3–3.5 days |
| **Wave 5** | Frontend bundle diet, React Compiler, lists & dead CSS (`5A` → `5B`–`5D`) | 1 then 3 | 1–1.5 days | 2.5–3 days |
| **Wave 6** | Split `retinue-storage`, `App.tsx`, `fixtureBridge.ts`, shared helpers & docs (`6A`–`6D`) | 4 | 1.5–2 days | 4–4.5 days |
| **Total** | Full cleanup & optimization programme | 4–6 lanes | **~5.5–8 days** | **~16–19 days** |

---

## Proposed `.claude/skills/retinue-development/` Updates (Deferred — Read-Only Scope This Turn)

Apply during Wave 6D (or immediately by the Director):
- **`references/lessons/daemon.md`:** (1) Permission cards reused across features (`owner_computer`, `connectors`) inherit Remote/Web/External MCP reach unless fenced in all 4 places (`remote/policy.rs`, `web/mod.rs`, `external.rs`, `router.rs`); (2) never match auto-approval on serialized `raw.to_string()`; (3) restore SQLite `busy_timeout` instead of zeroing it after `VACUUM`; (4) always spawn stderr drainers before `await_bootstrap` and never close a child's stderr pipe after a fixed byte cap; (5) keep `default-features = false` on `rustls` everywhere and avoid `serde_json/arbitrary_precision`.
- **`references/lessons/ui.md`:** (1) React Compiler skips components containing `try ... finally` — use shared `withFinally`; (2) never rely on synchronous side-effect flags mutated inside React 19 `setState` updaters (`useTasks.ts`); (3) keep `vite.web.config.ts` in `tsconfig.json`; (4) keep lightweight dialogs/listeners (`ConfirmDialog`, `SecretRequests`, `VaultUseRequests`) out of lazy page modules.
- **`references/verification.md`:** Correct line 65 (`FIX37.updateBadge.mounted.test.tsx:194-200` fails due to `mount()` before `mockResolvedValue`, not `beta.36`); replace retired `?style=retinue`/`wallpaper`/`glass` at `:122, :162`.
- **`references/codebase-map.md`, `references/lessons/gates.md`, `references/pipeline.md`, `SKILL.md`:** Delete duplicate paragraph at `codebase-map.md:194` and duplicate bullet at `lessons/gates.md:155`; fix `\x0c` byte at `pipeline.md:27`; update `SKILL.md:14, 34` to 5 coding agents and Haze + Stone.
