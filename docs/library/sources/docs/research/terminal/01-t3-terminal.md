# 01 — How T3 Code does terminals, cited

Compiled 28 November 2026 from the clone at `C:/Users/Sico Vibes/Desktop/DevCN/_research/t3code`,
HEAD `09418562d`. Paths below are relative to that clone. [V] = read in the clone; [I] = inference.

## 1. Where the PTY runs

- **In the server process**, not the desktop app and not the browser [V]
  `apps/server/src/terminal/Manager.ts:190-260` (a `TerminalManager` Effect service) and
  `:1872-1908` (`make`/`makeWithOptions`, given `logsDir`, an adapter, a process table).
- **Library: `node-pty`**, kept external and loaded with `createRequire` so a single-executable
  build can still resolve the native addon and its `spawn-helper` [V]
  `apps/server/src/terminal/NodePtyAdapter.ts:33-40`, `:51-74`. On Unix it `chmod 0755`s
  `spawn-helper` before the first spawn [V] `NodePtyAdapter.ts:76-90`; on Windows it waits for the
  ConPTY pid through the readiness socket, because node-pty has no readiness event [V]
  `NodePtyAdapter.ts:97-140`.
- **The desktop app is Electron and runs the same server** as a child [V] `apps/desktop/package.json`
  (`electron 44.10.1`, `main: dist-electron/boot.cjs`), so desktop and browser reach one PTY host
  through the same RPC, over the same auth [V] `packages/contracts/src/auth.ts:13-29`
  (`desktop-managed-local`, `loopback-browser`, `remote-reachable`).

## 2. Session model

