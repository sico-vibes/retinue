# Codebase Inventory (2026-12-03)

Measured read-only on tracked repository files (`git ls-files`) at `C:\Users\Sico Vibes\Desktop\DevCN\Retinue`. Items confined to Pi, Cursor, or Qwen removal are explicitly marked **(handled by Lane A)** per the 3 December 2026 `AGENTS.md` amendment.

---

## 1. Size by Area (Tracked Files)

Total tracked repository: **3,640 files**, **715,690 lines**, **125.3 MB** (`131,374,416 bytes`), including **1,687 code/config files** (**476,825 prod lines** + **75,230 test lines** across **359 test files**). Note: `crates/retinue-storage/src/lib.rs` also contains ~4,400 inline `#[cfg(test)]` lines inside a non-test-named file.

| Area | Files | Total Lines | Prod Code Lines | Test Files | Test File Lines | Size (MB) |
|---|---:|---:|---:|---:|---:|---:|
| `docs/qa-schema` | 314 | 141,221 | 141,221 | 0 | 0 | 3.51 |
| `crates/retinue-daemon` | 259 | 122,440 | 76,235 | 59 | 33,241 | 6.23 |
| `docs/library` (generated + content) | 677 | 108,668 | 29,567 | 0 | 0 | 14.31 |
| `apps/desktop/src/ui` | 669 | 82,767 | 55,552 | 220 | 27,029 | 5.30 |
| `apps/site` | 329 | 38,529 | 37,624 | 0 | 0 | 25.27 |
| `crates/retinue-adapter-codex` | 26 | 30,903 | 28,568 | 6 | 2,204 | 0.89 |
| `docs/history` | 246 | 28,616 | 0 | 0 | 0 | 7.79 |
| `crates/retinue-storage` | 27 | 19,934 | 19,711 | 1 | 223 | 1.25 |
| `(root/config)` | 107 | 16,509 | 4,752 | 2 | 84 | 3.01 |
| `apps/desktop/src-tauri` | 23 | 14,805 | 14,700 | 1 | 105 | 0.72 |
| `apps/desktop/src/remote` | 35 | 11,559 | 9,356 | 13 | 2,203 | 0.44 |
| `docs/research` | 49 | 11,316 | 0 | 0 | 0 | 1.66 |
| `apps/desktop/src/preview` | 45 | 10,812 | 9,860 | 9 | 952 | 0.81 |
| `apps/website` | 207 | 9,761 | 9,550 | 0 | 0 | 2.55 |
| `crates/retinue-adapter-acp` | 23 | 8,655 | 5,007 | 10 | 3,547 | 0.39 |
| `scripts` | 54 | 6,529 | 5,486 | 9 | 989 | 0.30 |
| `apps/desktop/src/blob` | 184 | 6,148 | 4,640 | 13 | 1,253 | 2.32 |
| `crates/retinue-adapter-claude` | 18 | 4,403 | 2,683 | 5 | 1,631 | 0.33 |
| `docs/reports` | 18 | 4,326 | 0 | 0 | 0 | 0.42 |
| `crates/retinue-speech` | 15 | 3,805 | 3,805 | 0 | 0 | 0.14 |
| `docs` (root, incl. `DOCUMENTATION.html`) | 4 | 3,750 | 1,794 | 0 | 0 | 38.69 |
| `apps/desktop/src` (root) | 15 | 3,367 | 2,640 | 4 | 727 | 0.17 |
| `crates/retinue-usage` | 3 | 3,297 | 3,297 | 0 | 0 | 0.12 |
| `crates/retinue-runtime` | 9 | 3,142 | 3,027 | 1 | 115 | 0.15 |
| `docs/releases` | 72 | 2,714 | 0 | 0 | 0 | 0.20 |
| `docs/remote` | 9 | 2,325 | 0 | 0 | 0 | 0.20 |
| `crates/retinue-adapter-pi` *(Lane A)* | 5 | 1,996 | 1,593 | 1 | 403 | 0.09 |
| `docs/operations` | 15 | 1,952 | 0 | 0 | 0 | 0.31 |
| `crates/retinue-agent-core` | 3 | 1,936 | 1,936 | 0 | 0 | 0.09 |
| `docs/evidence` | 27 | 1,504 | 0 | 0 | 0 | 0.91 |
| `docs/plans` | 9 | 1,220 | 0 | 0 | 0 | 0.11 |
| `evals` | 9 | 1,216 | 842 | 1 | 308 | 0.05 |
| `apps/desktop/src/vendor` | 3 | 1,053 | 1,031 | 0 | 0 | 0.05 |
| `docs/reference` | 6 | 692 | 0 | 0 | 0 | 0.12 |
| `apps/desktop/src/web` | 7 | 621 | 599 | 1 | 22 | 0.03 |
| `apps/desktop` (config/assets) | 55 | 552 | 522 | 0 | 0 | 4.61 |
| `docs/design` | 9 | 545 | 0 | 0 | 0 | 1.50 |
| `crates/retinue-process` | 5 | 461 | 360 | 1 | 101 | 0.02 |
| `docs/audits` | 3 | 367 | 0 | 0 | 0 | 0.06 |
| `apps/desktop/src/team` | 4 | 328 | 275 | 1 | 53 | 0.04 |
| `apps/desktop/src/transport` | 3 | 207 | 167 | 1 | 40 | 0.01 |
| `tools/retinue-hook` | 3 | 161 | 161 | 0 | 0 | 0.01 |
| `crates/retinue-protocol` | 2 | 147 | 147 | 0 | 0 | 0.00 |
| `crates/retinue-security` | 2 | 103 | 103 | 0 | 0 | 0.00 |
| `crates/retinue-adapter-opencode` *(dead)* | 2 | 14 | 14 | 0 | 0 | 0.00 |

