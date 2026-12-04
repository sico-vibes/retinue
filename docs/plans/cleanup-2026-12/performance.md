# Performance Audit and Hot Paths (2026-12-03)

Scope: daemon (`crates/retinue-daemon`, `crates/retinue-storage`, `crates/retinue-runtime`, `crates/retinue-process`, adapters, `retinue-speech`, `tools/retinue-hook`), Tauri shell (`apps/desktop/src-tauri`), and React window (`apps/desktop/src`, desktop/web/remote production bundles).

Baseline numbers on this checkout (measured read-only from `perf-budgets.json` and built `apps/desktop/dist*`):
- `perf-budgets.json` baseline (200 conversations, 2,000 messages, debug build): cold start median `567 ms` (cold cache `1,933 ms`), `app.snapshot` full `1,060,106 B`, lazy `452,586 B` (`42.7%`); 1,000-message conversation mount in `happy-dom`: `4.5–14.6 s` (median `8.0 s`, rising run-to-run).
- Production desktop bundle (`apps/desktop/dist/assets/`, built 2026-11-30): initial JS `index-DJR6i2nX.js` = **2,023.9 KB** (~2.02 MB), initial CSS `index-2IqxYBgb.css` = **626.3 KB**, lazy lucide full icon set `index-D3LIptwe.js` = **573.1 KB**, lazy `Lanyard` (Three.js) = **522.0 KB**, `SettingsSheet` = **265.4 KB**, `TerminalView` (xterm) = **330.8 KB**, `OpenUiBlock` = **181.8 KB**, `pdf.worker.min` = **1,384.4 KB** + `pdf` = **400.4 KB**.
- Retinue Web bundle (`apps/desktop/dist-web/assets/`, built 2026-11-28): `index-CEXwKT9L.js` = **2,552.7 KB**, CSS = **648.2 KB**.
- Remote PWA bundle (`apps/desktop/dist-remote/assets/`, built 2026-12-01): `remote-DDQ-MHa2.js` = **377.6 KB**, `OpenUiBlock` = **194.9 KB**, CSS = **114.8 KB**.

---

## 1. Daemon Hot Paths

### P-01. Systemic `session_detail()` over-fetching where `session_brief()` / `session_exists()` suffices
- **Where:**
  - `crates/retinue-daemon/src/prompting.rs:377, 411, 476, 492` (4 full `session_detail` reads on a single prompt send; line `492` duplicates `476` while holding the global `st.active_turns` mutex!)
  - `crates/retinue-daemon/src/automations.rs:460`, `crates/retinue-daemon/src/tasks.rs:662, 696, 712`, `crates/retinue-daemon/src/proposals.rs:242, 272, 318, 938, 960` (every turn start, turn end, and permission event loads the entire conversation transcript/tools/files just to read `link.kind` or `link.worktree`)
  - `crates/retinue-daemon/src/team.rs:786` (every MCP tool list/call), `browser.rs:375` (every browser tool call), `computer.rs:1152, 1233` (every cloud-computer tool call), `external.rs:653` (loads full detail for `doing_now` despite `Storage::running_tool_title` already existing at `retinue-storage/src/phase8.rs:101`), `exec_rules.rs:289, 387, 630`, `handoff.rs:1105` (immediately after `session_brief` at `1092`), `delegations.rs:270, 431, 446, 736, 934, 982, 997`, `router.rs:89, 96, 361, 450`, `sessions.rs:40, 877`, `terminal.rs:432, 630`.
- **Evidence:** `session_detail` queries `sessions`, `turns`, `messages`, `tool_calls`, `file_changes`, and `turn.error` events and deserializes all JSON payloads. On long conversations (100+ messages/tools), each call takes tens of milliseconds on `detail_conn` and allocates megabytes of `serde_json::Value`.
- **Expected gain:** Replacing these metadata-only reads with `session_brief`, `session_exists`, or `running_tool_title` eliminates ~20–80 ms per prompt send, turn end, and MCP tool call on long conversations, and removes the redundant `session_detail` from under `st.active_turns`.

