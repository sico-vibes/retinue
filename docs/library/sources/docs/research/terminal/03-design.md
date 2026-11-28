# 03 — The design: a daemon-owned terminal for Retinue

Written 28 November 2026. Builds on `01-t3-terminal.md` (T3's shape) and `02-retinue-today.md`
(Retinue's). [V] cites a file that was read; [I] is inference or a proposal.

Goal, as asked: *"Research how T3 Code does terminal support and adapt it to Retinue so we can
support terminal as well."* The terminal must work in the desktop window, in the new Retinue Web tab
on the same machine, and on Linux, from one implementation.

## 3.1 Where the PTY runs: the daemon

T3 puts the PTY in its server because both of its clients reach the server [V] `01-t3-terminal.md`
§1. Retinue has the same shape once the web listener exists: the window reaches `retinued` through
the shell's `daemon_rpc`, a tab reaches it through the new loopback listener, and the phone reaches
it through the gateway. **`retinued` is the only process all three can reach**, and today it is the
only one that cannot start a shell.

What the move buys, in order of value:

1. **A tab can have a terminal at all.** No tab can call Tauri; the PTY must be behind a
   daemon method [V] `02-retinue-today.md` §4.
2. **One implementation for Windows and Linux.** `pty.rs` is 681 lines that duplicate the shell
   picker, the UTF-8 decoder, the coalescer and the tree-kill that the daemon would need anyway.
3. **Two viewers, one PTY.** Desktop and tab on the same conversation can watch the same shell
   (T3 sizes the PTY to its smallest viewer [V] `Manager.ts:200-202`); today the second window is
   refused outright [V] `pty.rs:157-163`.
4. **Attribution in the preview tab.** `preview.servers` cannot attribute a dock shell today and the
   contract names exactly this gap [V] `ipc-contract.md:836`; a daemon-spawned shell is in the
   conversation's process tree by construction.

What it does not buy: **lifetime**. The daemon is a child of the shell and exits with it [V]
`.claude/skills/retinue-development/references/architecture.md:15`, so a shell still dies with the
app. That is unchanged behaviour, and it is why "no transcript on disk" still costs nothing on a
normal restart of the app.

**Crate choice.** `portable-pty 0.9` — already a dependency of the desktop crate and shipped today
[V] `apps/desktop/src-tauri/Cargo.toml:19`, `Cargo.lock:4292-4294`. MIT, upstream `wezterm/pty`,
no `build.rs`, ConPTY loaded from `kernel32.dll` at runtime, `openpty` on Unix [V] `01` §2.

| Option | Licence | Latest / downloads | Windows | Verdict |
|---|---|---|---|---|
| `portable-pty` 0.9 | MIT | 0.9.0, 2025-02-11, 32.6 M [V crates.io API] | ConPTY | **Recommended**: already in the tree and proven in `pty.rs` |
| `conpty` 0.7 | MIT | 0.7.0, 2024-09-23 [V crates.io API] | ConPTY only | Duplicates a dependency we already carry |
| `pty-process` 0.5.4 | MIT | 2026-10-19 [V crates.io API] | none [I] | Unix-only, so it cannot serve the Windows half |
| `windows-sys` + `nix::pty` by hand | — | — | ConPTY calls | Most control, ~400 lines of unsafe to own; no |

**Smart App Control.** `portable-pty` adds no build script (`build.rs` absent in the crate, [V]) and
the daemon already has one of its own (`embed-resource`, for the version resource) [V]
`crates/retinue-daemon/Cargo.toml` `[build-dependencies]`, so the build-script set does not grow.
The owner's PC had SAC turned off for development on 22 November 2026 [V]
`.claude/skills/retinue-development/references/verification.md:7`, and this lane adds nothing that
would trip it if it came back.

**Files.** A new module `crates/retinue-daemon/src/terminal.rs`, in the style of `preview.rs`,
`computer.rs` and `console.rs` (one feature, one file). **Not** a new crate: a new crate would need a
row in the architecture table [V] `scripts/check-architecture.mjs:21-22`, `:218-221`.

## 3.2 Transport: live-only frames on the socket the page already has

Three facts decide this.

1. **Every event is persisted and globally sequenced** [V] `docs/ipc-contract.md:67`. At 60 frames a
   second, a terminal would write to SQLite continuously and push every other event out of the
   replay window.
2. **The remote gateway subscribes to the same channel** [V] `crates/retinue-daemon/src/remote/web.rs:1038`,
   so an event on that channel reaches a paired phone, which is the one thing this feature must not do.
3. **A lagged subscriber drops its socket** [V] `crates/retinue-daemon/src/main.rs:6779-6782`, so
   even a short burst of output could force a snapshot refetch in the window.

So terminal traffic gets **its own broadcast channel** (`AppState.terminal_frames`, capacity 256) and
its own envelope, sent on the existing `/v1/events` socket:

```json
{"v":1,"eventId":"tl_<terminalId>_<seq>","sequence":<current global sequence>,
 "timestamp":"…","type":"terminal.output","live":true,
 "payload":{"id":"term-3","seq":41,"data":"…"}}
```

- `live: true` marks a frame that is not in the replay window and must not be counted in the cursor.
- The envelope keeps the shape the shell's bridge already parses (`DaemonEvent` with `v == 1`) [V]
  `apps/desktop/src-tauri/src/lib.rs:1230-1236`, and unknown types are ignored by contract [V]
  `ipc-contract.md:67` — so **no Rust change is needed for the desktop to receive frames**.
- The web tab already speaks this socket [V] `docs/research/web-version/03-design.md:77`, `:195`.
- The phone never sees a frame, because the gateway does not subscribe to the channel. That is a
  structural guarantee, not a policy in `tiers.json` — and `tiers.json` gets `never` rows anyway.

Alternatives considered:

| Option | Why not |
|---|---|
| `terminal.output` as a persisted event | DB writes at frame rate; reaches the phone; can lag the state socket (`3.2` facts) |
| A second WebSocket route `/v1/terminal` | Isolation we already get from a second channel, at the cost of a second socket in the shell bridge and a second transport in React |
| Polling `terminal.read {since}` | Latency and burst load; unusable for a shell prompt |

**Batching and pressure.** The daemon coalesces per socket: flush at 16 KiB or 8 ms, whichever comes
first (today's `pty.rs` constants [V] `pty.rs:39-40`; T3 uses 2 ms / 64 KiB [V]
`OutputProtocol.ts:143-146` — Retinue's window is the one already proven with ConPTY). While a
socket's pending output for one terminal exceeds **1 MiB**, drop the oldest frames and send one
`terminal.gap {id, from, to}`; the client answers by calling `terminal.state`, exactly T3's
overflow→resync rule [V] `OutputProtocol.ts:143`, `:242-247`. A `Lagged` receiver is treated the same
way.

## 3.3 The contract

Methods, named in the daemon's existing style (all JSON, camelCase):

| Method | Params | Result | Rules |
|---|---|---|---|
| `terminal.list` | `{sessionId?}` | `{terminals: Terminal[]}` | Live and exited-but-visible terminals |
| `terminal.open` | `{sessionId, cwd?, shell?, cols, rows}` | `{terminal: Terminal}` | `cwd` canonicalised and contained in the conversation's `projectPath`; `shell` must be one of the fixed ids; id is daemon-assigned |
| `terminal.state` | `{id}` | `{terminal, history, seq}` | The last ≤ 256 KiB of output and the grid; `seq` is the next seq the client should accept |
| `terminal.write` | `{id, data}` | `{}` | `data` ≤ 64 KiB of UTF-16, truncated at a code point boundary |
| `terminal.resize` | `{id, cols, rows}` | `{}` | 1..=500 cols, 1..=300 rows; the PTY takes the smallest attached viewer's grid |
| `terminal.close` | `{id}` | `{}` | Kills the tree; the session leaves the list |

`Terminal = {id, sessionId, projectPath, cwd, shell, cols, rows, status, pid, exitCode, startedAt}`,
`status` one of `running`, `exited`, `failed`.

Live events, and only live events:

| Type | Payload |
|---|---|
| `terminal.output` | `{id, seq, data}` — `seq` monotonic per terminal from 1 |
| `terminal.exit` | `{id, exitCode}` |
| `terminal.gap` | `{id, from, to}` — the client must call `terminal.state` |
| `terminal.changed` | `{id, status}` — opened, exited or closed |

**Invariant for the tests:** no `terminal.*` method or event may write a row to `app_events`, and no
`terminal.*` type may appear in the remote gateway's event allowlist. A daemon test asserts the first;
the `tiers.json` parity test plus a second assertion covers the second.

**Ids.** Daemon-assigned (`term-1`, `term-2`… per conversation, in the label style T3 uses) rather
than client-chosen. T3 learned why the other way is a bug: "Server lists lag and colliding ids share
a PTY" [V] `apps/web/src/components/terminal/useThreadTerminalActions.ts:88-90`.

## 3.4 Session model and lifetime

- **One PTY per tab, tabs belong to a conversation.** The dock shows the open conversation's tabs;
  switching conversation hides the others but leaves the shells running (today's dock already keeps
  its tabs while hidden [V] `TerminalDock.tsx:136-139`).
- **cwd is the conversation's project folder**, with an optional subfolder inside it, checked the way
  `pty.rs` checks it today (canonicalise, then `starts_with`, refuse UNC) [V] `pty.rs:165-221`.
- **At most 6 live per app** (today's cap [V] `pty.rs:30`); the refusal message names the number.
  Exited terminals stay listed until closed, as T3 keeps 128 inactive ones [V] `Manager.ts:129`; here
  the list is small because the cap is.
- **A shell dies when:** its tab is closed, its conversation is deleted, or the daemon exits. Closing
  the dock, switching conversation, or reloading the page does not end it.
- **Replay is raw.** `terminal.state` returns the ring's bytes, because they repaint the same screen
  the owner left. T3 only neutralises history it read back **from disk**, so a stored log cannot
  re-drive a new shell [V] `Manager.ts:1247-1260`; with no transcript (owner decision D2) that case
  cannot arise.
- **The ring is 256 KiB per terminal**, roughly T3's default client window [V] `terminal.ts:6`
  (`DEFAULT_MAX_TERMINAL_BUFFER_BYTES = 512 * 1024` folded in half for a 6-shell cap), and it costs at
  most 1.5 MiB.

## 3.5 Shells and environment

**Windows** (fixed ids; the UI sends one of them):

| id | Command | Note |
|---|---|---|
| `powershell` | `powershell.exe -NoLogo` | default, as today [V] `pty.rs:240` |
| `pwsh` | `pwsh.exe -NoLogo` | offered only when found on `PATH`; not installed on this PC [V] `Get-Command pwsh.exe` empty |
| `cmd` | `cmd.exe` | as today |
| `git-bash` | `C:\Program Files\Git\bin\bash.exe --login -i` | installed here [V] `Test-Path` true; the `--login -i` arguments are T3's [V] `Manager.ts:620-622` |
| `wsl` | — | **deferred**: `wsl.exe -l -q` lists no distribution on this PC [V], so a distro picker has nothing to pick |

**Linux**: `$SHELL` when it is an absolute path to an executable file, else `/bin/bash`, else
`/bin/sh` — and the daemon reads the login shell's `PATH` once at start (`"$SHELL" -lc 'printf %s
"$PATH"'`, 2 s cap) so a systemd-started daemon does not hand a terminal a stub `PATH`. That rule is
T3's and the Linux research already points at it [V] `docs/research/linux-desktop/01-t3-linux.md:93-96`.

**Environment, for both**: start from the daemon's own environment, remove every `RETINUE_*`
variable, `WEBVIEW2_*` and the tmux/screen/Zellij keys T3 removes [V] `Manager.ts:134-145`; set
`TERM_PROGRAM=Retinue` (and the version) on Windows, `TERM=xterm-256color` + `COLORTERM=truecolor` on
Unix; add `COLORTERM=truecolor` on Windows too, since `pwsh` is not a Windows Terminal here. No
`RETINUE_DB_PATH`, no `RETINUE_PARENT_PID`, no capability — the daemon holds the capability in
memory, never in its environment [V] `ipc-contract.md:35`.

**Child ownership**: the shell is attached to a Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) with
`retinue_process::attach_process_id` [V] `crates/retinue-process/src/lib.rs:161-215`, which needs a
variant that skips `resume_primary_thread` [V] `:167-215` — that call exists for children spawned
suspended, and a PTY child is not. On Unix the child starts in its own process group and the group is
killed.

## 3.6 The UI: what to match, what to leave

Keep `TerminalDock.tsx` and xterm 6 [V] `package.json:43-44`; change only where the data comes from.

Match, because it is cheap and the dock already has it: tabs, the shell menu, new/close, the height
drag, links through `terminalLinks`, Ctrl+C copy with a selection, the look-aware theme, live font
sizing, the exit line, the empty state.

Add:

- `terminal.state` on mount and after a `terminal.gap`, so a reloaded page or a second window paints
  the real screen.
- Tab labels `Terminal 1`, `Terminal 2` per conversation (T3's `getTerminalLabel` [V]
  `packages/shared/src/terminalLabels.ts:8-16`).
- The shell menu gains `Git Bash`, and on Linux `bash`/`zsh`/`fish` by their `$SHELL` name.
- A "another window is attached" note is **not** needed; sizes resolve silently to the smallest.

Leave, and say why in the report: split panes (UI work with no owner request yet), find-in-terminal
(T3 has none either [V] `01` §7), the Ghostty renderer (a second renderer for no user-visible gain),
and any agent-facing terminal tool.

Every new error string the dock can show goes into `ui/errorCopy.ts` and needs a demo entry, because
the coverage test enumerates those codes [V] `apps/desktop/src/preview/demoCoverage.test.ts:30-38`.

## 3.7 The same feature in three clients

| Client | How it reaches the PTY | What changes |
|---|---|---|
| Desktop window | `daemonRpc('terminal.*')` through the shell; frames on the `daemon-event` bridge [V] `tauri.ts:23`, `:326-330` | `tauri.ts` terminal block only; no `src-tauri` code for the stream |
| Web tab (local) | `POST /v1/rpc` and the tab's `/v1/events` socket, cookie-authenticated [V] `web-03` §3 | nothing beyond the shared dock; the platform seam gains `terminal: true` |
| Phone (paired) | — | `never`: rows in `tiers.json`, no subscription in the gateway |
| Headless Linux host | `console.*` only, and no terminal there in this lane | none |

`PlatformCapabilities` gains one field, `terminal: boolean` — `true` for desktop, preview and web,
`false` for the phone build [V] `apps/desktop/src/transport/platform.ts:10-59`.

## 3.8 Threat rows for `docs/remote/THREAT_MODEL.md`

New section 26, "A terminal in the app and in a browser tab (28 November 2026)". Rows in the file's
existing four-column shape.

| # | Abuse | Mitigation | Residual risk |
|---|---|---|---|
| W1 | **A page, an extension or an XSS in a web tab opens a shell: arbitrary code execution as the owner** | This is a real widening, and it is stated as such. It adds no capability *class* the tab lacks — the same cookie already reaches `session.prompt`, and every adapter runs the provider CLI as the owner [I, from the adapters' spawn path]. What the terminal takes away is the approval card in between. Guards: the page loads no third-party script and carries a CSP; the cookie is `HttpOnly; SameSite=Strict`; the socket upgrade must carry an accepted `Origin` and `Sec-Fetch-Site` must not be cross-site [V] `web-03` §3, `:281-287`; every live shell is listed in Settings with one switch that ends all of them | An XSS in the page is a shell on the host, one request away. The defence is the CSP and the no-third-party-script rule, not the terminal |
| W2 | Another local process using the port without the cookie | Loopback bind only; the cookie is the credential, minted from a one-time link the web UI or CLI prints [V] `web-03` §3; the daemon listener requires the capability | A local process running **as the owner** can call the daemon API only with the capability, which it does not have |
| W3 | CSRF: another site drives the terminal | `POST /v1/rpc` is JSON-only and refused without the cookie; the socket upgrade requires `Origin` and refuses `Sec-Fetch-Site: cross-site`/`same-site`; no CORS header at all | None beyond W1 |
| W4 | Output or input reaches a paired phone, another machine, a log, a DB row, a backup or a diagnostics bundle | Terminal traffic is on its own broadcast channel; the gateway subscribes only to `daemon.events` [V] `remote/web.rs:1038`; no `terminal.*` method or event writes to `app_events` (a daemon test asserts it); `terminal.*` is class `never` in `tiers.json` and its events `drop`; nothing about terminal bytes is logged, and the ring is memory | A future refactor that subscribes the gateway to the new channel would leak it; the invariant test is the guard |
| W5 | A shell outliving the daemon, or a hidden `cmd.exe` left running | Job Object with kill-on-close on Windows and a killed process group on Unix [V] `retinue-process/src/lib.rs:161-215`; nothing is written to disk, so the next start has no record to clean — the job's close is what ends the tree, and the parent watchdog ends the daemon | A daemon killed by `TerminateProcess` also closes the job handle and takes the tree with it; a shell that detaches itself from the job (a service, a scheduled task) is the owner's own doing |
| W6 | A Retinue secret reaching a user shell | Every `RETINUE_*` variable removed; the capability and vault values live in daemon memory and never in its environment [V] `ipc-contract.md:35`, `AGENTS.md` 16 November amendment | A secret the owner types into the shell themselves is out of scope |
| W7 | A terminal escaping the project folder | `cwd` canonicalised, `starts_with` the conversation's project, UNC and device paths refused; on Unix a symlinked `cwd` is resolved before the check | The owner can still `cd` anywhere inside the shell; the containment check stops a *client* naming an arbitrary start folder |
| W8 | Two viewers fighting over the grid, or a reply to a terminal query coming from the wrong one | One PTY per terminal, sized to the smallest attached viewer, grown back when it detaches; only the first viewer to claim query replies answers, as T3 does [V] `Manager.ts:2192-2199` | A large-output program on a phone-sized grid wraps badly — that is the shell's own behaviour |
| W9 | A bot, an automation or a remote device starting a shell | No tool: nothing in the daemon's tool surface, the MCP bridge or `automations` calls `terminal.*`; `terminal.*` is `never` for every device; a `bypass` conversation gains nothing | A bot that the owner told to run a command can still do so through its own provider; that path is unchanged |
| W10 | The ring replaying something harmful | The ring holds the current session's own bytes and repaints the screen the owner left; nothing from another session and nothing from disk can enter it. A terminal opened in a tab shows only the shells that conversation started | A very long paste into the ring re-renders on attach; bounded at 256 KiB |

**The amendment changes.** `AGENTS.md:13` says "there is no terminal in a tab (a daemon-side terminal
is a later phase)". Replace that clause with:

> and the terminal is the daemon's own (`terminal.*`), so a tab has one too: the same fixed shell
> list, a cwd inside the conversation's project, no transcript on disk, and never for a paired device.

## 3.9 Plan, in lanes, with as little overlap as possible

Contract first: this document is the brief. Then:

### Lane B — backend (daemon PTY, the only lane with Rust)

| File | Change |
|---|---|
| `crates/retinue-daemon/src/terminal.rs` | **new**, ~700 lines: sessions, spawn, pump, ring, coalescer, six methods, four events |
| `crates/retinue-daemon/src/main.rs` | field on `AppState`, six arms in `dispatch` [V] `:1560`, a second branch in `ws_client` [V] `:6770-6785`, shutdown on exit |
| `crates/retinue-daemon/Cargo.toml` | `portable-pty = "0.9"` |
| `crates/retinue-process/src/lib.rs` | `attach_running_process_id` (no resume), ~15 lines |
| `crates/retinue-daemon/tests/terminal.rs` | **new**: spawn a real daemon, open a shell, read output, resize, close, kill |
| `apps/desktop/src/remote/tiers.json` | six `never` method rows and four `drop` event rows — in this lane, because the parity test fails the build when a daemon method has no row [V] `AGENTS.md` 17 October amendment |
| `docs/ipc-contract.md` | replace the "not daemon methods" sentence [V] `:331` with the section above |

Gates: `cargo test -p retinue-daemon --test terminal` (with a warm `CARGO_TARGET_DIR`; the daemon's
test binary takes about 20 minutes to link cold [V] `verification.md:69`),
`cargo test --workspace --exclude retinue-desktop`, `npm run check:architecture`,
`npm run check:format`.

### Lane S — shell (after B merges; small, no other lane touches `src-tauri`)

| File | Change |
|---|---|
| `apps/desktop/src-tauri/src/pty.rs` | **deleted** |
| `apps/desktop/src-tauri/src/lib.rs` | drop `mod pty`, `manage(PtyService)`, five `invoke_handler` rows [V] `:3941-3945`, the `Destroyed` shutdown hook [V] `:3841-3844` |
| `apps/desktop/src-tauri/Cargo.toml`, `Cargo.lock` | drop `portable-pty` from the shell |

**Sequencing with Linux.** An Ada lane is editing the picker in `pty.rs` for Linux right now [V]
`docs/research/linux-desktop/04-plan.md:59`. Two options: (a) land that edit first, then delete the
file in Lane S — the picker's Linux half moves into `terminal.rs`, so the Ada work is carried over,
not thrown away; or (b) skip the Ada edit and give the Linux picker to Lane B. Recommend (a) with B
starting after it; the alternative is one conflict in a file that is about to disappear.

### Lane F — frontend (Director; runs in parallel with B against this contract)

| File | Change |
|---|---|
| `apps/desktop/src/tauri.ts` | the terminal block [V] `:498-530` becomes `daemonRpc` calls plus one frame route; the `listen` wrappers go |
| `apps/desktop/src/ui/terminalHub.ts` | route `terminal.output`/`exit`/`gap` from the daemon event stream; keep the 512 KiB held-output window |
| `apps/desktop/src/ui/TerminalDock.tsx`, `terminal.css` | `terminal.state` on mount; labels; Git Bash; `terminal.gap` repaint; no split panes |
| `apps/desktop/src/transport/platform.ts` | `terminal: boolean` |
| `apps/desktop/src/preview/demoRegistry.ts` + fixture | a demo entry for the dock (the rule that everything is demoable, `AGENTS.md`) |
| `apps/desktop/src/ui/errorCopy.ts` | any new message code, with its demo entry |

Gates: `npm run typecheck`, `npm test`, `cd apps/desktop; npm run build`, the preview in Frost and
Stone, dark and light, and the installed app (production bundle), as the skill requires for anything
that loads assets or native APIs [V] `.claude/skills/retinue-development/SKILL.md:22`.

### Lane R — remote docs (prose only, starts after B)

`docs/remote/THREAT_MODEL.md` §26 (the table above), the `AGENTS.md` amendment sentence, a row in
`docs/reference/invariants.md` ("no terminal output is persisted; `terminal.*` is `never` remote"),
and `docs/research/terminal/` is this report.

### What needs a real machine

- The installed app: a shell in the dock, the dock hidden and shown again with a running command, a
  command that outlives a page reload but not an app quit, Task Manager empty of `bash.exe`/`pwsh.exe`
  after the app closes.
- A real web tab: the link, the cookie, a shell in the tab, both windows on one shell (the smallest
  grid wins), and the tab after killing the daemon and letting it restart (`terminal.state`).
- Linux: the CI job only — a Windows lane cannot cross-target here [V] `verification.md:24-30`. The
  picker and `openpty` need a real Ubuntu check before release.
- The phone: one manual check that no terminal row exists and that nothing arrives on the device
  socket.

## 3.10 Open questions for the owner

1. D1–D6 in `00-summary.md`.
2. Should an exited terminal's tab stay until closed, or disappear with a toast? (Recommend: stay,
   with a Reopen button, as the dock already draws an exit line [V] `TerminalDock.tsx:100`.)
3. Should the terminal be listed in Settings with a per-conversation "end all shells" action, or is
   the tab's close button enough? (Recommend: one list in Settings, because W1 needs a visible
   kill switch.)