---

## 2. Largest Files

### Largest Non-Test Source Files (`.rs`, `.ts`, `.tsx`, `.css`, excluding `apps/site` marketing site)

| Lines | Size | File | Notes |
|---:|---:|---|---|
| 13,542 | 955.1 KB | `crates/retinue-storage/src/lib.rs` | Monolith: 380 `pub fn`, 63 DDL statements, ~4,400 lines of inline tests; exceeds standard text-read caps |
| 4,778 | 203.2 KB | `apps/desktop/src-tauri/src/lib.rs` | Commands, tray, companion resize, daemon supervisor, bootstrap, event loop |
| 4,026 | 327.2 KB | `apps/desktop/src/ui/App.tsx` | Main shell, ~90+ `useState`, ~45+ `useEffect`, composer, transcript, dialogs |
| 3,402 | 281.3 KB | `apps/desktop/src/preview/fixtureBridge.ts` | Preview fixture daemon for all screens/RPCs |
| 2,401 | 169.9 KB | `crates/retinue-daemon/src/team.rs` | Team tools, prompts, delegation routing, endpoint minting |
| 2,321 | 118.5 KB | `crates/retinue-adapter-acp/src/lib.rs` | ACP adapter + duplicated process pool & `SessionEventSink` |
| 2,252 | 109.4 KB | `crates/retinue-adapter-codex/src/lib.rs` | Codex app-server adapter + duplicated process pool & `SessionEventSink` |
| 1,992 | 95.8 KB | `crates/retinue-daemon/src/import.rs` | Conversation import from Claude/Codex/OpenCode |
| 1,918 | 117.5 KB | `crates/retinue-adapter-claude/src/lib.rs` | Claude stream-json adapter + inline tests |
| 1,865 | 93.7 KB | `crates/retinue-daemon/src/computer.rs` | Harbor cloud computer integration |
| 1,844 | 95.5 KB | `crates/retinue-runtime/src/lib.rs` | Runtime discovery, probing, managed sources |
| 1,809 | 69.6 KB | `crates/retinue-speech/src/cloud.rs` | Cloud dictation client + tests |
| 1,771 | 83.1 KB | `crates/retinue-daemon/src/agent_install.rs` | Managed CLI installer/updater |
| 1,768 | 84.2 KB | `crates/retinue-daemon/src/skills.rs` | Shared skills pool & tools |
| 1,709 | 82.6 KB | `crates/retinue-agent-core/src/lib.rs` | Shared adapter trait, events, permission classifier |
| 1,479 | 53.9 KB | `apps/desktop/src/ui/reactbits/Lanyard.tsx` | Three.js/WebGL badge widget (lazy-loaded) |
| 1,408 | 94.1 KB | `crates/retinue-daemon/src/proposals.rs` | CEO proposals & Full access apply |
| 1,349 | 65.7 KB | `crates/retinue-daemon/src/browser.rs` | Cloud browser MCP tools |
| 1,330 | 82.8 KB | `crates/retinue-daemon/src/external.rs` | Retinue external MCP server |
| 1,316 | 55.0 KB | `crates/retinue-daemon/src/remote/mod.rs` | Remote state, abuse/rate limiting, device management |
| 1,299 | 55.0 KB | `crates/retinue-daemon/src/remote/web.rs` | Remote HTTP/WS gateway |
| 1,287 | 59.7 KB | `crates/retinue-daemon/src/main.rs` | Daemon entry, `AppState`, `main_rpc`, `ws_client`, startup |
| 1,286 | 55.5 KB | `crates/retinue-daemon/src/remote/policy.rs` | Remote tier/redaction engine |
| 1,226 | 55.5 KB | `crates/retinue-daemon/src/console.rs` | Headless CLI & console RPCs |
| 1,207 | 62.5 KB | `crates/retinue-daemon/src/secrets.rs` | Credential Manager / Secret Service / file secret store |
| 1,205 | 70.9 KB | `crates/retinue-daemon/src/sessions.rs` | Session lifecycle & model switching |
| 1,199 | 58.2 KB | `crates/retinue-daemon/src/handoff.rs` | Cross-machine conversation handoff |
| 1,170 | 38.3 KB | `apps/desktop/src-tauri/src/updates.rs` | Desktop auto-updater |
| 956 | 76.1 KB | `apps/desktop/src/ui/Companion.tsx` | Floating companion shell |
| 956 | 72.5 KB | `apps/desktop/src/ui/SettingsSheet.tsx` | Settings navigation & inline pages |
| 939 | 45.9 KB | `apps/desktop/src/types.ts` | Shared types + `applyEvent` state reducer |
| 719 | 72.5 KB | `apps/desktop/src/ui/shell.css` | Largest app CSS file |
| 531 | 66.1 KB | `apps/desktop/src/ui/themes/haze-zephium.css` | Overrides most of `haze.css` (337 lines) |

