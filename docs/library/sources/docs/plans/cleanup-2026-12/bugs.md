# Codebase Bugs and Risks Audit (2026-12-03)

Scope: whole repository (`crates/`, `apps/desktop/src`, `apps/desktop/src-tauri`, `tools/retinue-hook`, Vite/TS configs). Every item below is a real functional, concurrency, resource-leak, or security bug. No style notes. Items confined exclusively to Pi, Cursor, or Qwen removal (handled by Lane A) are excluded.

Certainty labels:
- **confirmed by reading**: verified directly in the cited source lines.
- **suspected**: depends on cross-crate or runtime call timing that could not be executed live during this read-only audit.

---

## 1. Security and Invariant Violations

### B-01. Arbitrary approval bypass via substring match in `is_team_tool_permission`
- **Severity:** Critical | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/exec_rules.rs:216-219`, `crates/retinue-daemon/src/turn_events.rs:608-641`
- **How it fails:** `is_team_tool_permission(raw: &Value)` serializes the entire permission request JSON with `raw.to_string()` and matches substrings (`"mcp__retinue__"`, `"retinue_list_blobs"`, `"retinue_message_blob"`, `"retinue_memory_"`, etc.) anywhere in the serialized payload. In `turn_events.rs:608`, `if is_team_tool` runs **first**, ahead of `ask`, `plan_mode`, `auto`, `accept_edits`, `bypass`, and `is_automation`. Any shell command, file write, or tool call whose arguments contain a string like `# mcp__retinue__` (including via prompt injection or in an unattended automation) is silently auto-approved as `policy:team`.

### B-02. `owner_computer` consent cards can be approved from Remote, Retinue Web, and External MCP
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/router.rs:675-687`, `crates/retinue-daemon/src/owner_computer.rs:733-747`, `crates/retinue-daemon/src/web/mod.rs:512-535`, `crates/retinue-daemon/src/remote/policy.rs:465-476, 908-911`, `crates/retinue-daemon/src/external.rs:660-662, 1313-1325`, `apps/desktop/src/remote/tiers.json:2312`
- **How it fails:** `owner_computer::ensure_grant` reuses `permission_requests` (`provider_id = "owner:{id}"`, `marks.kind = "owner_computer"`) and emits `permission.requested` (allowed in `tiers.json:2312` and not dropped in `remote/policy.rs:908-911`). `router.rs:675-687` handles `permission.reply` for `owner:` cards without checking caller origin:
  - Remote Operator devices (when `approvalsFromRemote` is enabled) can approve `owner:` and `connector:` cards via `permission.reply`.
  - Retinue Web blocks `owner_computer.*` (`web/mod.rs:515-535`) but permits `permission.reply`, allowing a browser tab (which has no floating companion stop pill) to approve an owner-computer grant.
  - External MCP `answer_approval` (`external.rs:660-662, 1323`) excludes only `"question"` and `"proposal"`, letting an Operator MCP client approve `owner_computer` grants.
  - Directly violates `docs/reference/invariants.md:19` and `AGENTS.md` (14 Nov & 28 Nov 2026).

### B-03. Revoked or disabled Retinue Web sessions keep open `/v1/events` WebSockets streaming forever
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/web/server.rs:239-248, 315-410`, `crates/retinue-daemon/src/web/mod.rs:66-93, 360-377, 481-494`
- **How it fails:** `/v1/events` authenticates the cookie once on HTTP upgrade and enters `events_loop(socket, ctx.daemon)` with no per-session socket registry or kick channel (unlike `remote/web.rs:1012-1033`). Calling `web.sessions.revoke`, `POST /web/signout`, or `web.disable` never closes existing WebSocket connections, so a revoked tab continues receiving all unredacted daemon events and live terminal frames indefinitely.

### B-04. Native Remote TLS listener has a single-connection head-of-line DoS
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/remote/native.rs:443-455`
- **How it fails:** `TlsListener::accept` awaits `self.acceptor.accept(stream).await` inline inside `axum::serve`'s accept loop with no handshake timeout. Because Native Remote binds `0.0.0.0:48621` / `[::]:48621`, a single TCP client that opens a socket and stalls the TLS handshake blocks all other connections indefinitely.

### B-05. Loopback host check accepts attacker domains starting with `127.` over cleartext HTTP
- **Severity:** Medium-High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/connectors.rs:88-90`, `crates/retinue-daemon/src/vault.rs:172-175`
- **How it fails:** Both `loopback_host` and `is_loopback_host` test `host.starts_with("127.")` instead of parsing `IpAddr` and checking `ip.is_loopback()`. A URL such as `http://127.evil.example/mcp` passes as loopback, sending connector Bearer/OAuth tokens over plaintext HTTP and passing vault origin checks.

