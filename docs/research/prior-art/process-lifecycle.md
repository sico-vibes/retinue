# Process and session lifecycle: spawn, kill tree, idle, orphans

What this file answers: when an agent process is started, how does each project keep track of it, stop it, stop what
it started, and clean up after a crash? What does it do when the machine goes to sleep or the user walks away?

Markers as in [projects.md](projects.md). Nothing here was executed; every statement is a reading of source.

## What Retinue does today (the baseline)

- The adapters spawn the CLI and kill the direct child only: `kill_on_drop(true)` and `child.kill()` /
  `start_kill()` — `crates/retinue-adapter-claude/src/lib.rs:839`, `:842`, `crates/retinue-adapter-acp/src/catalog.rs:150`.
- There is no process-group or job-object ownership record, so a CLI that starts its own children (MCP servers, node
  workers, a shell tool) leaves them running when the turn is stopped.
- The daemon owns sessions and turns; the window never spawns an agent.

## T3 Code

**Windows job objects, not just a tree kill.** `apps/server/src/process/windowsJob.ts:132` `windowsKillJob(pid)` puts
a running process and everything it already started into a new job object, then returns a function that calls
`TerminateJobObject` (`:154`). The subtle part is `assignDescendants` (`:104`–`124`): a launcher such as `cmd.exe`
running a `.cmd` shim can start the real agent *before* the job exists, so it walks the system process snapshot
(`CreateToolhelp32Snapshot`, `:79`), and joins children only when their creation time is at or after the root's
(`:117`) — because Windows reuses a dead process's pid. The comment at `:101` says exactly that.

**An ownership record that survives a crash.** `apps/server/src/process/providerProcesses.ts` writes one JSON record
per server instance under `<stateDir>/provider-processes/`, holding the owner's `pid` plus `startTime` and each
provider's `pid`, `startTime` and `pgid` (`:17`–`28`). On start, a new server reads every record from the same host
and state folder; where the owner is no longer alive (`:104`) it SIGKILLs each recorded process that still has the
same start time (`:109`–`119`) and removes the record. “Node has no pidfd_send_signal, so the final read-to-signal
race remains” (`:111`–`113`) — the limitation is written down rather than hidden. The child is *gated* until its
record exists (`:142`–`143`), so an abrupt death cannot leave an unrecorded CLI.

**A spawn that hands back a `ChildProcess` immediately.** `apps/server/src/process/launchedChild.ts:34`–`74` wraps
the Effect spawner in a `LaunchedChild` that exposes `stdin`/`stdout`/`stderr` at once and buffers a kill that arrives
before the pid is known (`:63`, `:143`). Needed because the Claude SDK's spawn hook demands a child synchronously
(`:1`, `:88`–`91`).

**Linux: one long-lived helper instead of forking the server per spawn.** `apps/server/src/process/ProcessLauncher.ts:22`–`33`:
“libuv forks the whole server for every spawn and blocks the event loop while the kernel copies its page tables”.
For someone running several agents at once on Linux, that is the difference between smooth and stuttering.

**Idle and host state are first-class.** `apps/server/src/background/BackgroundPolicy.ts`:
- client “leases” with a 45 s default and a 120 s ceiling (`:44`–`45`), refreshed by the app, only 16 kept per
  connection (`:46`);
- work only runs when a lease is *foreground* — visible, and focused or recently interacted (`:114`–`116`);
- host constraints: suspended, locked, thermal pressure, low-power mode, on battery, each behind a setting
  (`:127`–`141`);
- a 15-second sweep drops expired leases (`:276`–`293`).
Retinue has no equivalent: it keeps working regardless of whether anyone is looking, and an automation runs until its
own limits end it.

## Orca