### Largest Test Files and Generated Artifacts

| Lines | Size | File | Notes |
|---:|---:|---|---|
| 9,118 | 603.0 KB | `crates/retinue-daemon/src/phase2a_tests.rs` | `include!()`s **30** other `*_tests.rs` files = **20,513 lines** in one module |
| 2,713 | 130.7 KB | `crates/retinue-daemon/src/remote/tests.rs` | Remote gateway integration suite |
| 1,986 | 101.4 KB | `crates/retinue-daemon/src/machines_tests.rs` | `include!()`s 3 more files (`handoff_tests`, `project_share_tests`, `machine_mcp_tests`) |
| 1,836 | 117.7 KB | `apps/desktop/src/ui/App.agent.mounted.test.tsx` | 84 tests mounting full `<StrictMode><App />` |
| 1,447 | 61.5 KB | `crates/retinue-adapter-acp/tests/acp_exec.rs` | ACP exec integration tests |
| 1,376 | 65.7 KB | `crates/retinue-adapter-codex/tests/app_server.rs` | Codex app-server integration tests |
| 1,262 | 72.1 KB | `crates/retinue-daemon/src/computer_tests.rs` | Included into `phase2a_tests.rs` |
| 1,035 | 65.1 KB | `crates/retinue-daemon/src/external_tests.rs` | External MCP tests |
| 1,794 | **39.3 MB** | `docs/DOCUMENTATION.html` | Single generated HTML embedding all 489 Markdown docs + base64 images |
| 27,866 | 838.8 KB | `docs/library/catalog.json` | Generated library index (records 32 unresolved links at `:27671-27864`) |

---

## 3. Slowest Test Files and Heaviest Crates to Build

### Measurement Method (Safe / Read-Only)
Four backend lanes were actively running 8 `cargo` / 9 `rustc` processes during this audit, so `cargo build`/`cargo test` was **not** invoked against the shared `target/`. Instead we safely measured:
1. **Vitest:** Ran a single-worker (`--maxWorkers=1`) timed run on 6 representative frontend test files (`apps/desktop`) with zero file modifications.
2. **Scripts suite:** Ran `npm run test:scripts` (`node --test "scripts/**/*.test.mjs"`, 64 tests, read-only).
3. **Rust compile/link footprint:** Read existing `target/debug/deps/` artifact sizes (read-only), counted lines/tests/`sleep()` calls per crate, and cross-referenced `references/verification.md` & `perf-budgets.json` measurements.

### Measured Slowest Frontend & Script Tests

| Test File | Tests | Measured Time | Notes |
|---|---:|---:|---|
| `apps/desktop/src/ui/perf.mounted.test.tsx` | 1 | **~60 s** (`perf-budgets.json`: 4.5–14.6 s median 8.0 s mount, ~1 min total) | Mounts 1,000-message conversation in `happy-dom` 3×; excluded from default `npm test` |
| `apps/desktop/src/ui/App.agent.mounted.test.tsx` | 84 | **40.9 s** (timed under load; cascaded 74 timeouts after 5 s limit hit) | Mounts `<StrictMode><App />` ~80×; runs 16–20 microtask ticks + 40 ms timer advance per step |
| `apps/desktop/src/ui/App.companion.mounted.test.tsx` | 14 | **22.7 s** (**1.62 s/test**) | Mounts full `<StrictMode><App />` in companion mode |
| `scripts/stage-daemon.test.mjs` | 3 | **16.5 s** (6.0 s + 5.6 s + 4.9 s) | Spawns Node CLI 3× copying dummy binaries |
| `scripts/make-update-manifest.test.mjs` | 9 | **18.2 s** (CLI tests: 11.0 s + 4.6 s + 2.5 s) | Spawns Node CLI subprocesses |
| `scripts/linux-release.test.mjs` | 4 | **8.1 s** (4.1 s + 2.3 s + 1.7 s) | Packs real tar.gz AppImage fixtures |
| `apps/desktop/src/ui/Phase3.mounted.test.tsx` | 33 | **7.7 s** (3 tests >1.0 s; real 1,100 ms `setTimeout`) | Diff/git review & clone/search mounted tests |
| `scripts/update-round-trip.test.mjs` | 6 | **7.1 s** (CLI test: 7.07 s) | Spawns Node CLI |
| `apps/desktop/src/ui/SessionExecutionControls.mounted.test.tsx` | 27 | **6.8 s** | Mounted model/thinking picker |
| `apps/desktop/src/ui/ComposerControls.mounted.test.tsx` | 21 | **5.6 s** (real 900 ms `setTimeout`) | Mounted composer controls |
| `apps/desktop/src/remote/remoteTiers.parity.test.ts` | 8 | **11 ms** | Pure unit baseline (1.4 ms/test) |