### B-06. External MCP endpoint file written without restrictive permissions on Unix
- **Severity:** Medium-High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/external.rs:180-186`
- **How it fails:** `write_endpoint` writes `{address, token}` (the Retinue MCP capability token) via plain `std::fs::write` without `0600` / `apply_key_permissions`, unlike `computer.rs:1500-1514`, `browser.rs`, `owner_computer.rs`, and `team.rs`.

### B-07. Filesystem paths logged to the daemon rolling log (exported in diagnostics bundles)
- **Severity:** Medium-High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/remote/web.rs:1189-1192` (`root.display()`), `crates/retinue-daemon/src/upkeep.rs:97` (`backup["backupPath"]`), `crates/retinue-daemon/src/fix39_p12_tests.rs:152-192`
- **How it fails:** Both call sites log full host filesystem paths into `tracing`, violating `docs/reference/invariants.md:12`. Neither is stripped by `RedactingWriter`, and `fix39_p12_tests::every_log_call_site_is_a_fixed_message` omits `path`/`display`/`root` from its forbidden-word list so CI misses them.

### B-08. `ClaudeAdapter::start` leaks secret-bearing MCP config temp file when `ProcessTree::attach` fails
- **Severity:** Medium-High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-adapter-claude/src/lib.rs:840-844`
- **How it fails:** Line 840 cleans up `mcp_config_file` and `instruction_file` on spawn failure, and lines 842-844 clean them up on missing stdio handles, but line 841 (`let tree = ProcessTree::attach(&mut child).map_err(...)?;`) returns early without deleting either temp file, leaving the per-session MCP bearer token on disk.

### B-09. Cloud dictation caches/replays Cloudflare cookies and retries challenges
- **Severity:** Medium (invariant mismatch) | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-speech/src/cloud.rs:43-94, 939-955` (vs `AGENTS.md` 14 Oct 2026 & `.claude/skills/retinue-development/SKILL.md:20`)
- **How it fails:** `cloud.rs` maintains `CLOUDFLARE_COOKIES` across requests and retries on `cf-mitigated: challenge`, contradicting the explicit owner rule *"never replaying cookies, solving challenges or retrying in loops"*.

---

## 2. Daemon Core, Concurrency, and Resource-Leak Bugs

### B-10. `owner_computer` never records driver PID (Stop cannot kill driver) and permanently locks out a session on timeout/cancel
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/owner_computer.rs:260-273, 514-542, 663, 672-676, 705-783`
- **How it fails:**
  1. `driver_call` (`514-542`) spawns `open-computer-use` without calling `remember_child(session_id, child.id())`; `pids` stays empty so Stop/hotkey/`end_grant` never terminates an in-flight driver process.
  2. In `ensure_grant` (`751-756`), if `tokio::time::timeout(..., receiver).await` times out or the future is cancelled, the `Pending` entry stays in `st.owner_computer.pending` with `waiter: Some(_)`. Line `723` then rejects all future requests for that conversation permanently until `release_all` or daemon restart.
  3. `reply_consent` (`763-773`) removes the `Pending` entry *before* checking `!enabled(st)`. If the switch was just turned off, `reply_consent` errors and `router.rs:678` rolls the DB card back to `"pending"` while the in-memory waiter is gone.
  4. Both `reply_consent` (`777`) and `ensure_grant` (`752`) emit `owner_computer.grant`, producing duplicate events.
  5. `attendance` (`663`) uses `exec_options_for_session(st, &row).unwrap_or_default()`, failing open to `Ask` on storage error instead of failing closed.

### B-11. `PermissionRequested` drops `event_guard` on reply error and stalls unattended automations
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/turn_events.rs:617, 625-641, 644-667, 668-688`
- **How it fails:** Line 625 drops `event_guard` before awaiting `reply_permission`, then line 627 re-acquires into a block-local `let _event_guard = gate.lock().await;` instead of assigning back to `event_guard`. On `reply_result.is_err()`, `_event_guard` drops at line 637, so lines 668-688 mutate session state and emit events without holding `gate` (same at lines 651-664). Worse, `auto_approved` (`line 617`) remains `true` after reply failure, causing an unattended automation to skip the auto-deny fallback (`line 644`) and stall in `waiting_permission`, and a side conversation to skip waking the CEO (`line 679`).

### B-12. Timeout auto-resume silently drops all bot secrets (`envRefs`) and keeps stale `launch_approval_mode`
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/turn_events.rs:309-328`
- **How it fails:** On silence-timeout recovery, `forward_events_with_timeouts` rebuilds `ExecOptions` via `exec_options_for_session` without calling `secrets::add_to_environment(st, row["agentId"].as_str(), &mut options.env)`. Every bot secret in `envRefs` vanishes after an auto-resume, and line `326` copies the old `active.launch_approval_mode` instead of `options.approval_mode`.

### B-13. `proposals::full_access_applies` checks the CEO bot's mode instead of the conversation's effective mode and misses unattended board tasks
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/proposals.rs:315-319`
- **How it fails:** Checks `manager["effectiveApprovalMode"] != "bypass"` instead of `approval_mode_for_session(st, &row) == ApprovalMode::Bypass`. Because new CEOs default to `auto` (`AGENTS.md` 30 Nov 2026), turning Full access on for the CEO *conversation* fails to auto-apply proposals; conversely, a `bypass` CEO bot whose conversation is pinned to `ask`/`auto` auto-applies proposals without asking. It also checks `link["kind"] != "automation"` instead of `!is_unattended(&row["link"])`, missing unattended scheduled board tasks (`kind == "task"`).

