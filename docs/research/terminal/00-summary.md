# 00 — Terminal support, summary

Written 28 November 2026, research lane (Grey). Answers the owner's question: *"Research how T3 Code
does terminal support and adapt it to Retinue so we can support terminal as well."*

Sources: the T3 Code clone at `C:/Users/Sico Vibes/Desktop/DevCN/_research/t3code` (commit
`09418562d`), Retinue `main` as it stands today. [V] = verified with a `file:line` citation;
[I] = inference or proposal. Detail: `01-t3-terminal.md`, `02-retinue-today.md`, `03-design.md`.

## The recommendation, in three lines

1. **Move the PTY into the daemon** with `portable-pty 0.9` — already a dependency of the desktop
   crate, MIT, no build script, ConPTY on Windows and `openpty` on Unix [V]
   `apps/desktop/src-tauri/Cargo.toml:19`, `Cargo.lock:4292-4294`. `pty.rs`'s PTY half is deleted;
   the shell keeps only its provider sign-in launcher (`runtime_terminal`).
2. **Terminal output is a live-only stream on the existing `/v1/events` socket**, carried on a
   second broadcast channel that neither the event table nor the remote gateway subscribes to —
   never on the persisted global sequence [V] `docs/ipc-contract.md:67`, `crates/retinue-daemon/src/remote/web.rs:1038`.
3. **Keep the UI**: xterm 6 plus the existing dock, now fed by `terminal.*` daemon methods. One PTY
   per conversation, project-scoped, at most 6 live, a 256 KiB replay ring in memory, no transcript
   on disk. The web tab gets it (the 28 November amendment changes); a paired phone never does.

## What the owner has to decide

| # | Decision | Recommended | Why |
|---|---|---|---|
| D1 | Does a browser tab get a terminal? | **Yes**, and reword the 28 November amendment's "no terminal in a tab" clause (exact sentence in `03-design.md` §3.8) | The tab already reaches `session.prompt`, which runs an agent that runs commands as the owner [I, from the adapters]. Refusing the terminal there removes a convenience, not a capability class |
| D2 | Keep "no transcript on disk"? | **Keep** through this lane; say in the product that a daemon restart loses scrollback | Matches today's stated guarantee [V] `pty.rs:1-5`; T3 does write history files [V] `Manager.ts:2103-2148` and that is the one thing worth not copying yet |
| D3 | Windows shells | PowerShell, PowerShell 7, cmd, **Git Bash** (installed here [V]); **WSL later** | Git Bash costs one fixed entry; `wsl.exe -l -q` lists no distribution on this PC [V], so a distro picker has nothing to pick |
| D4 | Cap | **6 live per app** (today), state the number in the message | T3 keeps 128 inactive sessions [V] `Manager.ts:129`; 6 × 256 KiB is 1.5 MiB of ring, which is the real cost |
| D5 | May a bot use it? | **No tool this lane.** The owner may copy a selection into a prompt later | A bot already runs commands through its provider; a terminal tool would be a second, unaudited path |
| D6 | Phone | **`never`**, plus a structural guarantee (the gateway never subscribes to the channel) | Terminal output is the owner's shell; T3 gives its browser full access [V] `auth.ts:156-173` and that is not a precedent worth taking |

## Top risks

1. **The web tab's cookie becomes a shell.** A terminal reachable from a page is arbitrary code
   execution as the owner in one request [I]. Mitigations: the page carries no third-party script
   and a CSP [V] `docs/research/web-version/03-design.md:287`, `HttpOnly; SameSite=Strict`,
   `Origin` on the socket upgrade, and a visible list with one switch to end every shell.
2. **Putting output on the event bus.** The daemon persists every event and sequences it globally
   [V] `ipc-contract.md:67`; the remote gateway subscribes to the same channel [V] `remote/web.rs:1038`.
   A naive `terminal.output` event writes to SQLite 60 times a second and reaches the phone.
3. **Two PTY implementations at once.** The shell lane deletes `pty.rs` straight after the daemon
   lane lands, and an Ada lane is editing `pty.rs` for Linux right now [V]
   `docs/research/linux-desktop/04-plan.md:59`. Land Linux first, then delete.
4. **Child processes outliving the daemon.** `portable-pty` hands back a `Box<dyn Child>`, not a
   Tokio child; `retinue_process` owns the tree [V] `crates/retinue-process/src/lib.rs:148-215`
   and its by-pid path also resumes a suspended thread, which is wrong for a PTY child [V]
   `:161-215`. A small variant is needed.

## What changes on disk

Nothing, if D2 holds: the ring is memory. The daemon gains one dependency, one source file
(`crates/retinue-daemon/src/terminal.rs`), one test file, six methods and four live event types.
