# Architecture

Last reviewed: 2026-10-22 (main after v0.1.0-beta.36; task board added). Deep version: `docs/library/content/reference/architecture.md` and the other reference pages in `docs/library/content/reference/`.

## Processes

| Process | Code | Owns |
|---|---|---|
| Desktop shell (`Retinue.exe`) | `apps/desktop/src-tauri/src/lib.rs` (Tauri 2) | Windows (main, companion, dictation), tray, global shortcut, single instance, native dialogs, file tokens, clipboard image, updater, wallpaper files, launching the daemon |
| Daemon (`retinued`, crate `retinue-daemon`) | `crates/retinue-daemon/src/router.rs` (`dispatch()` is the RPC switch; `main.rs` holds `AppState`, the HTTP and socket listeners and start-up) | Sessions, turns, queue, retry/watchdog, approvals, usage, team/Manager tools, the task board (`tasks.rs`), automations, memory, skills, settings, backup, remote gateway |
| Provider CLIs | Claude Code, Codex, OpenCode (installed by the user) | The actual coding work and their own logins |
| WebView2 pages | `apps/desktop/src` (React) | Main window (`/`), companion (`?companion=1`), dictation (`?dictation=1`), all from one bundle |
| Phone (optional) | `apps/desktop/src/remote` (separate PWA build `dist-remote`) | Remote client through the daemon's gateway |

The daemon is started by the shell as a child per app instance and exits with it (parent watchdog). Restarting `Retinue.exe` restarts the daemon.

## Channels

- **UI ↔ daemon:** loopback HTTP `POST /v1/rpc` (methods) and WebSocket `GET /v1/events` (events), on `127.0.0.1`, protected by a capability token. Contract: `docs/ipc-contract.md`. UI side: `apps/desktop/src/tauri.ts` (desktop functions) and `apps/desktop/src/transport/nativeBridge.ts`; only those (and `desktopIntegrations.ts`) may call native Tauri commands (`transport/noDirectNative.test.ts` enforces it).
- **UI ↔ shell:** Tauri commands registered in the `invoke_handler` in `src-tauri/src/lib.rs`.
- **Daemon ↔ CLIs:** adapter crates: `retinue-adapter-claude` (stream JSON), `retinue-adapter-codex` (app-server JSON-RPC), `retinue-adapter-acp` (OpenCode over ACP), `retinue-adapter-opencode`, on `retinue-agent-core` / `retinue-runtime` / `retinue-process`.
- **Phone ↔ daemon:** the remote gateway (`crates/retinue-daemon/src/remote/`), off by default; Tailscale (`tailscale serve`, loopback only) or Native (HTTPS on `remote.nativePort`, password + owner approval). Policy for both TypeScript and Rust: `apps/desktop/src/remote/tiers.json` (parity tests fail when a method or event has no row). Rules: `AGENTS.md` (17 October amendments) and `docs/remote/`.
- **Browser ↔ daemon (Retinue Web, 28 November 2026):** a second loopback listener (`crates/retinue-daemon/src/web/`, `web.enabled` off by default, `web.port` 48622) serves the main-window bundle (`RETINUE_WEB_DIR` or `web/` beside `retinued.exe`) and proxies `POST /v1/rpc` + `GET /v1/events` to `dispatch()`. A one-time link in the URL fragment signs a browser in; sessions live in the `web_sessions` table. It is **not** a Remote device: no `remote_devices` row, no device kind, no gateway route, and the daemon capability never reaches the page.

## Data

- Daemon data: `%LOCALAPPDATA%\Retinue` (SQLite via `crates/retinue-storage`, logs). The database is in write-ahead mode with **four connections**: the writer plus three readers — `snapshot_reader` (`app.snapshot`), `read_conn` (`settings`, `agent_get`, `session_event_summary`, `session_execution_row`) and `detail_conn` (one whole conversation). A read never takes the writer lock, so a save never queues behind a snapshot or a conversation load (2026-11-01; an in-memory database keeps the single connection). Agents are JSON values validated in `retinue-storage/src/lib.rs` (`validate_agent_fields`, `valid_look`); settings are a key/value table (`validate_setting_value` there and `validate_setting` in the daemon).
- **What the window loads.** `app.snapshot` sends every at-rest conversation as a summary (row plus last three messages, no tool rows) and only a conversation with a turn running in full; the open conversation is fetched with `session.get`, and the selected bot's newest two are prefetched. Opening a conversation on the owner's data costs under a millisecond once the per-turn `turn.error` lookup is indexed (see `lessons/`). Since 10 December 2026 the window asks for one bounded page (`page: {limit: 120}`): the newest messages with their turns, tools and files, settled tool rows as a small preview, and the body fetched by `tool.detail` when a row opens. A conversation with a turn running is read whole.
- WebView profile: `%LOCALAPPDATA%\com.retinue.desktop` (localStorage caches such as `retinue.style`, `retinue.wallpaper`, `retinue.glass`, `retinue.font`; the daemon setting is the source of truth, the cache only avoids a first-paint flash).
- App local data: wallpapers (`wallpapers/custom.<ext>`), attachments.
- Release notes: `docs/releases/*.md` are imported by the app (`ui/WhatsNew.tsx`), so that folder must not move.

## Settings flow

Daemon setting → `settings.get` on connect and `settings.changed` events → `applyWindowSetting` in `apps/desktop/src/ui/App.tsx` → stores and document attributes (`blob/retinue.ts` for `appearance.style`; `<html data-style data-wallpaper data-glass data-theme data-density data-text-size>`). The companion and dictation windows share localStorage and follow through the `storage` event.