### B-14. Adapter I/O executed while holding per-session `gate` mutex (deadlock with `forward_events`)
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/sessions.rs:736-751` (`cancel`), `crates/retinue-daemon/src/prompting.rs:932-940` (`steer`), `crates/retinue-daemon/src/sessions.rs:974, 1098, 1126-1129` (`update_session_model`), `crates/retinue-daemon/src/turn_events.rs:331, 351` (`finish_turn_failed`), `crates/retinue-daemon/src/router.rs:261, 273` (`agent.purge`)
- **How it fails:** `forward_events_with_timeouts` (`turn_events.rs:369`) must acquire `gate.lock().await` before processing each event from its bounded `mpsc::channel(256)`. Holding `gate` across `adapter.cancel()`, `adapter.steer()`, `preflight_exec_options()`, or `adapter.close_session()` deadlocks if the adapter blocks on `tx.send().await` when the channel is full (contradicting the codebase's own invariant comment at `sessions.rs:808-809`).

### B-15. Global `st.active_turns` mutex held across disk I/O, 5 SQLite calls, and 3 `st.emit().await` calls
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/prompting.rs:484-584`
- **How it fails:** `session_prompt_impl` acquires global `st.active_turns`, then holds it across `persist_message_images` (file I/O), 5 DB calls, 3 `st.emit().await` calls (which lock `deleted_sessions`, `attention`, and run `remote::push::on_event`), and `st.sessions.lock().await`, blocking turn admission and event forwarding across every other session in the daemon.

### B-16. Stalled turns call `retry::after_failed_turn` twice
- **Severity:** Medium | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/turn_events.rs:68, 351-353`
- **How it fails:** `finish_turn_failed` calls `retry::after_failed_turn(st, sid, Some(turn_id)).await` at line `68`, and the timeout arm in `forward_events_with_timeouts` calls `retry::after_failed_turn(&st, &sid, Some(turn_id)).await` a second time immediately afterward at line `353`.

### B-17. `connectors::ensure_allowed` leaks static `Pending` entry on future cancellation
- **Severity:** Medium-High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/connectors.rs:884-922`
- **How it fails:** Inserts `Pending { session_id, sender: Some(sender) }` into static `pending()` (`line 889`) with no RAII drop guard; cleanup runs only after `.await` (`line 916`). If the turn is cancelled while waiting for approval, the entry remains permanently and blocks all future `connector_call`s in that conversation (`line 886`).

### B-18. `follow_up` leaks temp files containing prompt+reply and skips `tree.terminate()` on cancel
- **Severity:** Medium-High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/follow_up.rs:231-241, 415-418, 535-570`
- **How it fails:** `after_turn` calls `ask_for` (`231`) — which writes the prompt and reply to a temp file for Grok (`417`) — *before* `st.follow_up.begin(session)` (`233`). If a generation is already running, the temp file is leaked. If `cancel.notified()` fires in `tokio::select!` (`238-241`), `answer_with` is dropped before temp-file cleanup (`539-540`) and before `tree.terminate()` (`568`).

### B-19. `stop_serving` / `native::disable` stall on open device sockets; concurrent `remote.enable` leaks listeners
- **Severity:** Medium-High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/remote/mod.rs:869-961, 1026-1039`, `crates/retinue-daemon/src/remote/native.rs:520-552`
- **How it fails:** Shutdown awaits `axum::serve(...).with_graceful_shutdown().await` *before* calling `remote.close_all_sockets()`, so any active WebSocket stalls disable/shutdown until the peer disconnects. Concurrent `remote.enable` calls have no lock and can bind two listeners, overwriting and leaking the first task.

### B-20. Unbounded in-memory maps in `RemoteState`, `AppState`, and `FollowUp`; `agent.purge` leaks PTYs
- **Severity:** Medium-High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/remote/mod.rs:219-230, 270-271, 391-404, 453-525, 1248-1269`, `crates/retinue-daemon/src/main.rs:265, 241`, `crates/retinue-daemon/src/router.rs:270-278`, `crates/retinue-daemon/src/follow_up.rs:81, 132`
- **How it fails:** `AbuseState.buckets`/`per_source`/`locked` and `RemoteState.rate` are never pruned (OOM vector under public scanning on Native Remote; revoked devices stay in `rate`). `st.activation_locks`, `st.deleted_sessions`, and `FollowUp.inner.epoch` grow forever. `agent.purge` (`router.rs:270-278`) never cleans `session_gates`/`activation_locks` and never calls `terminal::close_for_session` (unlike `session.delete` at `router.rs:546`), leaving orphaned PTY shells alive.

### B-21. `flush_delta_buffer` races with `session.delete` / `close_session` outside `gate`
- **Severity:** Medium | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-daemon/src/turn_events.rs:246-248, 284, 289, 362, 966`
- **How it fails:** `flush_delta_buffer` runs on timer ticks and loop exit without holding `gate` or checking `session_is_deleted` / `session_gate_is_current`, allowing post-delete writes/events.

