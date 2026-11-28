# 03 — The design for Retinue Web (questions 3 to 5)

Written 28 November 2026. Builds on `01-t3-web.md` and `02-retinue-today.md`. [V] cites a file that
was read; [I] is inference or proposal.

Goal, in the owner's words: *"it will work like the web preview so we can run it from a browser and it
will connect to the local user-installed CLIs, but will run in the browser exactly like in the app,
but web based."* Not the restricted phone client.

## 3.1 The decision that shapes everything: a local browser is not a remote device

| | Remote device (today) | Local browser (proposed) |
|---|---|---|
| Who | the owner, elsewhere (phone, tailnet, LAN) | the owner, at this machine |
| Reaches | only rows in `tiers.json` | the whole `dispatch()`, as the desktop window does |
| Auth | device row + `HttpOnly; Secure` cookie, owner approves a tier | session row + `HttpOnly` cookie from a one-time link |
| Listener | the Remote gateway (`remote.enabled`, Tailscale or Native) | a new loopback listener, always loopback |
| Why the difference | the credential may be stolen and used from anywhere | the cookie only works from this machine's loopback |

This is not a loophole, it is the same trust boundary the desktop already sits on: `main_rpc` accepts
any loopback peer that holds the capability [V] `crates/retinue-daemon/src/main.rs:674-679`. The
capability is what the shell adds; a *page* never gets it. The web listener supplies the missing
piece — **a credential a browser can hold** (an `HttpOnly` cookie) — and then does what the gateway
does with a paired device: calls `dispatch()` in-process [V] `AGENTS.md` 17 October amendment
("it calls `dispatch()` in-process").

Everything that makes the remote client restricted stays restricted, because it is the same
`tiers.json` and the same gateway. Nothing in this design changes a single row of it.

## 3.2 Options

### A. A daemon-served local UI with a session cookie — **recommended**

`retinued` gains one more loopback listener. It serves the main bundle, signs a browser in with a
one-time link, and dispatches with full reach.

- Reuses: `remote/web.rs`'s static-file manifest and traversal guards [V] `remote/web.rs:1153-1256`;
  its origin/abuse middleware shape [V] `web.rs:117-190`; its cookie helpers [V] `web.rs:300-319`;
  `dispatch()` directly.
- The page never holds the capability. Same guarantee as today's WebView2 path.
- Desktop parity by construction: the same `dispatch()` the window's `daemon_rpc` reaches.

### B. A new device kind `browser-local` on the Remote gateway — rejected

- Cheapest to start: no new listener, static serving and cookies already exist [V] `web.rs:84-105`.
- Fails the goal. Full parity needs `settings.set`, `agent.create/update/delete`, `vault.reveal` and
  the rest of the **229 methods that are `never`** for every device [V]
  `apps/desktop/src/remote/tiers.json` (314 methods, 229 `never`, counted 28 Nov 2026). Opening them
  for one kind means the table no longer means "what a device may do", which is the invariant the
  parity tests exist to protect [V] `docs/reference/invariants.md` row 2.
- Also ties a loopback use case to Remote's method switch and TLS story, and to "Remote is on",
  which is a different decision.

### C. Make the desktop a browser of the local server too (T3's exact shape) — rejected for now

- One code path, one trust story, and the shell loses its capability plumbing.
- Would mean a WebView2 page holding a cookie and rendering from `http://127.0.0.1`, i.e. moving the
  terminal, editor, updates, speech, windows and the supervisor onto that boundary — the whole
  `tauri.ts` surface (88 exports, 73 commands) [V] `02-retinue-today.md` §5.
- Large, and it touches every native command. Worth revisiting only after A is proven.

### D. Hand the page a capability token — rejected outright

- Contradicts `verification.md:97` and the 17 October amendment in as many words: "never expose the
  capability". A capability cannot be scoped, cannot be revoked per browser, and a single XSS or a
  curious extension would own the daemon for its whole run.

**Recommendation: A.** It is the smallest change that meets the goal, it reuses the parts of `remote`
that are proven, and it leaves the remote policy untouched.

## 3.3 The listener

