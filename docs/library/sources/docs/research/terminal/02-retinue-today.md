# 02 — Retinue's terminal today, cited

Written 28 November 2026 against `main`. [V] = read in this repository; [I] = inference.

## 1. Where it lives

| Piece | File | What it is |
|---|---|---|
| PTY service | `apps/desktop/src-tauri/src/pty.rs` (681 lines) | Five Tauri commands and two window events; sessions are `Arc<Session>` in a `Mutex<HashMap>` held by `PtyService` [V] `:139-155` |
| Registration | `apps/desktop/src-tauri/src/lib.rs:3744` (`manage`), `:3941-3945` (`invoke_handler`) | The service exists for the life of the app process |
| Shutdown | `lib.rs:3841-3844` | On `WindowEvent::Destroyed` of `main`, `shutdown()` stops every shell: "No shell survives the window that could show it" |
| Frontend API | `apps/desktop/src/tauri.ts:498-530` | `terminalOpen/Write/Resize/Close/List` and the two `listen` wrappers, every one guarded by `inDesktop` |
| Output fan-out | `apps/desktop/src/ui/terminalHub.ts` | One listener pair for all terminals; output for an id nobody has attached to yet is held up to 512 KiB and replayed in order [V] `:10-32`, `:40-49` |
| The dock | `apps/desktop/src/ui/TerminalDock.tsx` (16 KB), `terminal.css`, `terminalLinks.ts` | Tabs, height drag, shell menu, xterm view |
| Placement | `apps/desktop/src/ui/App.tsx:326`, `:750-753`, `:3302`, `:3455` | One dock, one open flag, Ctrl+` toggles it; the cwd is the selected conversation's `projectPath` |

The contract says it plainly: "Terminals are not daemon methods… They are native Tauri commands in
the main window only… so they never cross the daemon API or the remote gateway" [V]
`docs/ipc-contract.md:331`.

## 2. What `pty.rs` does

- **Library**: `portable-pty = "0.9"` [V] `apps/desktop/src-tauri/Cargo.toml:19`; `0.9.0`, MIT,
  upstream `wezterm/pty` [V] `Cargo.lock:4292-4294`, crate `Cargo.toml.orig`. No build script; ConPTY
  is loaded from `kernel32.dll` at runtime [V] the crate's `src/win/psuedocon.rs:34-50`; Unix uses
  `openpty` through `nix`.
- **Main window only**: every command starts with `guard_main(&window)` and returns
  "Terminals are only available in the main window." for the companion or dictation windows [V]
  `pty.rs:24-25`, `:157-163`, `:322`, `:609`, `:635`, `:653`, `:675`.
- **Project-scoped cwd**: `terminal_open {projectPath, cwd?, shell?, cols?, rows?}` canonicalises the
  project, then refuses any `cwd` that is not `starts_with` it — "The terminal folder must be inside
  this project." [V] `:165-196`, `:323-327`. UNC and `\\?\` paths are refused, and the verbatim
  prefix is stripped before the shell sees the path [V] `:198-221`, `:336-338`.
- **Fixed shell list**: `powershell` (`powershell.exe -NoLogo`), `pwsh` (`pwsh.exe -NoLogo`, only if
  on `PATH`), `cmd` (`cmd.exe`); anything else is refused with one sentence [V] `:234-254`. On
  non-Windows the picker collapses everything to `/bin/sh` [V] `:247-253`.
- **Environment**: every `RETINUE_*` variable and `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` is removed
  from the child env — "No Retinue secret may reach a user shell's environment" [V] `:256-273`. On
  Unix it sets `TERM=xterm-256color` and `COLORTERM=truecolor` [V] `:268-272`.
- **Limits**: at most **6** live terminals per app, 64 KiB per write, cols ≤ 500, rows ≤ 300 [V]
  `:30-36`, `:341-343`, `:610-612`, `:275-280`.
- **Output**: a blocking reader thread feeds a bounded queue of 64 chunks of 8 KiB, a second thread
  coalesces for 8 ms or 16 KiB, decodes UTF-8 while holding an incomplete trailing sequence, and
  emits `terminal://output {id, seq, data}` to `main` [V] `:38-45`, `:404-470`, `:472-476`,
  `:486-516`. Back-pressure is the bounded channel: a full queue stops the reader [V] `:415-429`.
  A 4 MiB/s throttle holds the pipe back rather than flooding the window [V] `:41`, `:518-542`.
- **Exit**: the pump reaps the child (1 s grace), then `taskkill /T /F` on the tree, and emits
  `terminal://exit {id, exitCode}` once [V] `:42-44`, `:463-484`, `:544-597`.
- **In memory only**: "Sessions live in memory only: no transcript is written anywhere, and nothing
  here touches the disk" [V] `:1-5`. Ended sessions are pruned from the list after being reported once
  [V] `:673-681`.

## 3. What the dock does

- **Tabs per dock**, no split panes: `tabs: Tab[]` with `{id, shell, cwd, exited, exitCode}` [V]
  `TerminalDock.tsx:14`, `:141`, `:256`.