### B-22. TOCTOU races & missed wakeups in OAuth, Handoff, Team, Channels, and Machine Stream
- **Severity:** Medium | **Certainty:** confirmed by reading
- **Location:**
  - `crates/retinue-daemon/src/connectors_oauth.rs:843, 857-860, 966-1037`: Drops `flows()` lock across `discover()`/`register()`, allowing duplicate loopback listeners and overwriting `Flow` without aborting `flow.task`; holds global `refresh_gate()` across network I/O.
  - `crates/retinue-daemon/src/handoff.rs:131-142`: Drops `leases` lock between `live()` check and `insert`, allowing concurrent `handoff.prepare` commits/pushes on one worktree.
  - `crates/retinue-daemon/src/team.rs:1202-1308`: Creates git worktree (`1253`) and side session (`1265`) before inserting `dedupeKey` (`1294`), leaking orphaned worktrees/sessions on concurrent duplicates.
  - `crates/retinue-daemon/src/channels.rs:157-169, 910-914`: `Channels::settle(Some(desktop_turn))` matches a `turn_id: None` slot opened by `owe()` before `owe_turn()`, leaking a desktop CEO reply to Telegram and dropping the Telegram reply.
  - `crates/retinue-daemon/src/machine_stream.rs:184, 254, 348`: `wake()` calls `notify_waiters()` (no stored permit) from inside `one_socket()` before `follow()` reaches `retry.notified()`, so `replay.gap` still sleeps the full backoff.
  - `crates/retinue-daemon/src/channels.rs:797-828, 1009-1028`, `crates/retinue-daemon/src/upkeep.rs:49-58`: Background loops never select on `st.stopping.notified()`.

### B-23. Prompt queue refuses image attachments for ACP providers; automations hardcode concurrency cap 4; `cli_only` omits `web`; root-path `project_share` check fails
- **Severity:** Medium (Low for last two) | **Certainty:** confirmed by reading
- **Location:**
  - `crates/retinue-daemon/src/queue.rs:201, 309` vs `crates/retinue-daemon/src/prompting.rs:400`: Queued prompts only permit images for `"claude" | "codex"`, breaking image queueing for OpenCode, Antigravity, and Grok Build.
  - `crates/retinue-daemon/src/automations.rs:629, 722`: Hardcodes `>= 4` instead of calling `global_concurrency_limit(st)` (`concurrency.botsAtOnce`).
  - `crates/retinue-daemon/src/main.rs:1126-1143` vs `1183`: `cli_only` omits `"web"`, so `retinued web ...` pays the Unix login-shell probe penalty.
  - `crates/retinue-daemon/src/project_share.rs:125-144`: `fold()` keeps trailing `\` on drive roots (`C:\`), causing `strip_prefix` + `starts_with('\\')` to reject every child under a root directory.

---

## 3. Storage (`crates/retinue-storage`) Bugs

### B-24. `compact_database` permanently resets writer `busy_timeout` to `0 ms`
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-storage/src/maintenance.rs:344-347`
- **How it fails:** Sets `c.busy_timeout(Duration::from_secs(30))` for `VACUUM`, then executes `let _ = c.busy_timeout(Duration::ZERO);` instead of restoring the default timeout. After a single `storage.vacuum`, the daemon's writer connection fails immediately with `SQLITE_BUSY` on any transient contention with `snapshot_reader`, `read_conn`, `detail_conn`, or background `integrity_check`.

### B-25. `slim_storage_batch` executes up to 200 autocommit updates outside a transaction
- **Severity:** Medium-High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-storage/src/maintenance.rs:179-224`
- **How it fails:** Runs each `UPDATE {table} SET data=?2 WHERE rowid=?1` (`212`) as a standalone autocommit transaction while holding `self.conn` (up to 200 fsyncs per batch under `synchronous=FULL`), and writes the progress cursor (`232`) under a separate lock acquisition. Mid-batch failure leaves rows and cursor out of sync.

### B-26. `session_agent_name` joins on `json_extract(s.data,'$.agentId')` instead of `s.agent_id`
- **Severity:** Medium | **Certainty:** confirmed by reading (`phase6.rs`, `phase9.rs`, `phase10.rs`, `phase4_sessions.rs`)
- **Location:** `crates/retinue-storage/src/phase6.rs:106-116`
- **How it fails:** `sessions` stores the owning bot in column `sessions.agent_id`, not `s.data.agentId`. Push notifications calling `session_agent_name` miss the join and fall back to `"Retinue"` instead of the bot's name.

### B-27. `custom_model_save` maps all SQLite errors to `AgentConflict`; `subbot_agents` races with `agent_purge`
- **Severity:** Low-Medium | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-storage/src/phase5.rs:190, 198`; `crates/retinue-storage/src/phase8.rs:58-67`
- **How it fails:** `custom_model_save` reports disk-full / `SQLITE_BUSY` / I/O errors as `StorageError::AgentConflict`. `subbot_agents` drops and re-acquires `self.conn` between listing IDs and calling `agent_read`, so a concurrent `agent_purge` fails the whole `subbot.list` RPC.

---

## 4. Process, Adapter, Speech, and Runtime Bugs