Across all 264 Vitest files (**1,751 `it()`/`test()` calls**): **133** are `.mounted.test.tsx`, **15** mount full `<App />`, and **85** hand-roll `vi.mock('../tauri', ...)`. In the 6-file sample above, Vitest spent **65.0 s** in `collect`, **45.2 s** in `environment` (`happy-dom`), and **24.3 s** in `transform` — largely because `lucide-react/dist/esm/icons/index.js` (1,544 icons, ~17 s transform) is mocked only in `SafeMarkdown.mounted.test.tsx:11-12` and not in a shared setup file.

### Heaviest Rust Crates to Build & Slowest Rust Tests

| Crate | `.rs` Lines | Tests (`#[test]` / `#[tokio::test]`) | `sleep()` in tests | Measured `target/debug/deps` Artifact | Why It Is Slow |
|---|---:|---:|---:|---|---|
| `crates/retinue-daemon` | 109,009 | 1,522 (386 / 1,136) | 72 | **92.51 MB** test `.exe`, **498.82 MB** `.pdb`, **110.51 MB** single `.rcgu.o` | Bin-only crate; `phase2a_tests.rs` `include!()`s 30 files (20,513 lines in 1 module); unboxed `router::dispatch()` mega-Future requires `RUST_MIN_STACK=33554432`; ~20 min cold link (`verification.md:79`) |
| `apps/desktop/src-tauri` | 8,416 | 90 (90 / 0) | 12 | **457.62 MB** `.rlib`, **175.86 MB** `.pdb` | Pulls Tauri 2 + `windows` 0.62 + `windows-sys` 0.61 + `reqwest` (`native-tls` + `blocking`) + `retinue-speech` (`aws-lc-rs` + `ring` + `sherpa-onnx-sys`) |
| `crates/retinue-storage` | 19,919 | 210 (210 / 0) | 0 | Bundled SQLite C compile + 13,542-line `lib.rs` | Single 955 KB `lib.rs` destroys incremental compilation |
| `crates/retinue-speech` | 3,770 | 72 (58 / 14) | 1 | `sherpa-onnx-sys` (1.1 GB prebuilt libs) + `aws-lc-rs` | `Cargo.toml:21` omits `default-features = false` on `rustls`, compiling `aws-lc-rs` C/ASM on top of `ring` |
| `crates/retinue-adapter-acp` | 8,360 | 108 (25 / 83) | 19 | Enables `serde_json/arbitrary_precision` globally | `Cargo.toml:13` forces workspace-wide `serde_json` rebuild/pessimization |
| `crates/retinue-adapter-codex` | 5,568 | 67 (23 / 44) | 5 | — | Heavy integration spawns (`tests/app_server.rs`, 1,376 lines) |
| `crates/retinue-adapter-claude` | 4,283 | 58 (18 / 40) | 13 | — | 5 manual `tokio::runtime::Runtime::new()` inside sync `#[test]` (`lib.rs:1470, 1598, 1607, 1681`) |

Slowest / flakiest individual Rust tests (hard wall-clock waits):
- `crates/retinue-daemon/src/phase1_tests.rs:513-545` (`stopping_a_turn_stops_its_setup_script`): spawns real `ping -n 6`/`sleep 5` AND unconditionally sleeps **6 s** at `:538`; flakes on `< 3 s` check at `:531`.
- `crates/retinue-daemon/src/machines_tests.rs:919-955` (`one_offline_machine_does_not_hold_up_another`): 1.5 s timeout + `>= 1.4 s` wait; flakes on `!all.is_finished()` under concurrency.
- `crates/retinue-daemon/src/follow_up_tests.rs:29, 39, 252, 258, 271`: real `ping -n 6`/`sleep 5` scripts + 300 ms + 1,200 ms + 400 ms sleeps.
- `crates/retinue-daemon/tests/console_cli.rs:49-65`: spawns the full `retinued` binary **6 times sequentially** with 100 ms polling.
- `crates/retinue-daemon/src/provider_install_tests.rs:70`: 800 ms artificial delay; `channels_tests.rs:12-15, 59`: global mutex + 80 ms sleep per poll; `phase2a_tests.rs:6545`: blocking `std::thread::sleep(20ms)` inside an `async fn`.

---

## 4. Duplicated Helpers

