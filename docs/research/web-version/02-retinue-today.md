# 02 — Retinue today: how the main window reaches the daemon, and what is native-only

Researched 28 November 2026 in the main checkout. Claims marked [V] were read in the tree
(file:line cited); [I] is inference.

## 1. The five paths that exist

| Path | Who renders | Talks to the daemon how | Evidence |
|---|---|---|---|
| Desktop app (Tauri/WebView2) | `apps/desktop/src` `index.html` → `dist/` | Tauri command `daemon_rpc` → Rust HTTP `POST /v1/rpc` with `Bearer <capability>`; events by `daemon_events_start` → Rust WebSocket `ws://…/v1/events` with the same bearer | `ui/App.tsx:187`, `src-tauri/src/lib.rs:615-652, 839-855` [V] |
| Browser preview (Vite) | same `index.html`, aliases swap `../tauri` for fixtures | none; `preview/fixtureBridge.ts` answers everything | `vite.preview.config.ts:18-25` [V] |
| Remote phone/browser (`dist-remote`) | separate PWA (`remote.html`) | gateway `/api/rpc`, `/api/events` with an `HttpOnly; Secure; SameSite=Strict` device cookie | `vite.remote.config.ts`, `crates/retinue-daemon/src/remote/web.rs:84-105, 300-319` [V] |
| Console (headless Linux) | none (CLI) | its own token file, `console.*` methods only | `crates/retinue-daemon/src/console.rs`, `docs/reference/invariants.md` row for `console.*` [V] |
| Retinue MCP / outside hooks | none (CLI tools) | their own tokens, `ext.*` / `outside.hook` only | `main_rpc` branches, `main.rs:680-742` [V] |

**What does not exist:** any way for a page in a normal browser to reach the daemon as the main
window. `verification.md:97` states it plainly: *"The fixture preview is not a live client. The
remote PWA is a separate restricted interface. Full browser parity needs a trusted local bridge and
separation of daemon connectivity from `inDesktop` guards; never expose the capability or enable
broad CORS to achieve it."* [V]

## 2. The capability stays out of page JavaScript

- `retinued` prints one line at start: `{type:"retinued.ready", address, capability}`; the shell
  keeps the capability in Rust memory and refuses a line whose address is not `127.0.0.1:` [V]
  `src-tauri/src/lib.rs:580-613`, and on a headless host the line omits the capability entirely [V]
  `docs/reference/invariants.md` (row: "the daemon capability … written to a file on a headless host").
- The daemon binds `127.0.0.1:0` (random port) [V] `main.rs:7051`.
- Both routes require a loopback peer **and** the capability bearer [V] `main.rs:674-679, 743-752`
  (`/v1/rpc`), `main.rs:6790-6793` (`/v1/events`).
- There is no CORS layer and no request log on that listener [V] `main.rs:7044-7050`.
- So today the renderer never holds the capability. Any browser design has to keep that true.

## 3. The seam the UI already has

`apps/desktop/src/transport/nativeBridge.ts` is the only module (besides `tauri.ts` and
`desktopIntegrations.ts`) allowed to import `@tauri-apps/*`; `transport/noDirectNative.test.ts`
enforces it [V] (file header, `noDirectNative.test.ts`).

`apps/desktop/src/transport/platform.ts` already models *what the shell can do* and is the intended
seam for a non-desktop build [V]:

```ts
export type PlatformKind = 'desktop' | 'preview' | 'browser'
DESKTOP_PLATFORM, PREVIEW_PLATFORM, BROWSER_PLATFORM
detectPlatform(): isNative() ? desktop : (test || previewMode) ? preview : browser
setPlatform(next)   // "the remote client calls this at start-up"
usePlatform()       // React binding
```

It is wired into the screens that matter: Quit and the tray item (`App.tsx:3304`,
`ProfileMenu.tsx:138`), dictation buttons (`App.tsx:3444, 4605`), the Companion settings tab and the
Startup group (`SettingsSheet.tsx:616-629`), the Editor group (`SettingsSheet.tsx:657`), the updater
badge and panel (`App.tsx:3255, 3270`, `SettingsSheet.tsx:828, 893`), the rail's "open in editor /
reveal" buttons (`SessionRail.tsx:181-211`), and the "What it can reach" card is already hidden for
`kind !== 'browser'` (`SessionRail.tsx:230`) [V].

That is a small but real head start: the *honest degradation* pattern exists. What does not exist is
a browser transport that answers with real daemon data.

## 4. The daemon-access guards are `inDesktop`, not `platform()`

`inDesktop` is literally `isTauri()` [V] `tauri.ts:17`. Counts in production code: **174**
occurrences, of which 82 are the `if (!inDesktop)` guards inside `tauri.ts` itself and **27 are in
`ui/App.tsx`** [V] (grep, 28 Nov 2026). The `App.tsx` ones are almost all *daemon* work, not OS
work — snapshot fetch, event listeners, settings hydration, dictation model status, keep-awake,
`app.searchProject` — each written as `if (!inDesktop) return` [V] `ui/App.tsx:335, 350, 618, 647,
766, 938, 1055, 1093, 1245, 1298, 1307, 1338, 1347, 1373, 1422, 1435, 1451, 2399, 2617, 2620, 2932,
4094, 4524`.