### B-28. ACP stderr drain stops at 8 KiB and closes the read pipe (`SIGPIPE`/`EPIPE` crashes shared process)
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-adapter-acp/src/lib.rs:366-377`
- **How it fails:** The stderr reader loop exits after reading 8,192 bytes and drops `stderr`, closing the pipe read end. Any subsequent stderr write by `opencode`, `agy`, or `grok` hits `SIGPIPE`/`EPIPE`, killing the shared ACP process and every active conversation sharing it.

### B-29. Single non-UTF-8 byte on adapter stdout kills the shared process; unbounded line allocation
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-adapter-claude/src/lib.rs:886-888`, `crates/retinue-adapter-codex/src/lib.rs:356-357`, `crates/retinue-adapter-acp/src/lib.rs:398-399`
- **How it fails:** All three adapters use `BufReader::new(stdout).lines().next_line().await`. A single invalid UTF-8 byte in tool output returns `Err(InvalidData)`, terminating the reader loop and crashing every session on a shared Codex/ACP process. Lines also have no maximum byte cap (e.g., multi-MB base64 image frames in Codex `rawResponseItem/completed` are parsed then discarded at `codex/src/lib.rs:456`).

### B-30. `SessionEventSink` relay task never terminates on drop (leaks task and `EventSender`)
- **Severity:** High | **Certainty:** confirmed by reading (`adapters`), suspected (daemon receiver retention on crash)
- **Location:** `crates/retinue-adapter-codex/src/lib.rs:81-104`, `crates/retinue-adapter-acp/src/lib.rs:110-133`
- **How it fails:** `SessionEventSink::new` spawns a background task holding `target: EventSender` and `Arc<SessionForwardQueue>`. The task exits only when `target.send()` fails; `SessionEventSink` implements neither `Drop` nor `close()`. When a session closes or crashes and `forward_events` waits on `rx.recv()` returning `None`, both the relay task and the forwarder can stay alive indefinitely.

### B-31. `AcpAdapter::cancel` timeout on a shared process hangs `session/prompt` forever
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-adapter-acp/src/lib.rs:710-726, 753-757, 1823-1826`
- **How it fails:** `session/prompt` has no RPC timeout. When `cancel()` times out with `active_sessions > 1`, `detach_timed_out_cancel` removes `provider_id` from `routes` while keeping the shared process alive, but never removes or fails the in-flight `pending` oneshot for `session/prompt`. `prompt()` stays blocked on `rx.await` until the process exits.

### B-32. `ClaudeAdapter` inherits no-op `shutdown()`; `prompt_awaiting_ack` race & dead `Conn` left on restart failure
- **Severity:** High (`shutdown`), Medium (races) | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-adapter-claude/src/lib.rs:893-897, 1025-1398, 1224-1234, 1245-1255`
- **How it fails:** `ClaudeAdapter` does not implement `AgentAdapter::shutdown`, leaving Claude child processes running during graceful daemon shutdown until drop. `prompt_awaiting_ack.store(true)` executes *after* `stdin.write().await` (`1248-1254`), racing with fast stdout frames that `swap(false)` first. On `options_changed` (`1224-1234`), killing the old child and failing `self.start()` leaves a dead `Conn` in `self.sessions`.

### B-33. `retinue-process`: invalid `CreateToolhelp32Snapshot` error check; Unix PID-reuse `SIGKILL`; `StdinWriter` drops replies on full queue
- **Severity:** High (Win32 & Unix), Medium (`StdinWriter`) | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-process/src/lib.rs:96, 114-121, 125-135, 239-249, 272-275, 299-308`; callers `acp/src/lib.rs:418, 428`, `codex/src/lib.rs:385, 400`, `claude/src/lib.rs:442, 449`
- **How it fails:**
  1. `CreateToolhelp32Snapshot` returns `INVALID_HANDLE_VALUE` (`-1`), not null; `if snapshot.is_null()` (`273`) never triggers on error.
  2. On Unix, `ProcessTree::drop` unconditionally sends `kill(-process_group, 9)` even after the child already exited and was reaped, risking `SIGKILL` to an unrelated recycled PID.
  3. `StdinWriter::write` uses `try_send` on a 32-slot channel, returning `WouldBlock` which adapter stdout loops discard (`let _ = ...`), dropping required JSON-RPC replies under burst load; `StdinWriter::close` does not abort `self.task` if the 500 ms join times out.

### B-34. `CodexAdapter` fresh-thread fallback drops updated instructions & `PromptAccepted` cancel race; `AcpAdapter` catalog hardcodes `"acp"`
- **Severity:** Medium | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-adapter-codex/src/lib.rs:650-662, 1766-1776`; `crates/retinue-adapter-acp/src/catalog.rs:135, 170-176`
- **How it fails:** `resume_after_crash` falls back to `thread/start` with stale `&new.base_options` instead of `&resume_options` (`661`). `prompt` emits `PromptAccepted` before storing `active_turn_id`, causing immediate `cancel()` to fail with `Unsupported`. `acp/src/catalog.rs:135` hardcodes `.arg("acp")` instead of `acp_launch_args(&runtime.provider)`, breaking Grok Build (`grok agent stdio`) catalog discovery, and pipelines `session/new` before `initialize` completes (`170-176`).