### Rust (`crates/` and `apps/desktop/src-tauri`)
1. **`DispatchError` wrappers (`invalid`, `conflict`, `internal`, `unavailable`, `storage_error`):** `fn invalid` is redefined in **29** daemon files (`channels.rs:200`, `commands.rs:46`, `computer.rs:226`, `connectors.rs:51`, `connectors_oauth.rs:45`, `fanout.rs:25`, `git_ops.rs:35`, `handoff.rs:56`, `import.rs:99`, `knowledge.rs:61`, `machines.rs:155`, `orchestrator.rs:46`, `pi.rs:155` *(Lane A)*, `project_clone.rs:103`, `project_icon.rs:38`, `project_search.rs:38`, `project_share.rs:48`, `proposals.rs:599`, `pull_request.rs:36`, `review_scopes.rs:40`, `scaffold.rs:125`, `secrets.rs:72`, `shared_settings.rs:86`, `stash.rs:25`, `team.rs:2031`, `troubleshoot.rs:24`, `vault.rs:79`, `webhooks.rs:201`, `worktree_cleanup.rs:57`). `storage_error` is repeated in 9 files, `internal` in 9, `unavailable` in 7, `conflict` in 6.
2. **RFC 3339 millisecond timestamp (`Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)`):** Duplicated **18+ times** across daemon (`retry.rs:214`, `web/mod.rs:105`, `remote/mod.rs:184`, `queue.rs:124`, `proposals.rs:25`, `channels.rs:198`, `tasks.rs:42, 149`, `vault.rs:99`, `automations.rs:101`, `handoff.rs:574`, `diagnostics.rs:513`, `browser.rs:353`, `computer.rs:222`, `external.rs:160`) and storage (`connectors.rs:66`, `phase1b.rs:74`, `phase2.rs:86`, `phase4.rs:49`, `phase5.rs:50`, `phase6.rs:45`, `vault.rs:105`).
3. **`one_line` text sanitizer:** Duplicated in **11** daemon modules (`browser.rs:362`, `delegations.rs:36`, `doctor.rs:32`, `import.rs:808`, `issue_report.rs:65`, `media.rs:528`, `scaffold.rs:99`, `skills.rs:1033`, `team.rs:1371`, `troubleshoot.rs:28`, `workspace.rs:118`).
4. **Verbatim `SessionEventSink` / `SessionForwardQueue` (~115 lines + ~110 lines of tests) & shared process pool:** Copy-pasted between `crates/retinue-adapter-codex/src/lib.rs:67-180, 208-265, 582-627, 825-836, 2053-2158` and `crates/retinue-adapter-acp/src/lib.rs:96-200, 213-254, 523-568, 1417-1428, 2172-2292`.
5. **WebSocket/HTTP/cookie helpers between `main.rs`, `web/`, and `remote/web.rs`:** `cookie_value` (`remote/web.rs:287` vs `web/mod.rs:267`), `with_cookie` (`remote/web.rs:280` vs `web/server.rs:159`), `is_websocket_upgrade` (`remote/web.rs:154` vs `web/server.rs:67`), `replay_gap`/`send_json` (`remote/web.rs:1117` vs `web/server.rs:412`), and the ~80-line WebSocket replay + live + terminal loop (`main.rs:603-672` vs `web/server.rs:323-410`).
6. **Three SHA-256 & two Base64 implementations:** Workspace `sha2` (`Cargo.toml:49`) vs hand-rolled SHA-256 in `retinue-agent-core/src/lib.rs:1189-1197` and `retinue-adapter-acp/src/sha256.rs:1-69`; workspace `base64` (`Cargo.toml:32`) vs hand-rolled `base64_encode` in `retinue-adapter-claude/src/lib.rs:238-249`.
7. **Other Rust duplicates:**
   - Busy-state check (`"starting" | "working" | "waiting_permission" | "cancelling"`): `external.rs:614`, `machines.rs:311`, `team.rs:933`, `sessions.rs:408`, `prompting.rs:427`, `router.rs:435, 460, 517`, `tasks.rs:251`.
   - MCP endpoint writers/sweepers: `computer.rs:1500`, `browser.rs:1290`, `owner_computer.rs:989`, `team.rs:91`, `outside.rs:87`, `external.rs:171`.
   - Env allowlist (`LANG`, `LC_ALL`, `TZ`, `NO_COLOR`, `TERM`): `claude/src/lib.rs:804`, `codex/src/lib.rs:320`, `acp/src/exec.rs:10`.
   - Date/RFC3339 helpers (`claude/src/lib.rs:174`, `acp/src/catalog.rs:482, 506-532`, `retinue-usage/src/lib.rs:409`).
   - Speech WAV encoders (`cloud.rs:777` vs `needle.rs:27`) & RMS calculators (`level.rs:8` vs `utterance.rs:47`).
   - Atomic temp-write-rename (`src-tauri/src/lib.rs:1736, 2632, 3603`, `src-tauri/src/backdrop.rs:168`, `retinue-runtime/src/probe_cache.rs:163`).
   - Exact typo duplicate `upper.starts_with("RETINUE_") || upper.starts_with("RETINUE_")`: `secrets.rs:62` and `project_clone.rs:269`.
   - ~15 stub `AgentAdapter` structs, 8+ temp-dir helpers, 7+ polling helpers, 3 raw TCP test servers across daemon `*_tests.rs`.