- **A session is `(threadId, terminalId)`**, both client-chosen strings; there is no server-side
  allocation [V] `packages/contracts/src/terminal.ts:225-235` ("Terminal ids are client-chosen; the
  server never allocates them"). Default id `term-1` [V] `:5`; the client picks `term-N` and adds a
  UUID suffix when it cannot see the server's list [V] `packages/shared/src/terminalLabels.ts:20-32`,
  `apps/web/src/components/terminal/useThreadTerminalActions.ts:88-100`.
- **Several terminals per thread**, named `Terminal 1`, `Terminal 2`… [V]
  `packages/shared/src/terminalLabels.ts:8-16`. No per-thread cap found; the only bound is 128
  retained **inactive** sessions, evicted oldest first [V] `Manager.ts:129`, `:2697-2720`.
- **Split panes are a UI concept, not a session concept**: one PTY per tab, tabs split horizontally
  or vertically by the drawer [V] `packages/contracts/src/keybindings.ts:64-70`
  (`terminal.split`, `terminal.splitVertical`), `apps/web/src/components/ThreadTerminalDrawer.tsx:22-23`,
  `:1110`.
- **Project scripts run in the same terminals**: a `runOnWorktreeCreate` or `runOnSettle` script is
  launched with `cwd = worktreePath` and `T3CODE_PROJECT_ROOT`/`T3CODE_WORKTREE_PATH` in the env
  [V] `packages/shared/src/projectScripts.ts:29-62`, `useThreadTerminalActions.ts:96-125`. A script
  terminal can be told to stop when the agent settles (`stopOnSettle`) [V]
  `packages/contracts/src/terminal.ts:245`.

## 3. Lifecycle

| Action | How | Cite |
|---|---|---|
| create | `terminal.open {threadId, terminalId, cwd, worktreePath?, cols?, rows?, env?, providerInstanceId?, stopOnSettle?}` → `TerminalSessionSnapshot` | [V] `terminal.ts:237-247`, `rpc.ts:1970-1975` |
| attach | `terminal.attach` opens if missing (when it may) and **streams** `snapshot` then live events; `resume` keeps a stopped terminal, `restartIfNotRunning` respawns, `maxHistoryBytes` bounds the snapshot | [V] `terminal.ts:256-271`, `Manager.ts:3602-3640` |
| observe | like attach without opening anything | [V] `rpc.ts:1983-1987` |
| write | `terminal.write {data ≤ 65536 UTF-16 units, bracketedPaste?/plainWrite? phases, binary?, reply?, expectedPid?}`; oversized input is split between surrogate halves | [V] `terminal.ts:274-316` |
| resize | `terminal.resize {cols 1..1000, rows 1..500}`; with several viewers the PTY is sized to the **smallest** viewer and grows back when it detaches | [V] `:210-215`, `:318-322`, `Manager.ts:200-202`, `:2164-2199` |
| clear | `terminal.clear` empties the history the server holds | [V] `terminal.ts:325-326`, `rpc.ts:2000-2003` |
| close | `terminal.close {threadId, terminalId?, deleteHistory?}` | [V] `terminal.ts:328-333` |
| list/metadata | `subscribeTerminalMetadata` streams `snapshot`/`upsert`/`remove` of `TerminalSummary` for every terminal the server holds | [V] `terminal.ts:364-401`, `rpc.ts:2316-2318` |

**What survives what.**

- A **window reload**: yes. The PTY is in the server; the client re-attaches and receives
  `snapshot.history` plus the PTY grid (`cols`/`rows`) so it draws the same screen [V]
  `terminal.ts:338-361`.
- A **server restart**: the PTY does not survive. The history file does, and `terminal.open` reads it
  back into the new session's ring before spawning, through `readHistory` and
  `neutralizeInheritedHistory` — which strips or rewrites control sequences so a replayed log cannot
  re-drive the terminal [V] `Manager.ts:2483-2560`, `:3450-3465`, `:1247-1260`.
- An **exit**: the session object stays with `status: "exited"` and its exit code so the client can
  still show it; it is evicted later [V] `Manager.ts:2847-2910`, `:129`.

## 4. How output reaches the UI

- **Protocol**: the stream is the return value of the attach RPC — an Effect `Stream` of
  `TerminalAttachStreamEvent` (`snapshot`, `output`, `exited`, `closed`, `error`, `cleared`,
  `restarted`, `activity`) over the server's WebSocket RPC [V] `terminal.ts:473-488`, `rpc.ts:1976-1981`.
- **Every event carries a per-terminal `sequence`** for gap detection [V] `terminal.ts:403-407`.
- **Batching**: `terminalOutputStream` holds output for a **2 ms window** and sends the batch in one
  chunk, explicitly because "a PTY that delivers one line per callback (ConPTY) is not sent one
  frame per line" [V] `apps/server/src/terminal/OutputProtocol.ts:143-146`, `:226-259`. A lifecycle
  event flushes the window early [V] `:169`, `:199-206`.
- **Backpressure** is an explicit ack window per stream: at most **8 pending chunks or 64 KiB** for
  terminal streams, charged with a 128-byte envelope per event; while full, no new chunk is sent
  and no ack is due [V] `OutputProtocol.ts:16-34`, `:73-141`. Above **8 MiB** queued the subscription
  is released and re-acquired (a `resync`) rather than buffering forever [V] `:143`, `:201-206`,
  `:242-247`.
- PTY reads are drained through a queue so the reader never blocks the rest of the server: each
  data chunk becomes one `output` event in order, with the process exit ordered after the last
  output [V] `Manager.ts:2729-2810`, `:3092-3100`.

## 5. Shell, cwd, environment, limits

- **Shell fallback chain, Windows**: `T3CODE_TERMINAL_SHELL` (configured) → the shell resolver → `pwsh.exe` →
  `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe` → `powershell.exe` → `%ComSpec%` →
  `…\System32\cmd.exe` → `cmd.exe` [V] `Manager.ts:718-733`. Each candidate is tried; a spawn error
  that looks like "not found" moves to the next [V] `:746-800`.
- **Shell fallback chain, POSIX**: configured → resolver → `$SHELL` → `/bin/zsh` → `/bin/bash` →
  `/bin/sh` → `zsh` → `bash` → `sh` [V] `Manager.ts:735-745`. A login-shell probe is used to find a
  GUI-launched server's real `PATH` [I, from `docs/research/linux-desktop/01-t3-linux.md:93-96`].
- **Spawn arguments**: PowerShell gets `-NoLogo -NoExit -Command [Console]::OutputEncoding = …UTF8` so
  native output is not mangled by code page 437 [V] `Manager.ts:601-618`; Git Bash gets `--login -i`
  [V] `:620-622`; `zsh` gets `-o nopromptsp`; macOS `bash` gets `-l` [V] `:623-630`.
- **cwd**: client-supplied, checked only for existence and "is a directory" — **not** contained
  inside the project [V] `Manager.ts:2649-2666`. A missing cwd is a typed error with a recovery hook
  [V] `terminal.ts:490-529`.
- **Environment**: the server's own env minus `T3CODE_*`, `VITE_*`, `PORT`, Electron and
  tmux/screen/Zellij variables; then `TERM_PROGRAM=t3code`, `TERM_PROGRAM_VERSION`, `COLORTERM=truecolor`,
  `fish_features=…,no-query-term` (fish 4.1 waits 10 s for a DA1 reply), the project's runtime env,
  and a thread id for port attribution [V] `Manager.ts:134-145`, `:1721-1781`, `:3050-3060`.
  Per-provider-instance env is derived from the provider's own settings [V] `:1829-1870`.
- **Limits**: write ≤ 64 KiB of UTF-16; cols ≤ 1000, rows ≤ 500; env ≤ 128 keys, names ≤ 128 chars,
  values ≤ 8192 bytes; history ≤ 5000 lines and ≤ 8 MiB per terminal [V] `terminal.ts:210-223`,
  `:274`, `Manager.ts:107-108`.
- **History is on disk**: one file per `(thread, terminal)` under the server's logs folder, names
  hashed when longer than 143 bytes (eCryptfs), written through a coalescing worker with a 250 ms
  debounce and 16 KiB chunks [V] `Manager.ts:107-112`, `:2103-2148`, `:2405-2425`.

## 6. Agent ↔ terminal

- **The agent cannot drive the terminal**, and nothing in the MCP surface exposes it [V] absence in
  `apps/server/src/mcp/`: the only "terminal" hits are the ACP stdio bridge and test strings.
  Agents run their own shells through their providers.
- **The owner can hand terminal text to the agent**: selecting lines in the terminal adds a context
  chip carrying `{terminalLabel, lineStart, lineEnd, text}` to the prompt [V]
  `apps/web/src/lib/terminalContext.ts:1-30`, `apps/web/src/components/chat/TerminalContextInlineChip.tsx`.
  Expired (emptied) contexts are marked and dropped [V] `terminalContext.ts:56-66`.

## 7. The UI

- **Not xterm.js.** T3 renders with **libghostty-vt compiled to WebAssembly** — the same C ABI as
  their Android app — plus a Canvas 2D renderer, and says so explicitly: "intentionally not an xterm
  compatibility layer" [V] `apps/web/src/terminal/ghostty/README.md`,
  `apps/web/src/terminal/ghostty/renderer.ts`, `apps/web/src/terminal/ghostty/surface.ts:1-40`.
  Both `.wasm` artifacts are built by `apps/web/scripts/build-libghostty-wasm.sh` [V] README.
  No `xterm` package appears in any `package.json` [V, absence].
- **Surface responsibilities**: `core.ts` keeps one Ghostty handle per terminal and renders
  snapshots; `surface.ts` owns input, IME, selection, scrolling, sizing, links, cursor blink
  [V] README; keys are translated by a table [V] `apps/web/src/terminal/ghostty/keyCodes.ts`.
- **Theming** is read from the app's own CSS custom properties (`--terminal-background`,
  `--terminal-foreground`, cursor, selection) so the terminal follows the app theme [V]
  `apps/web/src/components/ThreadTerminalDrawer.tsx:336-395`.