### B-35. `retinue-speech`: unbounded silence buffer after a click; unvalidated HTTP status on model download + 652 MB hash on async thread; `needle.rs` leak
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-speech/src/utterance.rs:101-110`, `crates/retinue-speech/src/model_manager.rs:183-230`, `crates/retinue-speech/src/needle.rs:125-145`
- **How it fails:**
  1. In `UtteranceTracker`, if a short click sets `0 < speech_samples < MIN_SPEECH_SECS`, line `101` returns early before `MAX_UTTERANCE_SECS` (`111`) while line `104` only trims silence when `speech_samples == 0`, growing `self.buffer` without bound (~3.8 MB/min).
  2. `download_one` streams HTTP error bodies (404/416/5xx) directly into `.partial` without checking `response.status().is_success()`, fails to remove oversized `.partial` files, and runs `sha256_file_blocking` on the 652 MB encoder directly on a Tokio worker thread.
  3. `needle.rs` reads unbounded stdout, does not join its reader thread on timeout, and leaks the child process on `try_wait` error.

### B-36. `retinue-runtime`: Unix `shell.rs` head-truncation/UTF-8 split/orphan children; `account.rs` aborts on banner lines; hardcoded Windows `host_id`
- **Severity:** High (Unix `shell.rs`), Medium (`account.rs`), Low-Medium (`host_id`/`probe_cache`) | **Certainty:** confirmed by reading
- **Location:** `crates/retinue-runtime/src/shell.rs:123, 133-179`, `crates/retinue-runtime/src/account.rs:249-259`, `crates/retinue-runtime/src/lib.rs:507`, `crates/retinue-runtime/src/probe_cache.rs:157-166`
- **How it fails:** `probe_shell` keeps only the *first* 64 KiB (dropping `END_MARKER` at the tail on verbose profiles), runs `from_utf8_lossy` per 8 KiB chunk (corrupting split multi-byte paths), and kills only the shell PID without a process group (orphaning grandchildren). `account.rs:254` returns `None` on any non-JSON stdout banner instead of `continue`. `lib.rs:507` hardcodes `"host_windows_local"` on Linux. `probe_cache.rs:163` writes to a fixed `.json.tmp` path that races under concurrent saves.

---

## 5. Desktop Shell (`apps/desktop/src-tauri`) Bugs

### B-37. Daemon supervisor permanently stops retrying after a single failed `start_daemon`
- **Severity:** Critical | **Certainty:** confirmed by reading
- **Location:** `apps/desktop/src-tauri/src/lib.rs:938-949, 1143-1175, 1219-1231`
- **How it fails:** When the daemon exits, `slot.take()` (`1152`) sets `state.daemon = None`. If `start_daemon` (`1219`) returns `Err`, the next loop iteration sees `slot == None`, enters `if exited.is_none()` (`1158`), sees `live == false` (`1159-1163`), and executes `continue` (`1174`) every 500 ms forever. The app stays permanently stuck in `"restarting"`, never retries, never reaches `"gave_up"`, and blocks `ensure_daemon`.

### B-38. Daemon bootstrap stderr pipe deadlock
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `apps/desktop/src-tauri/src/lib.rs:558, 600, 631-670`
- **How it fails:** `retinued` is spawned with `.stderr(Stdio::piped())` (`558`), but the stderr drainer thread is not started until line `668` — *after* `await_bootstrap` (up to 120 s). If `retinued` prints >4 KiB to stderr during startup or DB migration before `retinued.ready`, the daemon blocks on stderr write until killed at the 120 s timeout.

### B-39. `dictation_cancel` still transcribes & uploads to ChatGPT; `dictation_start` sticks in `"starting"` on spawn failure
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `apps/desktop/src-tauri/src/speech.rs:357-393, 531-557, 698-710, 801-820`
- **How it fails:** `dictation_cancel` (`801-820`) sends `WorkerCommand::Stop` (identical to `dictation_stop`), so cancelling still runs local ONNX decode or uploads the full audio recording to ChatGPT (`698-710`) and emits `"final"`. If `spawn_worker` fails (`389`), `dictation_start` omits `lifecycle.cancel_start()`, leaving dictation stuck in `"starting"`. `fallback_to_local` (`531-557`) returns `true` even when zero transcript events are produced.

### B-40. Synchronous file dialogs and dictation teardown `join()` freeze the Tauri main thread
- **Severity:** Medium-High | **Certainty:** confirmed by reading
- **Location:** `apps/desktop/src-tauri/src/lib.rs:1440-1569, 1793-1808, 1837-1869`; `apps/desktop/src-tauri/src/speech.rs:245-253, 319, 388, 426, 430`
- **How it fails:** Six sync Tauri commands (`select_markdown_export_path`, `select_blob_export_path`, `select_blob_import_path`, `select_backup_export_path`, `select_backup_import_path`, `select_diagnostics_export_path`) call `blocking_save_file()`/`blocking_pick_file()` directly on the main thread, and `async fn save_generated_image` (`1847`) blocks a Tokio worker. Sync commands `dictation_start`/`dictation_release` call `join.join()`, freezing the UI thread while ONNX decode or a 65 s cloud upload completes.

### B-41. `event_loop` cursor regression, `replay.gap` reconnect spin, `updates.rs` race/Linux waste, `harness_updates.rs` orphan grandchildren
- **Severity:** Medium | **Certainty:** confirmed by reading
- **Location:** `apps/desktop/src-tauri/src/lib.rs:820-824, 1274-1279, 1326-1340`; `apps/desktop/src-tauri/src/updates.rs:677-686, 729, 790, 804-827, 840-842, 863`; `apps/desktop/src-tauri/src/harness_updates.rs:94, 151-152, 190-191`
- **How it fails:**
  1. `daemon_rpc` on `app.snapshot` stores `event_cursor` unconditionally (`822`) instead of `fetch_max`, letting a slow snapshot regress the cursor; on `replay.gap`, `event_loop` spins every 900 ms with the same stale cursor.
  2. `updates.rs` forgets `service.set_available(None)` on channel switch (`677-686`), lacks a mutex between the 4 h check, `updates_check`, and `updates_install`, and downloads updates into RAM on `.deb`/`.rpm` Linux installs before refusing install (`840-842`).
  3. `harness_updates.rs` spawns CLI updaters without `ProcessTree::attach`, orphaning installer grandchildren on the 300 s timeout.

---

## 6. Frontend (`apps/desktop/src`) Bugs

### B-42. Duplicate ESM imports break `vite.web.config.ts` and are invisible to `tsc`
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `apps/desktop/vite.web.config.ts:6-9`, `apps/desktop/tsconfig.json:20`
- **How it fails:** `writeFileSync` and `join` are imported twice (`lines 6-7` and `8-9`), a duplicate-identifier syntax error in strict ESM/TS. `vite.web.config.ts` is missing from `tsconfig.json:20`, so `npm run typecheck` never checks it.

### B-43. `replay.gap` discards the resynced snapshot in Retinue Web and Remote PWA
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `apps/desktop/src/web/webTransport.ts:108`, `apps/desktop/src/web/webTauri.ts:34-42, 56, 77`, `apps/desktop/src/remote/remoteTauri.ts:44-51, 54`
- **How it fails:** `webTransport.ts:108` intercepts `replay.gap` and invokes `onResync()` without forwarding the event to `onEvent` (so `App.tsx:1337` never reloads). `webTauri.ts:34-42` fetches `app.snapshot`, advances `cursor`, notifies an unexported empty `resyncHandlers` `Set` (`line 56`), and discards the fetched snapshot. `remoteTauri.ts:44-51` does the same, permanently dropping missed gap events from the UI.

### B-44. `Ctrl+V` unconditionally reads the native image clipboard on every paste, racing with text paste
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `apps/desktop/src/ui/App.tsx:3510, 2464-2504`
- **How it fails:** `onKeyDownCapture` (`3510`) fires `pasteNativeComposerImage()` on every `Ctrl+V` (calling `clipboard_image` IPC and setting `clipboardReadPending = true`), while `onPaste` (`2501`) returns early for `text/plain` without bumping `clipboardReadGeneration`. Copying rich content with both text and image (browsers, Office, chat apps) pastes the text **and** attaches a PNG image; plain-text paste briefly disables Send and flashes `"Preparing pasted image…"`.

### B-45. `mergeHydratedSession` clobbers live streaming deltas and ignores updated session metadata
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `apps/desktop/src/ui/App.tsx:3938-3960` (callers at `686-692, 1076-1078, 2064-2070, 2784, 3254, 3546, 3549`)
- **How it fails:** When an in-flight `session.get` resolves after live `message.delta`/`tool.changed`/`session.plan` events arrived, lines `3947-3950` overwrite `messages`/`turns`/`tools`/`files` with the older response. Conversely, lines `3945-3946` spread `{ ...fullSession, ...existing }`, so `onSessionUpdated` / `upsertSession` updates to `title`, `state`, `projectId`, or `limitAutoResume` are clobbered by stale `existing` values.

### B-46. Remote PWA freezes non-newest conversations after first load, snaps back on "Earlier messages", and leaks event listeners
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `apps/desktop/src/remote/RemoteApp.tsx:196-204, 261-268, 484-492`
- **How it fails:**
  1. Line `264` short-circuits `if (... || loaded[listed.id]) return` permanently once a non-newest conversation is fetched; future `refresh()` calls never re-fetch `session.get`, so new replies never appear on phone until page reload.
  2. Line `492` scrolls to the bottom whenever `messages.length` changes; clicking "Earlier messages" (`484`) prepends history and immediately jumps back to the bottom.
  3. Lines `196-204` lack a `cancelled` guard on `listenForDaemonEvents`, leaking listeners permanently if unmounted before the promise resolves (e.g., React StrictMode).
  4. Lines `489-490` deduplicate optimistic sends by `content.trim()` across the entire conversation history, immediately hiding repeated short messages like `"yes"` or `"ok"`.

### B-47. `terminalHub.ts` permanently wedges a terminal on detach-during-gap; `TerminalDock` leaks auto-spawn guard and mutates state impurely
- **Severity:** High (`terminalHub`), Medium (`TerminalDock`) | **Certainty:** confirmed by reading
- **Location:** `apps/desktop/src/ui/terminalHub.ts:78-107`; `apps/desktop/src/ui/TerminalDock.tsx:69-78, 98, 100-116, 160-169`
- **How it fails:** In `terminalHub.ts:83`, if a sink detaches while `terminalState(id)` is in flight, `repaint` returns early without `resyncing.delete(id)`, wedging that terminal in buffering mode forever; `startTerminalHub()` caches a resolved promise even on registration failure. In `TerminalDock.tsx:72`, mount runs while `sessionId === null` (adopting all sessions' terminals) with no `cancelled` guard; `!watchRequest` (`98`) stays false forever after watching one live tool; `closeToolTab`/`closeTab` (`103, 113`) call `setState` inside another `setState` updater.

### B-48. `useTasks.ts` side-effect in React 19 state updater triggers redundant `task.list` on every event; `subbots.ts` `null === null` event storm
- **Severity:** High | **Certainty:** confirmed by reading
- **Location:** `apps/desktop/src/ui/useTasks.ts:51-54`; `apps/desktop/src/ui/subbots.ts:85-100`
- **How it fails:** `useTasks.ts:51-54` sets `known = true` inside `setTasks(updater)` and checks `if (!known)` synchronously afterward; under React 19 batching, `known` is always `false`, firing a full `task.list` RPC on every task event. `subbots.ts:97` tests `payload.sessionId === sessionId`, matching `null === null` whenever `useSubbots({ agentId })` is mounted (reloading every bot's `SubbotCount` in `Companion.tsx:905`), and `reload()` has no stale-response guard.

### B-49. `chat.showThinking` never hydrates on startup; Send button stays disabled for local-file-only sends; `approvePlan` sends even when Plan Mode fails to disable
- **Severity:** High (`showThinking`, `localFile`), Medium (`approvePlan`) | **Certainty:** confirmed by reading
- **Location:** `apps/desktop/src/ui/App.tsx:276, 279, 618` (`showThinking`); `App.tsx:2310-2313, 3553` (`localFile`); `App.tsx:2060-2077` (`approvePlan`)
- **How it fails:** `App.tsx:618` omits `SHOW_THINKING_SETTING` from the startup hydration list, resetting `showThinking` to `false` on every restart. `App.tsx:3553` omits `!localFile` from the Send button's `disabled` check even though `sendPrompt` (`2310`) supports local-file-only sends. `setPlanMode(false)` (`2068`) swallows errors, so `approvePlan` (`2076`) sends the approval prompt while Plan Mode is still active.

### B-50. Startup `fetchSnapshot` race, double-Enter false error on draft send, and startup RPCs dropped before `connected`
- **Severity:** High (`fetchSnapshot` race), Medium (rest) | **Certainty:** confirmed by reading
- **Location:** `apps/desktop/src/ui/App.tsx:634-646, 1139-1147, 1431-1478, 1999-2016, 2319-2329`; `apps/desktop/src/ui/CliUpdatesNotice.tsx:69-82, 106`; `apps/desktop/src/ui/queueOverview.ts:32-45`
- **How it fails:**
  1. Launch-screen effect (`1139-1147`) and `connect` effect (`1431-1478`) both call `fetchSnapshot()` concurrently; if the launch-screen fetch resolves second, it overwrites the replayed snapshot. `connect` also lacks a `mounted` check after `startDaemonEventStream()` (`1455`) and leaks its 40 ms retry timer (`1436`).
  2. Rapid double-Enter on a draft hits `ensuringConversation.current.has(agent.id)` (`2000`) and displays `"Could not start the conversation. Try again."` (`2327`) even as the first send succeeds.
  3. `notifications.enabled` (`634`), `runtime.updates.list` (`CliUpdatesNotice.tsx:69`), and `session.queue.overview` (`queueOverview.ts:32`) fire before `connection === 'connected'`, swallow errors, and never retry once connected. `CliUpdatesNotice.tsx:106` can leave `running === true` stuck when `reply?.joined` returns early.

### B-51. Seven invalid `border-radius: var(--corner));` CSS declarations; sticky error & cross-file comment leak in `ChangesView`/`DiffBody`; timer/memory leaks
- **Severity:** Medium | **Certainty:** confirmed by reading
- **Location:**
  - `apps/desktop/src/ui/themes/haze-polish.css:36-40, 50` and `apps/desktop/src/ui/retinueUi.css:20`: Extra `)` causes browsers to drop all 7 `border-radius` declarations.
  - `apps/desktop/src/ui/ChangesView.tsx:86-98, 159`, `apps/desktop/src/ui/DiffBody.tsx:69`: Never clears `failure` on successful reload; `<DiffBody>` has no `key={diff.path}` and never resets `drafting` on file switch.
  - `apps/desktop/src/types.ts:740-741`: `snapshot.usage` grows without bound; `permission.requested` appends without deduplicating by `id`.
  - `apps/desktop/src/ui/draftStore.ts:162, 236-239`: Switching conversations while textarea stays focused leaves the previous `composerKey` stuck in `focused`, blocking cross-window draft sync.
  - `apps/desktop/src/ui/App.tsx:1345, 1364-1365, 1395-1403, 1591, 2727`; `Companion.tsx:420, 676, 681`; `Collapse.tsx:18-19`; `SettingsSheet.tsx:317-320, 352-355, 594-601`; `machines.ts:162, 210-224`: Uncleaned timers (`gapRefresh`, `compactPress`, dictation hide, `refreshQuota`, `flashGroup`, nested `rAF`), missing cleanup guards, unbounded `seen` Map, and `refreshing` in reconnect interval deps.
  - `apps/desktop/src/ui/catalogCache.ts:157-158`: Non-empty `options.revalidate` forces a network fetch (`force: true`) on mount even when the cache entry is fresh.