### TypeScript (`apps/desktop/src`) & Scripts (`scripts/`)
1. **Shared types & daemon-read wrappers duplicated across 3 bridges (~280 lines each):** `apps/desktop/src/tauri.ts`, `apps/desktop/src/web/webTauri.ts`, and `apps/desktop/src/remote/remoteTauri.ts` duplicate `BackupInclude`, `BackupStats`, `DiagnosticsPreview`, `RuntimeTerminal*`, `SpeechModelSummary`, `Terminal*`, `PlatformCapabilities`, and read wrappers (`permissionsPolicyGet`, `runtimeCapabilities`, `runtimeModels`, `execSnapshotLatest`, `fetchUsageAnalytics`).
2. **`formatBytes` (4 copies):** `ui/appText.ts:5`, `ui/DiagnosticsDialog.tsx:102`, `ui/SettingsSheet.tsx:938`, `ui/SkillsPage.tsx:55`.
3. **`messageOf` (4 copies) & `recordFrom` (3 copies):** `remote/remoteTransport.ts:211`, `ui/appText.ts:10`, `ui/DiagnosticsDialog.tsx:106`, `ui/SettingsSheet.tsx:942`; `recordFrom` at `ui/appText.ts:3`, `ui/OwnerComputer.tsx:12`, `ui/SettingsSheet.tsx:947`.
4. **`isRecord` (4 copies):** `approvalContract.ts:38`, `executionContract.ts:105`, `ui/blobShare.ts:72`, `updatesContract.ts:97`.
5. **Composer / BroadcastChannel duplication:** Slash-command nav & `askForImage` duplicated between `App.tsx:2134-2150, 3046-3050` and `Companion.tsx:488-492, 519-534`; `BroadcastChannel` hook duplicated between `ui/changesChannel.ts:16-27` and `ui/MachineBots.tsx:89-100`.
6. **Release script duplication:** `SEMVER` regex in `scripts/make-update-manifest.mjs:17`, `scripts/update-round-trip.mjs:32`, `scripts/release-windows.ps1:73`; `runningAsCli()` in `scripts/make-update-manifest.mjs:228`, `scripts/update-round-trip.mjs:196`, `scripts/linux-release.mjs:147`.
7. **Parity test parser duplication:** `exportedNames()` copied between `remote/remoteTauri.parity.test.ts:15-31` and `preview/fixtureBridge.parity.test.ts:24-41` (while `web/webTauri.parity.test.ts:6` imports the test file itself!).

---

## 5. Dead Exports, Dead Modules, and Obsolete Scripts/Docs

### Dead Modules & Crates
- **`crates/retinue-adapter-opencode/`** (`Cargo.toml:1-7`, `src/lib.rs:1-5`, root `Cargo.toml:12`): 5-line re-export wrapper (`pub use retinue_adapter_acp::AcpAdapter as OpenCodeAdapter;`), completely unused anywhere in the workspace.
- **`crates/retinue-adapter-pi/`**, `crates/retinue-daemon/src/pi.rs`, `apps/desktop/src/ui/PiPage.tsx`: *(handled by Lane A)*.
- **`apps/desktop/src/ui/BotEditor.tsx:1-108`:** Completely unimported anywhere (zero prod or test callers; superseded by `LookEditor.tsx`).
- **`apps/desktop/src/ui/ComposerExecutionSwitch.tsx:1-69`:** Dead in production; imported only by `ComposerExecutionSwitch.mounted.test.tsx` (superseded by `SessionExecutionControls.tsx`).
- **`apps/desktop/src/ui/DensityControl.tsx:1-23`:** Dead in production; imported only by `DensityControl.mounted.test.tsx` (`AppearancePage.tsx` uses `SegmentedControl`).
- **`apps/desktop/src/ui/TaskTree.tsx:1-66`:** Dead in production; imported only by `taskViews.test.ts` (`TasksView.tsx` never mounts it).
- **`apps/desktop/src/ui/PixelClouds.tsx:1-45`** & **`apps/desktop/src/blob/retinue.ts:92-94, 127-131`:** `legacyPixelEnabled()`, `retinueEnabled()`, `useLegacyPixel()`, `useRetinue()` all unconditionally return `false`; `PixelClouds` always returns `null` yet is still mounted at `App.tsx:3762`.
- **`apps/desktop/src/ui/retinueUi.css:1-54`:** Dead retired pixel/robot-editor CSS (only lines `55-57` `.schedules-templates` are still used by `SchedulesView` — and break if `SchedulesView` opens before `SettingsSheet.tsx:63` loads!).
- **`scripts/run-cursor-delegate.ps1:1-49`:** Obsolete October delegate relay for retired `cursor-agent` (`~/.claude/skills/cursor-delegate`).
- **`scripts/live-checks/live-cloud-dictation.mjs:1-214`:** One-off 13 Oct 2026 diagnostic probe hardcoded to `beta.19`, unreferenced anywhere.