### P-02. Uncoalesced `ThinkingDelta` (2 `synchronous=FULL` SQLite commits per thinking token)
- **Where:** `crates/retinue-daemon/src/turn_events.rs:891-905` (compare `AssistantDelta` coalescing at `turn_events.rs:437-455` and `crates/retinue-daemon/src/coalesce.rs`)
- **Evidence:** `AssistantDelta` was coalesced on 21 Nov 2026 (40 ms / 8 KiB) because per-token commits saturated SQLite. `ThinkingDelta` bypasses `DeltaBuffer` entirely: every token runs `st.db.append_typed_message_delta(...)` (1 `synchronous=FULL` write) plus `st.emit("message.delta", ...)` (a 2nd `synchronous=FULL` write to `app_events` + broadcast). Reasoning models (Claude extended thinking, Codex high reasoning, DeepSeek) emit 50–100 thinking chunks/sec = 100–200 WAL fsyncs/sec on the single writer mutex `self.conn`.
- **Expected gain:** Routing `ThinkingDelta` through a role-aware `DeltaBuffer` (40 ms / 8 KiB) cuts thinking-phase SQLite writes and WebSocket frames by **10–30×**.

### P-03. Idle 100 ms polling and per-token lock/SQLite thrashing in `forward_events_with_timeouts`
- **Where:** `crates/retinue-daemon/src/turn_events.rs:251-255, 363-408`
- **Evidence:**
  - When an open/warmed session is idle (`active_turn.is_none()`), line `363` times out `rx.recv()` every **100 ms** and loops back to line `251`, executing `st.db.session_state(&sid)` + `st.active_turns.lock().await` **10 times per second per idle session** (e.g. 100 SQLite reads/sec for 10 warm sessions doing nothing).
  - On every single incoming `AssistantDelta` token (even before coalescing), the loop runs 2 SQLite SELECTs (`session_state` at `251`, `session_exists` at `372`) and 6+ async mutex locks (`active_turns` 3×, `session_gates`, `gate`, `deleted_sessions`, `sessions`).
- **Expected gain:** Waiting without a 100 ms poll when idle (using a `Notify` or only checking timeouts when a turn is active) drops idle daemon DB traffic to **0 reads/sec**. Caching `session_waiting` / alive state in memory cuts per-token streaming overhead by **>70%**.

### P-04. Storage writer-lock contention, discarded `tools_json` blobs, and unindexed maintenance scans
- **Where:**
  - `crates/retinue-storage/src/connectors.rs:42, 47, 71-82`: `CONNECTOR_SQL` selects `tools_json` (hundreds of KB of JSON schemas) and immediately drops it (`_tools`) on every `connector_list`/`connector_get`, including every turn's prompt instruction build.
  - Submodules `web_sessions.rs:54` (every Retinue Web request), `connectors.rs:72, 127`, `secret_refs.rs:27`, `phase1b.rs:185-230`, `wave2.rs:51, 62`, `maintenance.rs:136, 306` all acquire `self.conn` (the global writer mutex) instead of `self.read_in(&self.read_conn, ...)`.
  - `crates/retinue-storage/src/maintenance.rs:135-146, 179-224, 254-269`: `slim_candidates` runs 3 full-table `json_valid`/`json_extract` scans under `self.conn` every 6 h even when `stage == 3` (done); `slim_storage_batch` executes up to 200 individual autocommit `UPDATE`s outside a transaction; `trim_events_batch` scans all of `app_events` under `self.conn` every 6 h (no index on `timestamp`).
  - `crates/retinue-storage/src/lib.rs:3087`: `push_event` uses `conn.execute(...)` (re-preparing SQL per event) instead of `prepare_cached`.
  - `crates/retinue-storage/src/phase4_sessions.rs:106, 125, 145` loads *all* projects to update one project; `phase5.rs:73-86` (`account_list`) runs N+1 unindexed `SELECT count(*) FROM agents WHERE account_id=?1`; `vault.rs:224-225` `WHERE (?1 IS NULL OR item_id=?1)` prevents SQLite from seeking `idx_vault_activity_item`; `proposals.rs:1017-1043` runs N+1 `proposal_get` loops.
- **Expected gain:** Moving read-only submodule queries to `read_conn`, dropping `tools_json` from `CONNECTOR_SQL`, wrapping `slim_storage_batch` in one transaction, skipping `slim_candidates` at `stage == 3`, and adding a `timestamp` index on `app_events` (or binary-searching by `sequence` since `sequence` is monotonic with `timestamp`!) eliminates periodic multi-second writer stalls and lowers p99 RPC latency under load.