**Kill, then settle on the kill — not on `close`.** `src/main/automations/dispatch/precheck-runner.ts:102`–`128`:
a shell precheck spawns with `detached` on POSIX and is stopped on Windows with `taskkill /pid <pid> /t /f`; the code
refuses the tree kill when the root already exited (“an exited root's pid may be reused before close”, `:104`) and
falls back to `child.kill()`. The comment at `:174`–`175` is the lesson: *a timed-out precheck settles on its kill*,
because a descendant the kill cannot reach can hold the pipes open and `close` never arrives.

**Per-agent directories, one supervision pattern.** `src/main/claude`, `codex`, `opencode`, `gemini`, `grok`, `kimi`,
`qwen-code`, … each hold that CLI's launch, account and usage code [listing]. Retinue's equivalent is
`crates/retinue-adapter-*` crates; the difference is that Orca keeps *accounts* inside the same directory as the
launcher, which is how a second account is a first-class thing rather than a setting.

**Escalation with a written grace.** `src/main/computer/macos-native/macos-native-provider-process-reaping.ts:3`
`PROVIDER_SIGKILL_GRACE_MS = 2_000`, then `SIGKILL` at `:31`–`37`.

**Terminal host disposals kill the group**, not the leader: `src/main/daemon/terminal-host/terminal-host-disposal.ts:87`
`process.kill(-rootPid, 'SIGKILL')`.

**A hang watchdog for the app itself.** `src/main/hang-watchdog/` (30 files) detects main-thread stalls, captures the
stack and keeps the last incident across restarts [listing]. Heavy, but it is why their bug reports carry a stack
instead of “it froze”.

## Vibe Kanban

**Three-stage, two-second escalation on the group.** `crates/utils/src/process.rs:5`–`31`: `SIGINT`, then `SIGTERM`,
then `SIGKILL`, two seconds apart, using the `pgid` captured at spawn so it still works after the leader exits
(comment at `:8`–`10`), stopping early on `ESRCH`. This is the cheapest correct thing on POSIX and is what Retinue
could adopt on Linux and macOS without a job object.

**Kill orphans *after* the run, not only during it.** `crates/local-deployment/src/container.rs:803`–`809`:
“SIGKILL any orphaned children (e.g. MCP servers) still in the process group” once the executor is done — either
naturally or killed. That is the case Retinue misses today: a turn that *completes* still leaves an MCP server the
CLI started.

**Watch for OS shutdown.** `crates/local-deployment/src/container.rs:814` `spawn_os_exit_watcher` [grep].

**One worktree per task, guarded by a lock** — see [multi-agent-worktrees.md](multi-agent-worktrees.md).

## Monocode

The most transferable single file in the ten. `crates/monocode-core/src/process.rs`:

- `configure_child` (`:6`–`38`): on Unix, clear the inherited signal mask before `exec` — “a GUI executor's worker may
  block signals… Tokio-based provider children then never receive SIGCHLD and their command sessions never finish”
  (`:12`–`17`) — and drop priority; on Windows, `CREATE_NO_WINDOW` so `git` and `gh` do not flash a console.
- `isolate` (`:48`–`62`): own process group on Unix, `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP` on Windows, plus
  `MONOCODE_HARNESS_PARENT` in the environment so a child can name its parent.
- `terminate` (`:64`–`80`): `killpg` on Unix, `taskkill /T /F` on Windows, then reap.
- **`retire` (`:89`–`130`) is the one to copy.** Close stdin first, send `SIGTERM` to the leader only, `SIGKILL` the
  group last, with a 1.5 s exit grace and a 2 s term grace. The reason is written at `:92`–`96`: Claude Code rotates
  its OAuth refresh token on every refresh and saves it through a `security -i` child; killing the whole group in that
  window leaves the keychain holding a spent token, which signs the account out. For Retinue, which spawns the same
  CLI, this is a real, user-visible failure: the bot silently needs signing in again.

## OpenCode, OpenBot, OpenHands, Cappy, Synara

- **OpenCode** ships `packages/process-daemon`, a Rust daemon for terminals (ghostty-revision build) [listing]. Retinue's
  terminal lane reached the same shape (a daemon-owned PTY); nothing here contradicts it.
- **OpenBot** keeps a sandbox for agent folders (`src/backend/agent/workspace-sandbox`, cited from
  `src/main/agent-folders.ts:20`) and per-agent auto-approval (`src/main/approval-automation-store`, cited from
  `src/main/agent-admin-settings.ts:12`–`61`) [grep]. Its lifecycle work is delegated to the harness it runs.
- **OpenHands** spawns its agent server outside the frontend; nothing in the frontend clone speaks to process
  lifecycle [listing]. Not a reference here.
- **Cappy** is a CLI plus a VS Code shell; no supervision layer to compare [listing].
- **Synara** inherits T3's process code; no divergence found in the files I looked at [read: none specific].

## What Retinue should take

1. **A Windows job object per agent process** (T3, `windowsJob.ts`), created at spawn and terminated as one. It is the
   only mechanism that catches what a CLI starts later — an MCP server, a `node` child, a shell tool — after its
   launcher has exited.
2. **An ownership record** — pid + start time (+ group id) written before the child is allowed to run, cleaned up on a
   graceful exit, reaped on the next start (T3, `providerProcesses.ts`). This is what makes “Restart Retinue” stop
   leaking agents, and it is testable without any provider being signed in.
3. **Close stdin, then SIGTERM the leader, then SIGKILL the group** (Monocode, `retire`) instead of `kill_on_drop` on
   the direct child. The OAuth-token reason at `process.rs:92`–`96` applies to Retinue's Claude adapter verbatim.
4. **Sweep orphans after a completed turn**, not only after a stopped one (Vibe Kanban, `container.rs:803`).
5. **Do not wait for `close` to consider a killed turn stopped** (Orca, `precheck-runner.ts:174`). Retinue's turn
   termination should settle on the kill, then mark the turn stopped.
6. **An idle policy that reads the host** (T3, `BackgroundPolicy.ts`): pause refinements and background reads on
   battery or lock; never on a working turn.

## What not to copy

- T3's per-lease scope model is richer than Retinue needs; a single “is this window visible and focused” boolean in the
  daemon covers the useful part.
- Orca's hang watchdog is a large subsystem; a cheap version (a 5 s heartbeat from the window, logged) is enough for
  now.
- `taskkill /T /F` alone is what Orca and Monocode use on Windows. It walks *parents*, so it misses a grandchild whose
  parent already exited — T3's `assignDescendants` exists because of exactly that. Prefer the job object.

## Still open

- Does Retinue's `retinued` currently exit when the window closes, or keep running? If it keeps running, the ownership
  record must be per *daemon instance*, not per app process.
- Whether WebView2/daemon restarts in development leave provider processes behind (a probe on `fix/process-leaks` in
  another worktree would answer this).