### Dead Code Blocks & Unused Exports Inside Live Files
- **`apps/desktop/src/blob/BlobCanvas.tsx:100-346, 358-364`:** Unconditional `return <ProfilePhotoMark ... />` at line `357` makes `ClassicBlobCanvas`, `HazeMark`, `BitbotCanvas`, and `PaintedBlob` unreachable inside `BlobCanvas` (still pulling 58 SVGs + `vendor/robot-heads` + `BlobEngine` into all 3 bundles!).
- **`apps/desktop/src/web/webTauri.ts:56`:** Unexported `resyncHandlers` `Set` is never populated.
- **458 unused non-test TypeScript exports** (plus 316 test-only exports) across `apps/desktop/src` (excluding bridges & `types.ts`), including: `blob/blobGeometry.ts:3-25` (`BADGE_CLEARANCE`, `badgeBoundsAreClear`, `clearAccessoryOfBadge`), `blob/engine/core/anim.ts:24-90` (`cubicBezier`, `closeCurve`, `Spring`, `Tracked`), `blob/engine/core/layout.ts:4-12` (7 unused constants), `blob/look/index.ts:171-182` (`LOOK_CONTROLS`), `blob/BlobCanvas.tsx:372, 417` (`presenceFor`, `PresenceRing`), `remote/RemoteApp.tsx:28, 37, 58` (`PAIR_POLL_MS`, `phoneConversations`, `formatCode`), `executionContract.ts:3, 14, 75-91`.
- **`crates/retinue-adapter-claude/src/lib.rs:265, 282, 692-699`:** Duplicate `events`/`event_sender` fields on `Conn`; unreachable `else` branch at `692-699` (matched at `636`).
- **`crates/retinue-daemon/src/sessions.rs:780-784, 812, 826`:** Unreachable `expected` branches after line `735` always returns.
- **`crates/retinue-daemon/src/main.rs:115` & `remote/mod.rs:25`:** Obsolete `#[allow(dead_code)]` on actively used modules (`worktree_attach`, `remote::push`).
- **`crates/retinue-storage/src/lib.rs:2942, 2948`:** Duplicate `CREATE TABLE IF NOT EXISTS subscription_plans(...)` statement in base schema.
- **`apps/desktop/src-tauri/src/lib.rs:2873-2874, 2915-2922`:** Dead `last_width`/`last_height` fields in companion resize animation.
- **`crates/retinue-speech/src/manifest.rs:66-68`:** `SpeechModelManifest::is_local`, `SpeechModelType::{Paraformer, Whisper, SenseVoice}`, and `SpeechProvider::OpenAi` have no runtime callers.
- **Dead CI condition:** `.github/workflows/ci.yml:483` checks `needs.scope.outputs.linuxDesktop == 'true'`, which `scripts/ci-scope.mjs:28` never emits.

---

## 6. Unused, Duplicate, and Bloated Dependencies

### Cargo (`Cargo.toml` & Member Crates)
| Location | Issue |
|---|---|
| `crates/retinue-adapter-opencode/Cargo.toml:7` | `retinue-agent-core` unused (entire crate is dead) |
| `crates/retinue-security/Cargo.toml:8` | `tokio.workspace = true` — **0 uses** in the 94-line crate |
| `crates/retinue-adapter-acp/Cargo.toml:12, 15` | `futures-util.workspace = true` and `tracing.workspace = true` — **0 uses** across the crate |
| `crates/retinue-speech/Cargo.toml:27` | `tracing.workspace = true` — **0 uses** across all 13 source files |
| `crates/retinue-speech/Cargo.toml:21` | `rustls = { version = "0.23", features = ["ring"] }` missing `default-features = false` → compiles `aws-lc-rs` alongside `ring` AND `native-tls` (triple TLS stack) |
| `crates/retinue-adapter-acp/Cargo.toml:13` | `serde_json` enables `"arbitrary_precision"` workspace-wide unnecessarily |
| `Cargo.toml:52` | `tokio = { version = "1", features = ["full"] }` propagates all Tokio features to 9+ crates; `retinue-agent-core/Cargo.toml:12` also requests `"process", "io-util", "rt"` while using only `tokio::sync::mpsc` |
| `crates/retinue-speech/Cargo.toml:28` vs `crates/retinue-daemon/Cargo.toml:43` | Duplicate `webpki-roots`: `"0.26"` vs `"1"` |
| `apps/desktop/src-tauri/Cargo.toml:52` vs workspace | Dual Windows bindings: `windows = "0.62.2"` alongside `windows-sys = "0.61.2"` |
| `apps/desktop/src-tauri/Cargo.toml:18` | Overrides workspace `reqwest` to pull `"blocking"` for 1 call site (`src-tauri/src/lib.rs:3317`) |
| `tools/retinue-hook/Cargo.toml:12` | Pulls `tokio` (`full`) for a 72-line synchronous loopback TCP POST |
| `crates/retinue-protocol/Cargo.toml:7-8`, `crates/retinue-agent-core/Cargo.toml:8-12` | Hardcode `serde`/`serde_json`/`async-trait`/`thiserror` instead of `.workspace = true` |
| `crates/retinue-adapter-pi/Cargo.toml` | *(handled by Lane A)* |