This is the exact sentence in `verification.md`: daemon connectivity must be separated from
`inDesktop`. A web build that reuses `App.tsx` needs one new boolean (call it `hasDaemon` or
`live`) meaning "a daemon is reachable through this build's transport", true on desktop **and** in
the local web build, false in the fixture preview.

## 5. Inventory: every native call the main window makes

### 5.1 `apps/desktop/src/tauri.ts` — 88 exported functions [V]

Grouped, with what a browser can do:

| Group | Functions | Verdict for Retinue Web |
|---|---|---|
| **Daemon RPC** | `rpc`, `fetchSnapshot`, `permissionsPolicyGet`, `runtimeCapabilities`, `runtimeModels`, `execSnapshotLatest`, `fetchUsageAnalytics` | **Daemon does it.** Same methods over the web listener. |
| **Daemon events** | `startDaemonEventStream`, `listenForDaemonEvents`, `listenForDaemonConnection` | **Daemon does it.** Serve `/v1/events` with the cookie; the page opens its own WebSocket (today `check-architecture` forbids the UI opening its own socket outside the seam — the web transport *is* the seam). |
| **Daemon supervisor** | `ensureDaemon`, `listenForDaemonSupervisor`, `daemonSupervisorState`, `restartDaemonNow` | **Hide.** A browser cannot own a process. When the daemon stops, the socket drops and the page reconnects. |
| **Windows / tray / companion** | `showMainWindow`, `showMainSettings`, `setActiveSession`, `getActiveSession`, `setActiveRuntime`, `getActiveRuntime`, `setCompanionVisibility`, `setCloseToTray`, `companionMonitorOptions`, `currentCompanionMonitor`, `setCompanionMonitor`, `refreshTrayMenu`, `setCompanionMode`, `companionResizeBegin/Step/End`, `setCompanionSizePreset`, `quitRetinue`, `setApprovalBadge`, `mainWindowReady`, `applyWindowBackdrop`, `windowBackdropState` | **Hide** (or map to `platform.* = false`). The companion is a second OS window; a tab cannot be one. |
| **File dialogs and exports** | `openProjectFolder`, `selectLocalFile`, `selectMarkdownExportPath`, `selectBlobExportPath`, `selectBlobImportPath`, `selectBackupExportPath`, `selectBackupImportPath`, `selectDiagnosticsExportPath`, `inspectLocalFile`, `resolveProjectFile` | **Partly.** Writing to a chosen path can be replaced by a browser download/upload (Blob + `<input type=file>`); `inspectLocalFile`/`resolveProjectFile` are path work the **daemon** can do, since a path picked in a browser would be a *host* path anyway. Dialogs themselves: hide the flow, or add `pickFolder` later (no `webkitdirectory` gives a path). |
| **File writes after a dialog** | `writeMarkdownExport`, `writeBlobExport`, `readBlobImport`, `writeBackupExport`, `previewBackupImport`, `writeDiagnosticsExport` | **Daemon-side** for the parts that read/write the backup or diagnostics (§ `writeBackupExport` already "asks the daemon for a document and writes it to the chosen path" — the only native half is the save dialog) [V] `tauri.ts:101-145`. In a browser: download instead of save. |
| **Clipboard image** | `readClipboardImage`, `stagePromptAttachment` | **Browser does it**: `navigator.clipboard.read()` for the bytes; staging then needs a daemon upload route (today `stage_prompt_attachment` writes a file the daemon reads). |
| **Editor / explorer** | `openInEditor`, `revealInExplorer` | **Hide.** The shell launches the editor. (T3 can do this because the *server* launches it — see `01-t3-web.md` §6.) |
| **Provider terminals** | `runtimeTerminal` | **Hide** or move to the daemon later. Runs a fixed native command in Windows Terminal / PowerShell. |
| **Harness updates** | `harnessLatestVersion`, `harnessUpdate` | **Daemon can do it.** `harness_updates.rs` is shell code today, but it runs network + file work, not UI. |
| **App updates** | `updatesGetState`, `updatesSetPreferences`, `updatesCheck`, `updatesInstall`, `updatesPhase`, 4 listeners | **Hide.** A web page must not update the app. |
| **Speech / dictation** | `speechModels`, `dictationModelStatus`, `dictationCloudWarm`, `downloadSpeechModel`, `startDictation`, `stopDictation`, `cancelDictation`, 3 listeners | **Hide** (cpal + sherpa capture is native; `platform.nativeSpeech` is already false for browsers). A browser could use Web Speech later; not parity work. |
| **Native terminal (dock)** | `terminalOpen/Write/Resize/Close/List`, 2 listeners | **Cannot today.** The PTY lives in the shell (`src-tauri/src/pty.rs:1-5`, "The renderer can only reach a short list of shells"), bound to the main window (`ONLY_MAIN` at `pty.rs:25`, refused at `pty.rs:161`). Parity needs a **daemon-side PTY** (T3's shape). |
| **Misc** | `stagePromptAttachment`, `saveGeneratedImage` | `saveGeneratedImage` = save dialog + daemon bytes → browser download; staging as above. |

### 5.2 `apps/desktop/src/desktopIntegrations.ts` — 4 calls [V]

`autostartEnabled`, `setAutostartEnabled`, `sendDesktopNotification`, `flashMainWindow`.
Browser: autostart is meaningless (`platform.autostart = false` already), notifications become the
**Web Notifications API**, and "flash the window" has no equivalent (`document.title` flicker is the
honest fallback). All four are already reachable only through `platform` gates in the UI [V]
(`SettingsSheet.tsx:625-629`).

### 5.3 Native-only commands a browser cannot reach at all

Anything registered in `invoke_handler` that is not in `tauri.ts` is not used by the window, so it
does not matter here. The reverse list is what matters: of §5.1, roughly **half** are OS-shell
concerns (windows, tray, companion, updater, speech, supervisor) that a web build must hide, and the
other half are daemon work that must be routed through the web listener.

## 6. How the preview swaps the transport

`vite.preview.config.ts` [V]:

```ts
resolve.alias = [
  { find: './pushBrowser',                    replacement: preview/fixturePushBrowser.ts },
  { find: /^\.\.\/tauri$/,                     replacement: preview/fixtureBridge.ts },
  { find: /^\.\.\/desktopIntegrations$/,       replacement: preview/fixtureDesktopIntegrations.ts },
  { find: /^@tauri-apps\/api\/(event|window)$/, replacement: preview/fixtureTauriApi.ts },
]
```

plus a dev-only `demoMenu.ts` script injected into `index.html` [V] (`vite.preview.config.ts:12-16`).
So "which transport the bundle carries" is decided by a Vite alias, not by runtime branching. That is
the mechanism a web build should reuse verbatim.

## 7. The remote gateway, which is the closest existing thing

- Routes: `/api/pair`, `/api/login`, `/api/me`, `/api/rpc`, `/api/events`, `/api/logout`, plus
  `GET /` static files from a manifest built at start from `RETINUE_REMOTE_WEB_DIR`, and `/ping`
  open by design [V] `remote/web.rs:84-105`.
- Cookie: `HttpOnly; Secure; SameSite=Strict; Path=/`, 256-bit token, only `sha256` stored [V]
  `remote/web.rs:300-311`, `docs/remote/PROTOCOL.md` §4.2.
- Origin: safe methods may omit `Origin`; state-changing methods and the WebSocket upgrade require a
  match; `Sec-Fetch-Site: cross-site|same-site` refused; on Native the `Host` must also be a
  certificate authority [V] `remote/web.rs:117-150`.
- Policy: **one table**, `apps/desktop/src/remote/tiers.json`, read by Rust (`remote/policy.rs`) and
  TypeScript (`remoteTiers.ts`), and a parity test fails the build when a method or event has no row
  [V] `docs/reference/invariants.md` row 2.
- Device rows carry `kind` ∈ `phone | tablet | browser | computer | machine` [V]
  `remote/remoteTransport.ts:39`, `remote/web.rs:70-79`.
- `dist-remote` is built by `vite.remote.config.ts` (`remote.html` → `dist-remote/`), shipped as the
  Tauri resource `remote-web/` [V] `apps/desktop/src-tauri/tauri.conf.json:49`, and the daemon serves
  it [V] `tauri.conf.json`, `remote/web.rs:1153-1200`.

**Why the remote gateway cannot simply be opened up to the owner's own browser:** the policy table
has **314 methods, of which 229 are `never` for every device** [V] `apps/desktop/src/remote/tiers.json`
(counted 28 Nov 2026). That `never` set includes `settings.set`, `agent.create/update/delete`,
`vault.reveal` and every `remote.*` [V] same file. A local browser asking for desktop parity through
that gateway would need most of those holes punched, which contradicts the invariant that "Remote
devices see only what `tiers.json` allows" [V] `docs/reference/invariants.md` and dilutes one policy
table into two behaviours.

That is the central finding of this file: **a local browser must not be a remote device.** It is the
owner, at the owner's machine, over loopback — the same trust as the desktop window — and should be
authenticated separately and dispatch with full reach, exactly as the Tauri shell does today.

## 8. Counts for planning

| Item | Number | Source |
|---|---|---|
| `tauri.ts` exported functions | 88 | §5.1 |
| `desktopIntegrations.ts` functions | 4 | §5.2 |
| `inDesktop` occurrences in production code | 174 (82 in `tauri.ts`, 27 in `ui/App.tsx`) | grep |
| `platform()` call sites | 5 files, ~20 reads | grep |
| Tauri commands registered | 73 entries in one `invoke_handler`; the window uses only the 88 exports above (not one-to-one) | `lib.rs:3863-3946` |
| Remote gateway policy rows | 314 methods, 229 of them `never` for every device; none for `web.*`, by design | `remote/tiers.json`, counted 28 Nov 2026 |