| Item | Proposal | Why |
|---|---|---|
| Bind | `127.0.0.1:<port>` only, port `web.port`, default **48622** (Remote uses 48620, Native 48621) | [I] a fixed port so the owner can bookmark it; loopback only, exactly as the gateway's Tailscale listener |
| Off by default | `web.enabled` false until the owner turns it on in Settings → Web (or `retinued web on`) | a new listener is a new surface; the owner should choose it, as with Remote |
| Routes | `GET /` and static (manifest), `POST /web/signin`, `GET /web/me`, `POST /v1/rpc`, `GET /v1/events`, `POST /web/signout` | keep the daemon's existing path names so the transport is a thin fetch |
| Host check | `Host` must be `127.0.0.1:<port>` or `localhost:<port>` | defeats DNS rebinding (a hostile name resolving to 127.0.0.1); the Native path already checks `Host` [V] `web.rs:141-148` |
| Origin check | state-changing methods and the socket upgrade must carry an accepted `Origin`; `Sec-Fetch-Site` must not be `cross-site`/`same-site` | copy `web.rs:117-150`, which is tested |
| CORS | none. No `Access-Control-Allow-Origin` at all | same-origin only; nothing to configure, nothing to get wrong |
| Cookie | `retinue_web_<port>; HttpOnly; SameSite=Strict; Path=/`, plus `Secure` **when the request is HTTPS** | T3's precedent [V] `apps/server/src/auth/http.ts:216-221`. The per-port name avoids a clash when a dev daemon and the installed app run at once — T3 learned this [V] `apps/server/src/auth/utils.ts` |
| `Secure` on plain loopback | do not require it; Chrome and Edge treat `http://127.0.0.1` as trustworthy and accept `Secure`, Safari is unverified [I — verify] | a hard `Secure` could lock some browsers out of their own machine |
| Body cap | 256 KiB on `/v1/rpc` (the gateway's `MAX_BODY_BYTES`), with a dedicated attachment-upload route and its own cap | the gateway rejects over 256 KiB [V] `remote/mod.rs:44`, `remote/web.rs:35-38`; attachments are separate |
| Abuse limit | the same per-source token bucket on `/web/signin` and static files | reuse `web.rs`'s `abuse_limit` [V] `web.rs:172-190` |
| CSP | `default-src 'self'; img-src 'self' data: blob:; connect-src 'self' ws://127.0.0.1:<port>; style-src 'self' 'unsafe-inline'` | the page runs with desktop reach; a CSP is cheap and T3 sets one for its desktop scheme [V] `ElectronProtocol.ts:100-108` |
| Cache | `index.html` `no-cache`; hashed assets immutable | T3's rule [V] `http.ts:770-791`; the bundle updates with the app |

## 3.4 Signing a browser in

```
owner clicks "Open in browser" (Settings → Web)   [or: retinued web  /  retinued web link]
   -> daemon mints a one-time credential: 256-bit, single use, 5 minutes, sha256 stored
   -> opens/prints  http://127.0.0.1:48622/#token=<credential>
browser page
   -> reads the hash, POSTs it once to /web/signin, strips the hash (history.replaceState)
daemon
   -> checks credential (unused, unexpired), creates a web_sessions row, sets the cookie
   -> answers {session:{id,name,createdAt,lastSeenAt}}
```

- The token goes in the **hash**, not the query, so it never reaches the server in a request line and
  never appears in a `Referer` — T3's reason for the same choice [V] `startupAccess.ts:222-228`,
  `packages/shared/src/remote.ts:148-174`.
- The credential is **printed/opened by the daemon or the app**, never logged. It mirrors the
  pairing code's rules: one live offer, single use, five minutes, refuses after use [V]
  `remote/pairing.rs:1-17, 29-33`. Unlike the pairing code it need not be human-typable, because the
  owner clicks it.
- Sessions are rows in a **new `web_sessions` table** (name from the User-Agent, created, last seen,
  revoked). Not `remote_devices`: that table feeds `remote.*`, the Remote screens, `tiers.json`
  parity and the activity ledger, and none of that should change.
- Settings → Web lists sessions with "Revoke", "Open in browser", and the switch. A revoked session's
  next request is `401 device_revoked` (same word the remote path uses) and the page shows the
  sign-in-again screen.

## 3.5 What tier it gets: full desktop reach, and what that costs

**Full reach.** Same user, same machine, loopback, and a credential only that machine can use.

The honest cost, stated for the owner:

1. **A browser page is a weaker container than WebView2.** An extension with page access, or an XSS
   in a message rendering, can drive the daemon as the owner. WebView2 has no extensions and a fixed
   origin. Mitigations are the CSP, no third-party scripts on the page, `HttpOnly` cookies, and a
   visible session list. It is still a real widening: say so in the amendment.
2. **Two named capability classes keep their own gates**, because those gates are about the
   *capability*, not the device:
   - `owner_*` and `computer_*`: the `experimental.ownerComputer` switch, a per-conversation
     approval card, an attended conversation, the 5-minute grant, and the indicator bars [V]
     `AGENTS.md` 14 November amendment. The conversation bar would show; the **floating companion
     pill cannot exist in a tab**. Options: (a) allow with the bar only, (b) refuse grants started
     from a web session. **Owner decision.**
   - Vault: the page never receives a value (the daemon types it), but `vault.reveal` (if shown)
     would put a value on a web page. **Recommendation: keep reveal desktop-only.** **Owner decision.**
3. **The terminal is not there yet.** Retinue's PTY belongs to the native shell, accepts only the main
   window [V] `src-tauri/src/pty.rs:1-5, 25, 161`. Phase 1 hides the dock with an honest
   sentence. Parity later means a **daemon-side PTY** with the same restrictions (fixed shell list,
   project-scoped cwd, no transcript on disk) — T3's shape [V] `apps/server/src/terminal/Manager.ts`.
4. **Open-in-editor and reveal-in-explorer disappear.** They are `shell` commands on Windows [V]
   `tauri.ts:152-171`. T3 can do them from a browser only because the *server* launches the editor
   [V] `apps/server/src/ws.ts:3206`. Moving that into the daemon is possible later; not phase 1.
5. **Dialogs become downloads and uploads.** Save-as → `Blob` download; open → `<input type=file>`.
   Backup import/export and diagnostics are already "daemon writes the bytes, shell picks the path"
   [V] `tauri.ts:101-145`, so the daemon half exists; the browser half is a download.

## 3.6 When the desktop app is closed

Important for the owner's expectation of "run it from a browser". Today the daemon is a child of the
shell and **exits with it** (parent watchdog) [V] `references/architecture.md:15`. So a Retinue Web
tab works only while the app normally runs; closing the app takes the daemon and the page down.

T3 has the same shape and says so in its own docs: *"closing the desktop app's last window stops its
local server—use the background service for unattended access"* [V]
`docs/user/remote-access.md:9`.

Options, in order of cost:

1. **Phase 1: say it.** The Web page states that the tab needs the desktop app running. Honest, small.
2. **Later: a background daemon.** `retinued` already runs headless on Linux [V] `AGENTS.md`
   17 November; a Windows background service (a scheduled task, as T3 does [V]
   `docs/user/background-service.md:39-45`) would let the page outlive the window. That is its own
   lane and its own amendment.
3. Never: a second daemon instance competing for the same SQLite file. The data folder is designed
   for one writer; do not run two.

## 3.7 Reaching it from other devices later

Deliberately out of scope, and already answered by what exists:

- Another device reaches this host through **Remote** (Tailscale or Native), at a tier it approves
  [V] `AGENTS.md` 17 October amendment. That is the phone client, not the full window.
- A future "full window from my laptop" is a *different* decision: it would need the web bundle
  served over the Remote gateway's HTTPS at full reach, i.e. exactly the `browser-local` hole this
  design refuses to punch. If the owner wants it, it deserves its own amendment and threat rows
  ("a paired device with desktop reach"), not a quiet widening of `tiers.json`.
- **Do not** add `web.*` to `tiers.json` at all: nothing about this listener should be reachable
  through the gateway.

## 4. The frontend work

### 4.1 A web transport, to the same shape as `tauri.ts`

`apps/desktop/src/web/webTransport.ts`, aliased over `../tauri` by the web build — the preview's own
mechanism [V] `vite.preview.config.ts:18-25`, and the remote build's [V]
`vite.remote.config.ts:126-134`. There is already a template for "reimplement the whole `tauri.ts`
surface without Tauri": `src/remote/remoteTauri.ts` (21 kB), with `remoteTauri.parity.test.ts`
pinning that the phone build exports every name the window imports, by parsing both sources [V]
`remoteTauri.parity.test.ts:1-35` — its `exportedNames()` is reusable for the web build as-is.

What it must do:

- `rpc(method, params)` → `fetch('/v1/rpc', { method: 'POST', credentials: 'same-origin', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ v: 1, id, method, params }) })`,
  then the same envelope checks the shell does (`v`/`id` match, `ok`, else `code: message`) [V]
  `src-tauri/src/lib.rs:641-651`. A `401` means signed out: surface it as the sign-in screen, not a
  generic error.
- Events → `new WebSocket('ws://' + location.host + '/v1/events')`, send the hello frame
  `{v:1, afterSequence}` and resume from the last sequence, reconnect with backoff exactly as the
  Rust loop does today [V] `lib.rs:1176-1240`. Fan out to `listenForDaemonEvents` subscribers.
  `check-architecture` forbids the UI opening its own socket outside the transport seam; this module
  *is* the seam [V] `docs/reference/invariants.md` ("Production code never imports the preview
  harness, and never opens its own WebSocket outside the transport seam").
- Native-only exports become the same refusing stubs `remoteTauri.ts` already returns [V]
  `02-retinue-today.md` §5.1's "Hide" rows.
- `fetchSnapshot()`, `runtimeModels()` etc. need no change — they go through `rpc`.

### 4.2 `platform.ts` gains a web profile

```ts
export type PlatformKind = 'desktop' | 'preview' | 'web' | 'browser'
export const WEB_PLATFORM: PlatformCapabilities = { ...BROWSER_PLATFORM, kind: 'web' }
```

Everything else already reads `platform.*` for the screens that must change [V]
`SettingsSheet.tsx:616-629, 657, 828, 893`, `App.tsx:3255, 3304, 3444`, `ProfileMenu.tsx:138`,
`SessionRail.tsx:181-230`. `SessionRail.tsx:230` hides the "What it can reach" card for
`kind === 'browser'`; with `'web'` it can show a deliberately reduced card rather than nothing.

### 4.3 The one refactor that cannot be skipped

`inDesktop` is `isTauri()` [V] `tauri.ts:17`, and 27 of its uses in `App.tsx` are **daemon** work:
snapshot fetch, event listeners, settings hydration, dictation status, keep-awake, project search
[V] `02-retinue-today.md` §4. In a browser `isTauri()` is false, so every one of them returns early
and the window sits on "disconnected" even with a perfect listener behind it.

So: add one boolean — `hasDaemon` (desktop `true`, web `true`, preview `false`) — and move the
daemon-side guards to it. Keep `inDesktop` only where "a Tauri shell exists" is the actual question.
This is the sentence `verification.md:97` already wrote: *"separation of daemon connectivity from
`inDesktop` guards"* [V].

**Sequencing risk worth naming now:** the backend can be finished and completely invisible until
this refactor lands. Plan them together, not in two waves.

### 4.4 Screens that change

| Screen | Change | Mechanism already present |
|---|---|---|
| Settings → Web (new) | switch, "Open in browser", session list, Revoke | modelled on the Remote page's device list |
| Settings → Startup | already hidden when `!autostart` | `SettingsSheet.tsx:625` [V] |
| Settings → Companion tab | already hidden when `!companion` | `SettingsSheet.tsx:616` [V] |
| Settings → Editor | already hidden when `!editor` | `SettingsSheet.tsx:657` [V] |
| Settings → About / Updates | already hidden when `!updater` | `SettingsSheet.tsx:828, 893` [V] |
| Conversation · terminal dock | hidden with "The terminal is available in the desktop app." | `platform.kind === 'web'` |
| Conversation · files | "Open in editor"/"Reveal" hidden; copy path kept (daemon resolves it) | `platform.editor` [V] `SessionRail.tsx:181-211` |
| Composer · attachments | browser `File` upload → new daemon upload route; no path from the page | new |
| Notifications | Web Notifications API; no taskbar badge | `platform.notifications === 'web'` [V] `platform.ts:54` |
| Launch intro | plays (it is a daemon-connected app) | switch `App.tsx:335` to `hasDaemon` |
| Title bar / quit | no tray, no Quit item; tab close is the gesture | `platform.tray` [V] `ProfileMenu.tsx:138` |
| Demo coverage | a `?web` flag in the preview calling `setPlatform({kind:'web'})`, and demo entries for the new states | `setPlatform` exists [V] `platform.ts:81`; the demo rule is `AGENTS.md` 21 November |

### 4.5 The build

A third config, `vite.web.config.ts`, following `vite.remote.config.ts` [V]:

```ts
build: { outDir: 'dist-web', emptyOutDir: true, target: 'es2022',
         rollupOptions: { input: { web: 'index.html' } } }
resolve.alias: '../tauri'               -> src/web/webTransport.ts
               '../desktopIntegrations' -> src/web/webDesktopIntegrations.ts
               '@tauri-apps/*'          -> src/web/webTauriStub.ts
plugins: reactWithCompiler(), forbidNativeMarkers()   // copied from vite.remote.config.ts:86-103
```

- **Same `index.html`**, different alias: 1:1 by construction. A separate entry file would let the
  two drift.
- `forbidNativeMarkers` fails the build if `@tauri-apps`, `__TAURI` or `__TAURI_INTERNALS__` reaches
  the output [V] `vite.remote.config.ts:86-103`. Keep that gate.
- Output ships as a Tauri resource (`web-ui/`), beside `remote-web/` [V]
  `src-tauri/tauri.conf.json:49`; the shell resolves the folder and passes it as
  `RETINUE_REMOTE_WEB_DIR` [V] `src-tauri/src/lib.rs:508-517`, so `web-ui` → `RETINUE_WEB_UI_DIR` is
  the same three lines, and the daemon reads it the way `remote/web.rs:1153-1170` already does.
- **For headless Linux and a daemon-only install**, the bundle must also exist without the desktop
  app. Prefer **embedding it in the daemon binary** (`include_bytes!` of a directory walk, the way
  `docs/library/content` is embedded with `include_str!`) over generating a manifest in `build.rs` —
  the build script cannot be re-run on the owner's PC (Smart App Control refuses a fresh build-script
  exe) [V] `references/verification.md:181`. Size cost: `dist-remote` is ~1.45 MB [V]
  `verification.md:186`; `dist-web` will be a few MB, acceptable.

## 5. Threat-model rows (to add as `docs/remote/THREAT_MODEL.md` §26, same table style as §16)

| Risk | What stops it |
|---|---|
| The daemon capability reaching page JavaScript | It never does. The web listener authenticates a cookie and calls `dispatch()` in-process, as the gateway does; the page's transport has no capability to send. |
| A page on another site driving the listener (CSRF) | The cookie is `SameSite=Strict`; state-changing methods and the socket upgrade must carry an accepted `Origin`; `Sec-Fetch-Site: cross-site`/`same-site` is refused; there is no CORS header at all. |
| A hostile name resolving to 127.0.0.1 (DNS rebinding) | `Host` must be `127.0.0.1:<port>` or `localhost:<port>`, on every route including static files. |
| A sign-in link left in history, a screenshot or a paste | One use, five minutes, 256 bits, stored as a SHA-256 only; it is in the URL fragment so it never reaches the server in a request line or a `Referer`; the page strips it before anything else runs. The session it creates is listed and revocable. |
| Another local process using the port | Loopback bind only, and the cookie (not the port) is the credential. The link is printed only in the app or the CLI, never logged, and the abuse limit applies to `/web/signin` and the static files. |
| A browser tab left open on a shared PC | Sessions are rows with a name, created and last-seen times; Settings → Web revokes one at once (`401 device_revoked`); idle expiry applies. |
| A page with desktop reach: an extension or an XSS | The page carries no capability, no third-party script and no CORS; the CSP limits where it can load from and connect to; `HttpOnly` keeps the cookie out of script; every change the page can make is what the owner at the desktop could make, and it is in the daemon's own events. This is a real widening of what one XSS costs — say so in the amendment. |
| `owner_*` / `computer_*` grants started from a tab | The switch, the per-conversation card, the attended rule and the 5-minute grant are unchanged; the conversation bar shows, but the floating companion pill cannot exist in a tab, so a grant started in a web session is either barred or bar-only — **owner decision**. |
| A vault value rendered into a web page | The page never receives values; the daemon types them. `vault.reveal` stays desktop-only unless the owner decides otherwise. |
| An attachment path from the page reaching the filesystem | The web upload route takes bytes with a size cap and a type check and names the file itself; no page-supplied path is opened. |
| A terminal in a tab | Not built in phase 1. If built, the daemon owns the PTY with the native shell's present restrictions: a fixed shell list, a project-scoped cwd, no transcript on disk. |
| A stale bundle after an update | `index.html` is `no-cache`, hashed assets immutable, and the page compares its build id with `daemon.health`'s version and offers a reload. |
| The listener being reachable from another machine | It binds `127.0.0.1` and is never bound wide, whatever Remote's method is. Other devices use Remote, at a tier, as today. |

## 5.1 The amendment the owner must approve

Drafted as a candidate for `AGENTS.md`, entitled **Retinue Web: the main window in a local browser
(28 November 2026)**. It amends the 17 October Remote amendment's "The daemon API is unchanged… its
listeners stay on `127.0.0.1`, protected by the capability" for this path only:

> **Retinue Web is the main window, served by the daemon to a browser on the same machine.** It is a
> second loopback listener, off until the owner turns it on, bound to `127.0.0.1` and never wide. It
> serves the same bundle the desktop window runs and calls `dispatch()` in-process. A browser signs
> in with a one-time link (one use, five minutes, in the URL fragment, never logged) and holds an
> `HttpOnly; SameSite=Strict` session cookie; the daemon capability is never sent to the page. The
> page's reach is the owner's reach at that machine: the whole dispatch, as the desktop window has.
> It is **not** a Remote device: it adds no `tiers.json` rows, is not reachable through the gateway,
> and cannot be used from another machine. `owner_*` and `computer_*` keep their switch, their card,
> their attended rule and their grant. The listener and the bundle are the only additions; the
> desktop API, the gateway and every remote rule are unchanged.

## 5.2 What contradicts the backend lane's starting point

The Director says an Ada lane is starting from: *a loopback web listener in the daemon that serves
the main UI and signs a browser in with a one-time link and a cookie*. That matches this design. The
five places it could still go wrong:

1. **Do not route through `tiers.json` or `remote_devices`.** Full reach needs `dispatch()`; the
   policy table is for devices. Use a separate `web_sessions` table so Remote's screens, parity tests
   and invariants keep meaning what they mean.
2. **Do not add a `browser-local` device kind** [V] `remote/remoteTransport.ts:39`. It invites the
   `never` wall and blurs "Remote" with "this machine".
3. **Do not use `build.rs`** to embed the bundle (Smart App Control refuses a fresh build-script exe
   on the owner's PC) [V] `references/verification.md:181`. `include_bytes!`, or a folder beside the
   binary as `RETINUE_REMOTE_WEB_DIR` does.
4. **Do not hard-code `Secure` on the cookie for plain loopback**, and do not use the `__Host-`
   prefix unless the listener is HTTPS; match T3 (`Secure` only on an HTTPS request) [V]
   `apps/server/src/auth/http.ts:216-221`.
5. **The backend alone is invisible.** Until `hasDaemon` replaces the daemon-side `inDesktop` guards
   in `App.tsx` (§4.3), the page will load, sign in, and show nothing. Land the two together or in
   the same wave.