### npm (`package.json` & `apps/desktop/package.json`)
- Every runtime dependency in `apps/desktop/package.json` is currently imported (including 24 `@fontsource*` packages dynamically imported in `ui/fonts.ts`, `three` lazy-imported by `reactbits/Lanyard.tsx`, `@openuidev/react-lang` + `zod` lazy-imported by `ui/openui/`, `@xterm/*` lazy-imported by `TerminalView.tsx`, `pdfjs-dist` lazy-imported by `PdfViewer.tsx`).
- Root `package.json:34` `marked` is used by `scripts/docs-library.mjs`.
- **Actionable npm note:** `three` + `@types/three` (522 KB chunk `Lanyard-Dc-FcS-r.js`) serves *only* the decorative `Lanyard.tsx` card in `LookEditor`/`HireDialog`; keep it strictly lazy (never statically imported) or evaluate replacing with lightweight CSS/SVG if bundle footprint on disk matters.

---

## 7. Tests That Prove Nothing, Duplicate Each Other, or Are Broken

*(Respecting Golden Rule 8: fix, consolidate, or replace with real assertions — never weaken real coverage.)*

1. **Broken by statement order AND duplicate (`apps/desktop/src/ui/FIX37.updateBadge.mounted.test.tsx:194-200`):** Calls `mount(<UpdateBadge />)` at `:195` *before* configuring `h.updatesPhase.mockResolvedValue(...)` at `:197`, so `badge` is always `null`; also duplicates `:115-121` which already verifies `'Restart to update'` at wide width. (Corrects the misdiagnosis at `references/verification.md:65`.)
2. **Test importing another `.test.ts` file (`apps/desktop/src/web/webTauri.parity.test.ts:6`):** `import { exportedNames } from '../remote/remoteTauri.parity.test'` registers and executes `remoteTauri.parity.test.ts`'s entire suite a second time.
3. **Tautological assertion (`crates/retinue-adapter-claude/src/lib.rs:1712, 1719`):** Declares `let prompt_sent = Arc::new(AtomicBool::new(false));`, never passes or mutates it, then asserts `!prompt_sent.load(Ordering::Acquire)`.
4. **Testing a retired attribute & repeating static regexes 4× (`apps/desktop/src/ui/ShellPolish.mounted.test.tsx:28-33, 47, 58-62`):** Loops over retired `data-retinue="on"|"off"` without loading `haze.css`, and runs pure string regexes on `style.textContent` 4 times without reading the DOM.
5. **Verbatim duplicate assertion (`crates/retinue-adapter-codex/src/lib.rs:2204-2208`):** Line `2208` repeats lines `2204-2207` word for word.
6. **Near-verbatim duplicate tests (`apps/desktop/src/ui/appearance.test.ts:51-55` vs `56-60`):** Both assert the exact same `hazeCss` and `densityCss` rules.
7. **120+ lines of duplicated `SessionEventSink` flood tests (`crates/retinue-adapter-codex/src/lib.rs:2053-2158` vs `crates/retinue-adapter-acp/src/lib.rs:2172-2292`):** Duplicate 1,024-event flood tests because `SessionEventSink` isn't shared in `retinue-agent-core`.
8. **Subset duplicate subagent replay (`crates/retinue-adapter-claude/src/lib.rs:1843-1854`):** Strict subset of `:1812-1830` and `:1875-1896`, replaying `subagent-agent-turn.ndjson` 5 times total.
9. **Wasted-setup / zero-`.await` async tests (`crates/retinue-daemon/src/machines_tests.rs:1238-1242`, `phase2a_tests.rs:6997-7004`, `browser_tests.rs:248-266`, `owner_computer_tests.rs:128, 139, 293-319`):** `#[tokio::test] async fn` with zero `.await`s; five tests in `owner_computer_tests.rs` construct a full SQLite DB + `AppState` and immediately discard it (`let _ = state();`).
10. **Dead mock capture & retired-feature check (`apps/desktop/src/ui/LaunchIntro.mounted.test.tsx:11-15, 30-36`):** Captures `canvasMock.latest` and never reads it; checks retired `.launch-pixel-scan`.
11. **Tests covering dead-in-prod UI components:** `ComposerExecutionSwitch.mounted.test.tsx`, `DensityControl.mounted.test.tsx`, `taskViews.test.ts` (for `TaskTree.tsx`).
12. **Heavy full-`<App />` overlap:** `App.pullRequest.mounted.test.tsx` overlaps heavily with `SessionRail.mounted.test.tsx:232+`; `ComposerTags.mounted.test.tsx:115-151` mounts full `<StrictMode><App />` 3× just to test `ComposerTags`.
13. **Process-wide race hazards in parallel Rust tests:** Unlocked `std::env::set_var` in `phase1b_tests.rs:33-37` and `phase3_tests.rs:143-158`; `std::sync::MutexGuard` held across `.await` in `import_tests.rs:7, 19-24`; unsynchronized global `TEST_REQUEST_TIMEOUT_MS` in `retinue-adapter-acp/src/lib.rs:175, 2151-2159`.
14. **Retired provider tests *(handled by Lane A)*:** `crates/retinue-daemon/src/pi_tests.rs`, `provider_install_tests.rs:178-400+`, `retinue-runtime/src/providers.rs:170-232`, `follow_up_tests.rs:281, 289`, `phase2a_tests.rs:9029`, `FirstRunOnboarding.mounted.test.tsx:80` (hardcodes 3 providers instead of 5).