### P-05. Daemon startup & pre-ready latency
- **Where:**
  - `crates/retinue-daemon/src/main.rs:952` + `team.rs:103-106, 127-138`: `Team::mint_endpoints` runs **before the ready line**, loading every session from SQLite and synchronously writing one JSON file per non-archived session, and populating `grants` so every `mcp.*` request scans all historical sessions in O(N) under a `StdMutex`.
  - `crates/retinue-storage/src/lib.rs:2803-2852`: Every boot runs 25+ `ensure_*_schema` functions (`CREATE TABLE/INDEX IF NOT EXISTS`, `PRAGMA table_info`) sequentially across 6 separate locks on `storage.conn`, even when the DB is already at current schema version.
  - `crates/retinue-daemon/src/catalog.rs:511-520`: `warm_runtimes` warms launch providers sequentially instead of concurrently (unlike `prewarm_all` at `467-478`), summing provider probe times (~10–15 s instead of ~5 s).
  - `crates/retinue-daemon/src/exec_rules.rs:81-144` + `sessions.rs:922-1093`: `approval_mode_for_session` invokes full `exec_options_for_session` (which calls `team::attach`, reading `.retinue.json`, compiling full prompt instructions, and writing endpoint files to disk); `update_session_model` calls it up to 4 times per RPC.
  - `crates/retinue-daemon/src/upkeep.rs:83, 95, 108, 142, 167`, `web/server.rs:453`, `remote/web.rs:1262`, `terminal.rs:429-549`, `owner_computer.rs:504-509`, `project_clone.rs:197-204, 334-344`: Blocking synchronous disk/DB/subprocess I/O on Tokio async worker threads (especially `pre_cleanup_backup` copying multi-hundred-MB SQLite DBs on an async task).
- **Expected gain:** Lazy endpoint minting on session activation removes N synchronous disk writes from cold start and shrinks `grants` to active sessions only. Gating steady-state `ensure_*_schema` behind a single schema stamp trims `Storage::open`. Concurrent `warm_runtimes` cuts cold catalog readiness by ~50–65%. Splitting lightweight `approval_mode_for_session` from `team::attach` removes redundant disk writes during model/permission updates.

### P-06. Event fan-out serialization & workspace-wide `serde_json/arbitrary_precision`
- **Where:**
  - `crates/retinue-adapter-acp/Cargo.toml:13`: Enables `serde_json` feature `"arbitrary_precision"` workspace-wide via Cargo feature unification, forcing **every `serde_json::Number` across the daemon, adapters, and desktop shell** to heap-allocate a `String`, even though `acp/src/exec.rs:361` parses raw lines directly.
  - `crates/retinue-daemon/src/web/server.rs:373, 388, 395`: Double-serializes every live event and terminal frame (`serde_json::to_value` → `.to_string()`) instead of `serde_json::to_string(&event)`.
  - `crates/retinue-daemon/src/remote/web.rs:1089`: Converts `EventEnvelope` to `Value` and redacts independently per connected remote client per event.
- **Expected gain:** Removing `serde_json/arbitrary_precision` reduces heap allocations on every JSON RPC, SQLite DTO, and streamed event across the entire Rust workspace. Direct serialization in `web/server.rs` halves per-frame serialization CPU for Retinue Web and daemon terminals.

### P-07. Adapter, Process, Runtime, Speech, Hook & Tauri Shell Hot Paths
- **Desktop `setup()` cold launch (`apps/desktop/src-tauri/src/lib.rs:3925, 4070-4123`):** Polls with `50 ms` sleep up to 5 s, issues `settings.get` twice (`4070` and `4088`), calls `block_on(session.list)` inside `build_tray` (`3925`), and eagerly spawns two hidden WebView2 instances (`make_companion` + `make_dictation`, `4116-4119`).
  - *Expected gain:* Lazy hidden WebView2 creation + async/deduped init saves **~100–150 MB idle RAM** and **hundreds of ms to >1 s** on cold window paint.
