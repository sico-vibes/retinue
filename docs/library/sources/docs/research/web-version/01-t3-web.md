# 01 — How T3 Code serves its web app

Researched 28 November 2026 against `C:/Users/Sico Vibes/Desktop/DevCN/_research/t3code` at
`0941856` (28 Nov 2026). Claims marked [V] were read in the clone (file:line cited); [I] is
inference.

## 1. Short answer

T3 Code has no separate "web server" product. **The same Node server process that runs the agents
also serves the React bundle over HTTP, and the desktop app is a thin Electron shell that loads that
same bundle from disk.** A browser reaches the full app by opening the server's own origin and
signing in with a one-time pairing link that becomes a session cookie. [V]

```
browser ──HTTP/WS, cookie──┐
                           ├─► t3 server (node) ─► provider CLIs, git, PTY, editor
Electron renderer ──HTTP/WS, bearer token (from preload)──┘
        └── loads the same apps/web/dist from t3code://app
```

## 2. Who serves the bundle

| Question | Answer | Evidence |
|---|---|---|
| Who serves it | The server process itself (`apps/server`), as static files with SPA fallback | `apps/server/src/http.ts:690-800` [V] |
| From where | `config.staticDir`, else `resolveStaticDir()`: the packaged `client/` folder beside the server, else the monorepo's `apps/web/dist` | `apps/server/src/config.ts:282-301` [V] |
| SPA fallback | A path with no extension resolves to `index.html`; a missing file falls back to `index.html` | `http.ts:750-765` [V] |
| Caching | `assets/<name>-<hash>.js` gets `public, max-age=31536000, immutable`; everything else `no-cache`; weak ETag/Last-Modified for non-HTML | `http.ts:770-791` [V] |
| Path traversal | Rejected before opening (`..`, NUL, outside root) | `http.ts:728-748` [V] |
| Dev mode | A loopback page request is 302-redirected to `config.devUrl` (Vite); the Vite dev build proxies the API | `http.ts:699-707` [V] |

Note the packaging trick: the server's own build copies the web output to `client/`, so
`t3 serve` from a global install serves the UI with no extra process. [V] (`config.ts:284-291`)

## 3. Address and port

- Default port **3773** (`DEFAULT_PORT`) [V] `apps/server/src/config.ts:30`.
- New servers and the installed background service bind **loopback only**
  (`T3CODE_HOST`/`T3CODE_LAN` override; `t3 up --lan` sets LAN mode) [V]
  `docs/user/background-service.md:23-25`.
- When bound wide, the server closes any connection whose two ends are not both on a private
  network (loopback, RFC1918/CGNAT, not link-local), and logs that at most once a minute [V]
  `apps/server/src/startupAccess.ts:82-126`.
- The startup URL names the address actually bound, not `localhost`, because the other address
  family may not be listening [V] `startupAccess.ts:140-147`.

## 4. How a browser authenticates

**A one-time pairing link, then an `HttpOnly` cookie.**

1. The host mints a credential: `POST /pair` style link built as
   `<origin>/pair#token=<credential>` — the token is in the **hash**, so it never reaches the
   server in the request line and never appears in a `Referer`. [V]
   `apps/server/src/startupAccess.ts:222-228`, `packages/shared/src/remote.ts:148-174`
2. The web app reads the hash, **strips it from the URL**, and posts it once. [V]
   `apps/web/src/components/auth/PairingRouteSurface.tsx:81-89`
3. The server checks the credential, issues a session, and sets a cookie: `httpOnly: true`,
   `path: "/"`, `sameSite: "lax"`, `secure` only when the request was HTTPS; `expires` from the
   session's expiry. [V] `apps/server/src/auth/http.ts:216-241`
4. Cookie name is `t3_session` plus a per-instance suffix, because "cookies span ports" [V]
   `apps/server/src/auth/utils.ts` (`SESSION_COOKIE_NAME`, `resolveSessionCookieName`).
5. Session lifetime is 30 days by default [V] `apps/server/src/auth/SessionStore.ts:492`; the docs
   say a session unused for 30 days must re-pair [V] `docs/user/remote-access.md:26`.