- **One dock for the whole window**, height 280 px by default, persisted in `localStorage` under
  `retinue.terminal.height`, clamped to 140 px and 70 % of the pane [V] `:16-24`, `:214-230`.
- **Stays mounted while hidden**, so closing the dock does not end a running command; closing a tab
  does [V] `:136-139`, `:184-190`.
- **xterm 6 with the fit addon only** [V] `apps/desktop/package.json:43-44`; options are
  `scrollback: 5000`, `fontSize: 13`, `lineHeight: 1.25`, `cursorStyle: 'bar'`,
  `minimumContrastRatio: 4.5`, a transparent background over the look's own panel, and an ANSI
  palette chosen for dark or light text [V] `:40-49`, `:63-74`.
- **Theming follows the look**: `themeFor(host)` reads `--text-1` and `--surface-panel`, and a
  `MutationObserver` on `data-theme`/`data-style` repaints [V] `:43-49`, `:110-111`.
- **Links** come from a custom `registerLinkProvider` over `terminalLinks(line)`, opened through
  `openSafeLink` [V] `:78-84`, `terminalLinks.ts`.
- **Keys**: Ctrl+` hides the dock; Ctrl+C copies when there is a selection; Ctrl+V is left to the
  browser; Ctrl+Shift+C also copies [V] `:88-95`.
- **No find-in-terminal, no search, no copy-on-select, no image/sixel support** [V, absence in
  `TerminalDock.tsx`].
- **No terminal role in the platform seam**: `PlatformCapabilities` has no terminal flag [V]
  `apps/desktop/src/transport/platform.ts:10-26`, so the dock is gated by `inDesktop` inside
  `tauri.ts` and would throw "Terminals are available only in the desktop app." in a tab [V]
  `tauri.ts:505-507`.

## 4. Why that does not work for the web tab or for Linux

1. **A tab cannot reach the shell.** The PTY belongs to `Retinue.exe`; a browser page has no Tauri
   IPC, and the daemon owns nothing here [V] `ipc-contract.md:331`. The web design already says
   parity needs a daemon-side PTY [V] `docs/research/web-version/03-design.md` §3.5 item 3, and the
   28 November amendment says "there is no terminal in a tab (a daemon-side terminal is a later
   phase)" [V] `AGENTS.md:13`.
2. **A headless Linux daemon has no dock at all**, and the Linux inventory agrees the picker is the
   only Linux work needed for the dock itself [V] `docs/research/linux-desktop/03-windows-only-inventory.md:18`,
   `04-plan.md:59`.
3. **A dev server started in the dock is invisible to the preview tab**, because the daemon cannot
   attribute a process it did not spawn: "Covering it needs the native side to report each dock
   shell's `{sessionId, pid}` to the daemon… which is not built" [V] `ipc-contract.md:836`. A
   daemon-owned PTY fixes that for free.

## 5. Gaps against T3, in one table

| Capability | T3 | Retinue | Cost to close |
|---|---|---|---|
| Reachable from a browser tab | yes [V] `auth.ts:156-173` | no [V] `pty.rs:157-163` | the whole of `03-design.md` |
| Several terminals per conversation | yes, `term-N` per thread [V] `terminalLabels.ts:20-32` | yes, up to 6 per app [V] `pty.rs:30` | none |
| Split panes | yes [V] `keybindings.ts:65-66` | no [V] `TerminalDock.tsx:256` | optional, UI only |
| Snapshot on re-attach | yes, bounded history in the attach reply [V] `terminal.ts:338-361` | 512 KiB held client-side in `terminalHub` only while the window lives [V] `terminalHub.ts:10` | a daemon ring + one method |
| Survives a window reload | yes | yes (the shell outlives the page) | none |
| Survives a daemon restart | history file, new PTY [V] `Manager.ts:3450-3465` | no history to inherit [V] `pty.rs:1-5` | owner decision D2 |
| Agent sees terminal text | selection → prompt chip [V] `terminalContext.ts` | no | later, by owner choice |
| Shells offered | pwsh, powershell, cmd, Git Bash, `$SHELL` on Unix [V] `Manager.ts:718-745` | PowerShell, PowerShell 7, cmd, `/bin/sh` [V] `pty.rs:234-254` | backend picker |
| Find in terminal | none [V, absence] | none | draw |
| Scrollback | 5000 lines / 8 MiB, on disk [V] `Manager.ts:107-108` | 5000 lines, xterm memory [V] `TerminalDock.tsx:70` | none |
| Output batching | 2 ms / 64 KiB window [V] `OutputProtocol.ts:143-146` | 8 ms / 16 KiB [V] `pty.rs:39-40` | copy the constants |
| Backpressure | ack window, 8 frames / 64 KiB, 8 MiB overflow → resync [V] `OutputProtocol.ts:16-17`, `:143` | bounded channel + 4 MiB/s throttle [V] `pty.rs:41`, `:405-429` | per-socket queue in the daemon |
| Multiple viewers, one PTY | yes, sized to the smallest [V] `Manager.ts:200-202` | one window only [V] `pty.rs:157-163` | the point of moving it |
| Remote devices | full access [V] `auth.ts:156-173` | impossible today [V] `ipc-contract.md:331` | `tiers.json` rows (`never`) |