- **Claude first-turn double spawn + 9–12 `icacls.exe` spawns (`crates/retinue-adapter-claude/src/lib.rs:54-97, 814-825, 1140, 1213, 1300-1303`):** `preflight_exec_options` spawns 3 blocking `icacls.exe` processes; `new_session` strips `instructions` and spawns Claude #1 (+3 `icacls.exe`); first `prompt()` kills Claude #1 and spawns Claude #2 (+6 `icacls.exe`).
  - *Expected gain:* Passing instructions on initial spawn and using Win32 `SetNamedSecurityInfoW`/`CreateFileW` DACLs cuts first-prompt latency on Windows by **~1–2 s**.
- **System-wide `CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)` on every Windows child spawn (`crates/retinue-process/src/lib.rs:262-297`):** Enumerates every thread in Windows on every CLI probe, adapter spawn, and hook.
  - *Expected gain:* Using Win32 `CreateProcessW` directly (`PROCESS_INFORMATION.hThread`) removes the system-wide snapshot from every child spawn.
- **Sequential CLI probes in `retinue-runtime` (`crates/retinue-runtime/src/lib.rs:544-596`, `shell.rs:117-178`):** Runs `--version`, `--help`, `auth_status`, and `account::read` sequentially (even running `codex login status` alongside `codex app-server` `account/read`).
  - *Expected gain:* Parallel probes + skipping redundant `codex login status` cuts runtime discovery latency by **40–60%**.
- **ACP catalog sequential N-model walk with 60 s TTL (`crates/retinue-adapter-acp/src/catalog.rs:28, 48, 195-222`):** Walks up to 115 models sequentially (`session/set_config_option`) up to 20 s and expires every 60 s.
  - *Expected gain:* Caching per binary version / longer TTL and querying per-model options on demand eliminates repeated multi-second stalls.
- **`retinue-speech` real-time callback allocations & 96 MB cloud peak (`capture.rs:61`, `resample.rs:10, 28`, `utterance.rs:117`, `cloud.rs:777, 804, 931`, `src-tauri/src/speech.rs:635-636, 701`):** 3 `Vec<f32>` allocations per 10–20 ms audio frame, 1.28 MB buffer clone every 1.2 s for offline partials, and 4 copies (~96 MB peak) on 10-minute cloud uploads.
  - *Expected gain:* Pre-allocated ring/scratch buffers eliminate real-time audio callback allocations and cut cloud upload peak RAM by **~75%**.
- **`tools/retinue-hook` multi-threaded Tokio runtime (`tools/retinue-hook/src/main.rs:8`, `Cargo.toml:12`):** Starts an N-thread Tokio runtime for a single 1 ms loopback HTTP POST per Claude tool call.
  - *Expected gain:* Plain `std::net::TcpStream` removes thread-pool startup on every hook invocation and shrinks the sidecar binary.
- **`updates.rs` double-fetches `latest.json` (`apps/desktop/src-tauri/src/updates.rs:429-473`, `harness_updates.rs:100`):** Constructs a fresh `reqwest::Client` per check and downloads `latest.json` twice.

---

## 2. Frontend / Window Hot Paths

### P-08. Monolithic `App.tsx` (4,026 lines) + `applyEvent` O(S + M) churn on every token and unhandled event
- **Where:** `apps/desktop/src/ui/App.tsx` (~90+ `useState`, ~45+ `useEffect`/`useLayoutEffect`, 7 `useMemo`, 10 `useCallback`, 40+ `useRef`), `apps/desktop/src/types.ts:490-751`
- **Evidence:**
  - `types.ts:630`: Every unhandled daemon event (`machine.*`, `subbot.changed`, `delegation.updated`, `task.changed`, `outside.*`, etc.) returns `{ ...snapshot, sequence }`, forcing a full re-render of the 4,026-line `App` tree.
  - `types.ts:634-671`: Every `message.delta` (30–60/sec during streaming) clones the full `sessions` array (120+ sessions), clones the full `messages` array (`638`), and linearly scans `messages.findIndex` from index 0 (`643, 653`) instead of checking the tail.
  - `App.tsx:435` (`useClock(10_000)`) re-renders all of `App` every 10 s (and `Companion.tsx:162` runs a second `useClock(10_000)` simultaneously).
  - `App.tsx:1797-1801` and `1804-1848`: Two preview `useEffect` hooks have **no dependency array**, running after every render of `App` even in production.
  - `App.tsx:3150-3175`: `quickSwitcherItems` rebuilds the entire bot/session/project search index on **every render of `App`**, even when `quickSwitcherOpen === false`.
  - `App.tsx:3327-3352, 3374, 3445`: Inline object literals (`actions={{...}}`) and JSX (`avatar={<BlobCanvas ... />}`) are recreated on every render.