6. The credential can also be sent as `Authorization: Bearer` or a DPoP token — used by the
   desktop renderer and by native/CLI clients, not by a plain browser. [V]
   `apps/server/src/auth/EnvironmentAuth.ts:760-786`
7. Revoke and list: Settings → Sharing & access, or `t3 auth session list` / `session revoke`,
   plus `t3 auth pairing create` to mint links on demand [V] `docs/user/remote-access.md:89-93`,
   `apps/server/src/cli/auth.ts`.

Sign-in link sources on a host:

- `t3` / `t3 start` — foreground server, opens the browser [V] `docs/user/cli.md:11-12`
- `t3 serve` — no browser; prints connection string, token, pairing URL and a terminal QR [V]
  `apps/server/src/cli/server.ts:83-97`, `startupAccess.ts:252-292`
- `t3 up` — sets up Remote + background service, prints/reuses a sign-in link [V]
  `docs/user/remote-access.md:10`
- the background service prints only the address and says `Run t3 pair` (its output is a log file)
  [V] `startupAccess.ts:298-310`

## 5. Origin / CSRF

- A cookie-authenticated request must satisfy `isBrowserOriginAllowed`: no `Origin` is allowed
  (same-origin reads and non-browser clients); otherwise `Sec-Fetch-Site: same-origin`, a trusted
  app origin (`t3code://app`), or an `Origin` host equal to `Host`/`X-Forwarded-Host`. [V]
  `apps/server/src/auth/EnvironmentAuth.ts:798-819`
- Cookie credentials are additionally refused when that check fails, with the diagnostic "Browser
  sessions are only accepted from the app's own origin" — because cookies span ports. [V]
  `EnvironmentAuth.ts:877-901`; test `EnvironmentAuth.test.ts:963-993` (a cookie at another port
  on the same host is refused; `Origin: null` is refused).
- CORS is **not** wildcard-credentialed. Packaged builds use a non-credentialed wildcard for the
  API; when a dev URL exists, credentialed CORS is limited to the Vite origin plus the desktop
  renderer origins (`t3code://app`, `t3code-dev://app`). `/mcp` is excluded. [V]
  `apps/server/src/http.ts:315-354`, `apps/server/src/httpCors.ts:3-16`.
- Every API route has a 1 MiB body cap by default; routes can raise it [V] `http.ts:289-292`.

## 6. Why it is the same app as the desktop one

- One React app: `apps/web`. The desktop app is Electron with a preload that installs
  `window.desktopBridge`, and loads the **same built files** from disk over a privileged custom
  scheme `t3code://app` (with its own CSP), or proxies to the Vite dev server in dev. [V]
  `apps/desktop/src/electron/ElectronProtocol.ts:15, 110-136, 210-242`
- Detection is one line: `isElectron = typeof window !== "undefined" && window.desktopBridge !== undefined`
  [V] `apps/web/src/env.ts:2`
- The bridge is a typed interface (`DesktopBridge`, ~130 members) covering branding, window
  controls, zoom, notifications badge, OS locale, client settings, SSH environments, SnapShot
  capture, updates, CLI install, menus, media reads, and the local environment bootstrap. [V]
  `packages/contracts/src/ipc.ts:1112-1249`
- On desktop the renderer talks to the server at `127.0.0.1:<port>` with a **bearer token** from
  the preload (`getLocalEnvironmentBearerToken`) [V] `apps/web/src/environments/primary/target.ts:241-271`,
  `packages/contracts/src/ipc.ts:1145`.
- In a browser the "primary environment" is simply `window.location.origin`, so the same code uses
  the cookie automatically. Resolution order is desktop-managed → configured (`VITE_HTTP_URL`) →
  window origin. [V] `target.ts:186-303`
- Everything the browser cannot do is a guarded fallback, not a fork:

| Missing native part | Web behaviour | Evidence |
|---|---|---|
| Folder picker | `dialogs.pickFolder` returns `null` when there is no bridge | `apps/web/src/localApi.ts:19-23` [V] |
| Open external link | `window.open(url, "_blank", "noopener,noreferrer")` for http(s) only | `localApi.ts:28-40` [V] |
| Native context menu | DOM fallback menu with explicit dismissal | `localApi.ts:51-68` [V] |
| Client settings | `localStorage` instead of the main process | `localApi.ts:69-82` [V] |
| Notifications | Browser `new Notification(...)` and `Notification.requestPermission()`; badge via bridge only | `apps/web/src/components/ThreadNotificationCoordinator.tsx:213`, `apps/web/src/threadNotifications.ts:42-81` [V] |
| File drop of a folder | `folderDrop` refuses a folder path unless it is the desktop renderer | `apps/web/src/components/chat/folderDrop.ts:14-35` [V] |
| Terminal | **Works in the browser**: PTY is on the server (`node-pty`), streamed over the socket | `apps/server/src/terminal/Manager.ts`, `NodePtyAdapter.ts` [V] |
| Open in editor | **Works in the browser**: `shell.openInEditor` is a server method that launches the editor on the host | `apps/server/src/ws.ts:3206` [V] |
| Tray / global shortcuts / window state | Desktop only; simply absent in web | `apps/web/src/keybindings.ts:49,80` [V] |

The strategic point: T3 moved terminal, editor, git and file operations **into the server**, so the
browser is a first-class client. Only OS-shell things stay native.

## 7. How `t3` starts it

| Command | What it does | Evidence |
|---|---|---|
| `t3 [path]` / `t3 start` | Foreground server, opens the browser | `docs/user/cli.md:11`, `apps/server/src/cli/server.ts:53-78` [V] |
| `t3 serve` | Foreground, prints pairing details, no browser | `cli/server.ts:83-97` [V] |
| `t3 up` | Interactive: T3 Connect and/or LAN + background service | `docs/user/remote-access.md:10` [V] |
| `t3 service install` / `restart` | Per-user background service (systemd/launchd/Task Scheduler) | `docs/user/background-service.md:7-21` [V] |
| `t3 pair` | Mint a one-time pairing URL + QR for a running server | `docs/user/cli.md:17`, `apps/server/src/cli/pair.ts:540-620` [V] |
| `t3 status [--json]` | How other devices reach this host | `docs/user/cli.md:16` [V] |

Startup decides the presentation: `browser` opens a tab and announces the pairing URL; `headless`
prints connection string, token, pairing URL and QR. A desktop-launched server does neither (the
Electron window is the client). [V] `apps/server/src/serverRuntimeStartup.ts:641-652`

## 8. Reaching it from other devices

Three routes, all to the same server and the same bundle:

- **LAN / private network**: `t3 up --lan`, then `t3 pair` prints a `http://<lan-ip>:3773/pair#token=…`
  URL. Plain HTTP on a LAN is warned about (anyone on the network can read the token). [V]
  `startupAccess.ts:259-265`, `docs/user/remote-access.md:21-26`
- **Tailscale HTTPS**: `t3 serve --tailscale-serve` or Settings → Tailscale HTTPS; required for the
  *hosted* web app, because it needs an HTTPS endpoint. [V] `docs/user/remote-access.md:32-37`
- **T3 Connect** (their relay): sign in on the host, then any signed-in device picks the
  environment; optional per-device approval codes. Hosts: 3 free, 10 Pro, 100 Premier. [V]
  `docs/user/remote-access.md:5-19`

Also: browser sessions are per-device rows (name, kind, scopes, last seen) and can be revoked; a
scoped token can be issued to restrict a client (`orchestration:read`, `filesystem:write`,
`terminal:operate`, …). [V] `docs/user/remote-access.md:89-93`

## 9. What this costs T3

- The server is the security boundary for the browser, so it must carry CSRF, cookies, sessions,
  rate limits and scopes itself. That is most of `apps/server/src/auth/` (≈14 files, several
  thousand lines with tests). [V] directory listing + `EnvironmentAuth.ts` (73 kB).
- A local browser and a remote phone use the **same** authentication path. T3 pays for the remote
  case once and the local case comes free. [I]
- Because the bundle is served from the same origin as the API, there is no CORS problem in the
  normal case and no token in page JavaScript. [V] (`target.ts:295-303` window origin)
