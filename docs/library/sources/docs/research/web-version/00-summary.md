# 00 — Summary: Can Retinue have a web version like T3's? Yes, one way

28 November 2026. Evidence in `01-t3-web.md` (T3), `02-retinue-today.md` (Retinue today),
`03-design.md` (the design, the build, the threat rows).

## What T3 does, in one paragraph

T3 Code has no separate web server: the **server that runs the agents also serves the React
bundle** on `127.0.0.1:3773`, and the desktop app is a thin Electron shell that loads *the same
built files* from disk over a `t3code://app` scheme and adds `window.desktopBridge` [V]
`01-t3-web.md` §2, §6. (Their hosted `app.t3.codes` is that same bundle pointed at a remote
environment [V] `docs/user/remote-access.md:3`.) A browser opens the server's origin and signs in with
a one-time pairing link
whose token sits in the URL **fragment**, exchanged for a 30-day `HttpOnly; SameSite=Lax` session
cookie; `Origin`, `Sec-Fetch-Site` and `Host` are checked, and there is no credentialed wildcard CORS
[V] §4, §5. The same page runs unchanged: anything native is a guarded fallback (folder picker → no
dialog; notifications → the Web API; folder drop → refused), and terminal, editor, git and files are
**server** features so they work in a browser [V] §6.

## What Retinue has

- The window reaches the daemon **only** through Tauri: `daemon_rpc` → `POST /v1/rpc` with the
  capability as a bearer; events through `daemon_events_start` [V] `02-retinue-today.md` §1.
  The capability never enters page JavaScript [V] §2.
- The browser preview is fixtures, not a client [V] `verification.md:97`.
- The remote gateway already serves a **restricted** browser app (`dist-remote`) from a manifest with
  a `HttpOnly; Secure; SameSite=Strict` cookie and a single policy table [V] §7.
- 88 native exports in `tauri.ts`; roughly half are OS-shell work a browser must hide, half are
  daemon work that can be rerouted [V] §5.

## Recommendation

**Add a second loopback listener to `retinued` that serves the main bundle to a browser on this
machine, signs it in with a one-time link and an `HttpOnly` cookie, and calls `dispatch()`
in-process — never through `tiers.json`, never with the capability in the page.** Reuse the remote
gateway's proven pieces (static manifest, origin checks, cookie helpers, abuse limit) and its table
for nothing. Full desktop reach is right because the browser is the owner at the owner's machine over
loopback, the same trust the WebView2 window already has; the cost is that an XSS or an extension now
has that reach, which the amendment must say out loud.

Front end: a `webTransport.ts` aliased over `../tauri` by a third Vite config that reuses
`index.html`, a `WEB_PLATFORM` profile in `transport/platform.ts`, and one new `hasDaemon` boolean
replacing the daemon-side `inDesktop` guards.

## Why not the two obvious alternatives

| Option | Verdict | Reason |
|---|---|---|
| Open the existing remote gateway to a new `browser-local` device kind | **No** | Full parity needs the 229 of 314 methods that are `never` (`settings.set`, `agent.*`, `vault.reveal`, …). Punching them makes `tiers.json` stop meaning "what a device may do", which is the invariant the parity tests protect [V] `02-retinue-today.md` §7, `docs/reference/invariants.md`. |
| Hand the page a capability token | **No** | `verification.md:97` and the 17 October amendment forbid it in as many words; a capability cannot be scoped or revoked per browser. |
| Make the desktop a browser of the local server (T3 exactly) | **Not now** | Correct end state, but it moves the terminal, editor, updates, speech, windows and the supervisor across the boundary — most of 88 exports and 73 commands. Revisit after the listener is proven. |

## Owner decisions needed

1. **Approve the amendment** (drafted in `03-design.md` §5.1). It adds one off-by-default loopback
   listener whose page has the owner's full reach. Without it the lane has no ruling to build on.
2. **`owner_*` / `computer_*` from a tab.** The conversation bar can show; the floating companion pill
   cannot exist in a browser. Choose: allow with the bar only, or refuse grants started from a web
   session.
3. **Vault reveal in a browser.** Recommendation: keep it desktop-only. Confirm.
4. **Default state and port.** Recommendation: `web.enabled` off, port **48622**, opened by a button
   in Settings → Web or `retinued web`.
5. **Terminal parity.** Accept "not in phase 1, hidden with an honest sentence and added later as a
   daemon PTY", or make the PTY part of the first wave.
6. **Whether the bundle is embedded in the daemon** (works on a headless Linux host and without the
   desktop app, a few MB larger) or only shipped with the desktop app. Recommendation: embed.
7. **Accept that a tab needs the desktop app running** in phase 1 (`03-design.md` §3.6). A browser
   that survives closing the app needs a background daemon, which is its own lane.

## Top risks

| Risk | Why it matters | Mitigation |
|---|---|---|
| **The backend lands and nothing shows** | 27 daemon-side `inDesktop` guards in `App.tsx` return early in a browser, so the page signs in and sits on "disconnected" | Ship `hasDaemon` in the same wave; write a mounted test that mounts `App` with the web transport |
| **"Run it from a browser" turns out to mean "without the app open"** | The daemon exits with the shell today, so the tab dies with the app [V] `references/architecture.md:15` | State it in phase 1; a background daemon is a separate lane |
| **Full reach is a real widening** | Any extension or XSS in the page can drive the daemon as the owner | CSP, no third-party scripts, `HttpOnly`, no capability in JS, visible revocable session list; say it in the amendment |
| **Sign-in link leakage** | It is in the address bar and browser history | Fragment (never a request line or `Referer`), single use, five minutes, works only from loopback, session revocable |
| **Two sessions tables drift** | Remote and Web authenticate similarly and someone will "simplify" them into one | Keep `web_sessions` separate; a test that `tiers.json` has no `web.*` row |
| **Headless build constraint** | `crates/retinue-daemon/build.rs` cannot be re-run on the owner's PC (Smart App Control blocks the fresh build script) | `include_bytes!`, never a build-script manifest [V] `references/verification.md:181` |
| **A third bundle drifts from the app** | A separate entry file would fork the UI | Same `index.html`, alias only; `forbidNativeMarkers` gate; a parity test that the web build exports every `tauri.ts` name |

## Files

- `docs/research/web-version/01-t3-web.md` — how T3 serves and authenticates its web app, cited.
- `docs/research/web-version/02-retinue-today.md` — the five existing paths, the capability rule, the
  88-function native inventory, and why the remote gateway cannot be opened up.
- `docs/research/web-version/03-design.md` — the listener, the sign-in, the reach, the frontend work,
  the build, and the threat-model rows and amendment.