- **Fonts**: a separate terminal font size and family in settings (`fontSizeTerminal`) applied live
  through `setFont` [V] `ThreadTerminalDrawer.tsx:637-644`, `:740-743`,
  `packages/contracts/src/settings.ts:507`.
- **Links**: a link is found under the pointer, including across wrapped lines, and opened in the
  in-app preview or the browser [V] `apps/web/src/terminal-links.ts:1-40`,
  `surface.ts:233-320`, `apps/web/src/components/preview/openTerminalLinkInPreview.ts`.
- **Copy/paste**: bracketed paste with `start`/`continue`/`end`/`abort` phases, a 64 KiB chunk limit,
  and an `expectedPid` guard that refuses a paste aimed at a shell that has gone [V]
  `terminal.ts:274-295`, `ThreadTerminalDrawer.tsx:914-1099`. A context menu offers Copy, Paste and
  "Add to chat" [V] `ThreadTerminalDrawer.tsx:422-455`.
- **Keybindings**: toggle, split, splitVertical, new, close, previous, next [V]
  `packages/contracts/src/keybindings.ts:64-70`.
- **No find-in-terminal** was found in the terminal components [V, absence].

## 8. Security

- Two scopes, `terminal:read` and `terminal:operate`, where read implies operate through
  `legacyParents` [V] `packages/contracts/src/auth.ts:39-40`, `:102-113`.
- Every standard client session — desktop, loopback browser, remote device — is granted the **full**
  standard scope list, which includes both terminal scopes [V] `auth.ts:156-173`,
  `apps/server/src/auth/EnvironmentAuth.ts:1225`, `:1320`. There is no managed-policy row that can
  restrict the terminal [V, absence in `packages/contracts/src/managedPolicy.ts`].
- Sibling methods are deliberately filed under `terminal:operate` because they run code: stopping a
  preview server, approving a layout command, saving a workflow, force-stopping an agent [V]
  `packages/contracts/src/clientRpcPermissions.ts:27-28`, `:75-76`, `:93-96`.
- A terminal write can be refused when the process that owned a paste has gone (`expectedPid`) [V]
  `terminal.ts:290-291`; a reply to a terminal query is only passed through from the viewer that
  claimed ownership, so two viewers cannot both answer [V] `Manager.ts:233-243`, `:2192-2199`.

## 9. What to take, what to leave

| T3 does | Take it? |
|---|---|
| PTY in the server, one per (conversation, terminal), several tabs | **Yes** |
| Attach-with-snapshot, per-terminal sequence, 2 ms batching, ack window | **Yes**, at Retinue's scale |
| Smallest-viewer PTY grid | **Yes** — desktop and a tab can watch one shell |
| History file per terminal on disk | **Not yet** (owner decision D2) |
| Ghostty-wasm renderer | **No** — Retinue already ships xterm 6 and a design language |
| Client-chosen terminal ids | **No** — the clone's own comment concedes colliding ids share a PTY |
| Full terminal for every remote device | **No** — Retinue's phone tier is the whole point of `tiers.json` |