- **Expected gain:** Keeping `sequence` in a ref so unhandled events return `snapshot` unchanged, tail-scanning in `applyEvent`, gating `quickSwitcherItems` on `quickSwitcherOpen`, fixing the dependency-less preview effects, and isolating `useClock` + composer state into child components cuts streaming render CPU and GC pressure dramatically (also cutting `perf.mounted.test.tsx`'s 8 s median render time).

### P-09. React Compiler silently disabled on 9 hot components containing `try ... finally`
- **Where:** `apps/desktop/vite.react.ts:3-11`, `App.tsx:198-205` (documents the workaround `withFinally`) vs `Companion.tsx:478, 516`, `SettingsSheet.tsx:316, 394, 414`, `ChangesView.tsx:127, 143, 150`, `TerminalDock.tsx:94`, `TasksView.tsx:66, 86, 155`, `useTasks.ts:35`, `delegations.ts:97`, `RemoteApp.tsx:363, 392, 485, 546`.
- **Evidence:** `babel-plugin-react-compiler` skips memoizing any component/hook containing a `finally` block. All 9 components/hooks above quietly opt out of React Compiler.
- **Expected gain:** Extracting `withFinally` to a shared helper and replacing `try ... finally` in those 9 files restores automatic React Compiler memoization across the companion, settings, diff review, tasks, terminal dock, and remote PWA with minimal code churn.

### P-10. `SafeMarkdown.tsx` O(N²) re-parsing during streaming
- **Where:** `apps/desktop/src/ui/SafeMarkdown.tsx:221-248`, `apps/desktop/src/ui/App.tsx:3445, 4002-4004`
- **Evidence:** `SafeMarkdown` runs `parseMarkdownBlocks(text)` (`233`) and `tokenizeInlineMarkdown(value)` (`222`) directly during render with no `useMemo` or per-block memoization, while `SafeMessageText` (`App.tsx:4003`) passes a fresh inline `onOpenLink` arrow on every render. A long streaming assistant message re-parses the entire response on every delta chunk.
- **Expected gain:** Memoizing `parseMarkdownBlocks(text)`, memoizing completed blocks separately from the trailing active block, and stabilizing `onOpenLink` reduces streaming markdown CPU from O(N²) to O(1) per delta.

### P-11. Unvirtualized large lists & per-delta recomputation (`ConversationsPanel`, `DiffBody`, `TasksView`, `Companion`)
- **Where:**
  - `apps/desktop/src/ui/ConversationsPanel.tsx:105-130, 211-280`: Receives the cloned `sessions` array on every `message.delta`, recomputing `conversationTree`, `filterTree`, `conversationsByProject`, `attentionOrder`, `settleOrder`, and `shelfItems` (calling `Date.parse` inside `.sort()`!) on every streaming chunk, and renders all 120+ rows without virtualization.
  - `apps/desktop/src/ui/DiffBody.tsx:66-118`: Renders every diff line into the DOM without virtualization, runs `comments.filter(...)` per line (`77`) even when `comments` is empty, and embeds full line content in React keys (`108`).
  - `apps/desktop/src/ui/TasksView.tsx:40-46`: Timeline view fires N parallel `task.runs` RPCs for *all* assigned tasks whenever *any* single task updates.
  - `apps/desktop/src/ui/Companion.tsx:398-401, 729`: `useLayoutEffect(() => stampCompanionDragRegions(root))` has **no dependency array**, walking the DOM synchronously before every paint on every keystroke/event; `useSessionRepository` (`729`) polls `session.repository` every 8 s/60 s even while collapsed (`mode === 'petit'`).
  - `apps/desktop/src/ui/hazeSpotlight.ts:4-18`: Global `pointermove` → `rAF` → `getBoundingClientRect()` loop runs on every look (including Stone and dictation bubble), not only Haze.
- **Expected gain:** Memoizing conversation list derivations by session-list structure (ignoring streaming text deltas), pre-indexing diff comments in a `Map` + windowing large transcripts/diffs, gating `useSessionRepository` polling on expanded state, and scoping `hazeSpotlight` to Haze keeps scrolling and typing at 60 fps under `&busy` (120+ conversations, 1,000-message chats).

### P-12. Tauri IPC `daemon-event` listener fan-out (12–20+ duplicate native listeners)
- **Where:** `apps/desktop/src/tauri.ts:326-329, 551-569` + callers in `App.tsx:1319`, `delegations.ts:114`, `machines.ts:221`, `OwnerComputer.tsx:45`, `queueOverview.ts:40`, `SecretsPage.tsx:118`, `VaultPage.tsx:204`, `subbots.ts:94` (one per bot in `Companion.tsx:905` & `TeamSidebar.tsx:260`), `CliUpdatesNotice.tsx:73`, `terminalHub.ts:97-100` (4 listeners).
- **Evidence:** Unlike `webTauri.ts:54-91` and `remoteTauri.ts:72-104` (single multiplexed subscription in JS), `tauri.ts:328` registers a separate Tauri `listen('daemon-event', ...)` per caller, crossing IPC 12–20+ times for every streaming delta and terminal frame.
- **Expected gain:** Multiplexing through a single `Set` in `tauri.ts` cuts native-to-WebView2 event bridge overhead by **>90%**.

### P-13. Production bundle size (`index-DJR6i2nX.js` = 2.02 MB; `dist-web` = 2.55 MB) & Web/Remote non-lazy snapshot
- **Where & Concrete Measurements:**
  1. **Unreachable dead imports in `BlobCanvas.tsx:3-15, 100-365`:** `BlobCanvas` unconditionally returns `<ProfilePhotoMark ... />` at line `357`, making `HazeMark`, `BitbotCanvas`, `ClassicBlobCanvas`, and `PaintedBlob` (`358-364`) dead code — yet static imports still pull `BlobEngine` (1,008 lines, 39 KB), `vendor/robot-heads/index.js` (960 lines of 3D renderer), `PaintedBlob`, and `characters.ts` (**58 eager SVGs** via `import.meta.glob`) into Desktop, Web, AND Remote PWA (where the service worker precaches all 58 dead SVGs). Every mounted `BlobCanvas` also subscribes to `useThemeStyle()` (`line 353`) for an unused variable.
  2. **Eager release-notes glob in `WhatsNew.tsx:10` (`App.tsx:101`):** `import.meta.glob('../../../../docs/releases/*.md', { eager: true, query: '?raw' })` embeds all **72** markdown release files (~200 KB) directly into `index-DJR6i2nX.js`, even though `WhatsNewDialog` rarely opens.
  3. **Heavy settings/editor pages pulled back into main chunk via helper re-exports:**
     - `App.tsx:158` imports `VaultUseRequests` from `./VaultPage` → pulls 23.8 KB `VaultPage.tsx` into main bundle.
     - `App.tsx:60` imports `SecretRequests` from `./SecretsPage` → pulls `SecretsPage.tsx` into main bundle.
     - `App.tsx:80` imports `ConfirmDialog` from `./BlobPage` → pulls `BlobPage.tsx` (29.2 KB) + `BlobSettings.tsx` (37.9 KB) + `LookEditor` + `BotWizard` into main bundle.
  4. **Window-mode & secondary screens statically imported in main chunk:** `Companion.tsx` (76.1 KB, `App.tsx:174`), `DictationBubble.tsx` (`main.tsx:7`), `TasksView.tsx` (`App.tsx:19`), `TeamPage.tsx` (28.3 KB, `App.tsx:29`), `ChangesView.tsx` (`App.tsx:51`), `FirstRunOnboarding.tsx` (`App.tsx:122`), `DocumentPane.tsx` (`App.tsx:156`), `MachineConversation.tsx` (35.7 KB). Main window never renders `Companion`/`DictationBubble`, and Retinue Web never has either.
  5. **Non-lazy snapshot in Web & Remote:** `apps/desktop/src/web/webTauri.ts:45` and `apps/desktop/src/remote/remoteTauri.ts:63` call `rpc('app.snapshot')` **without** `{ lazy: true }` (unlike `tauri.ts:338`), transferring full conversation transcripts on initial page load (2.3× larger payload per `perf-budgets.json`).
  6. **Duplicate `settings.get` on startup (`App.tsx:615, 637, 1408, 3219`):** Four separate `settings.get` RPCs run at launch; `busySend.ts:45` calls `rpc('runtime.capabilities')` directly instead of using `catalogCache.ts`.
  7. **CSS size (`index-2IqxYBgb.css` = 626.3 KB):** `haze-zephium.css` (66.1 KB) re-overrides tokens already defined in `haze.css` (30.5 KB); dead legacy rules remain in `retinueUi.css`. (Note: look stylesheets must remain static imports in `main.tsx` per `invariants.md:51` and `themeBuild.test.ts`.)
- **Expected gain:** Removing unreachable imports from `BlobCanvas.tsx`, converting `WhatsNew.tsx` glob to lazy (or lazy-loading `WhatsNewDialog`), extracting `ConfirmDialog`/`SecretRequests`/`VaultUseRequests` into tiny standalone modules, and lazy-loading `Companion`, `DictationBubble`, `TasksView`, `TeamPage`, `ChangesView`, `BlobPage`, `FirstRunOnboarding`, and `DocumentPane` can cut initial desktop/web JS parse size by **~500–850 KB (~25–40%)** and eliminate 58 dead SVGs from the Remote PWA precache. Passing `{ lazy: true }` in `webTauri.ts` and `remoteTauri.ts` cuts initial Web/Remote snapshot transfer by **~55–60%**.

---

## 3. Build and Test Execution Hot Paths

### P-14. Rust daemon compile/link bottleneck (499 MB PDB, 92.5 MB test binary, 110 MB single CGU)
- **Where:** `crates/retinue-daemon/Cargo.toml:6-8` (bin-only), `crates/retinue-daemon/src/phase2a_tests.rs:8354-8471` (30 `include!()` files = 20,513 lines in one module), `machines_tests.rs:1979-1985` (3 more `include!()` files), `router.rs:13` (unboxed mega-Future requiring `RUST_MIN_STACK=33554432`).
- **Evidence:** Measured in `target/debug/deps/`: single daemon test binary = **92.51 MB**, PDB = **498.82 MB**, single `.rcgu.o` = **110.51 MB**; cold link takes ~20 minutes (`verification.md:79`). Meanwhile, `Cargo.toml:52` enables `tokio` `"full"` workspace-wide, and `crates/retinue-speech/Cargo.toml:21` omits `default-features = false` on `rustls`, compiling `aws-lc-rs` (heavy C/ASM) *alongside* `ring` AND `native-tls` (triple TLS stack!).
- **Expected gain:** Splitting `retinue-daemon` into `lib.rs` + `main.rs` + real test submodules (no textual `include!`), boxing heavy `router::dispatch()` arms, removing `aws-lc-rs` via `default-features = false` on `retinue-speech`'s `rustls`, and trimming `tokio` `"full"` cuts incremental Rust rebuild/link times substantially and removes the 32 MiB stack workaround.

### P-15. Vitest suite bottlenecks (85 duplicate `tauri` mocks, unmocked 1,544-icon lucide import, `<StrictMode><App />` mounts)
- **Where:** 264 Vitest files (133 `.mounted.test.tsx`, 15 mounting `<App />`, 85 mocking `../tauri`); `App.agent.mounted.test.tsx` (1,836 lines, 76 `it()` calls mounting `<StrictMode><App />`).
- **Evidence:** `SafeMarkdown.mounted.test.tsx:11-12` notes unmocked `lucide-react/dist/esm/icons/index.js` adds ~17 s of module transforms; none of the `App.*.mounted.test.tsx` files mock it globally. Full `<StrictMode><App />` doubles every mount/effect even where StrictMode isn't under test.
- **Expected gain:** Adding a global Vitest setup mock for `lucide-react/dist/esm/icons/index.js` (overridden only in `replyIcons` tests), sharing one `testTauriMock.ts`, and removing unnecessary `<StrictMode>` wrappers (keeping StrictMode in `App.lifecycle.mounted.test.tsx`) speeds up the UI suite noticeably and removes load-induced timeouts without weakening a single assertion.
