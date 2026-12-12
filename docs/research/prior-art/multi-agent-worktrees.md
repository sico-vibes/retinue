# Multi-agent and worktrees

What this file answers: when several agents work at once, who gets a folder, how is it created and recovered, and how
does the app stop two of them from stepping on each other?

## What Retinue does today (the baseline)

- A task gets a *copy*: a conversation's `link` holds `{kind: "main", worktree: {repo, path, branch, base, baseCommit}}`
  (see `references/verification.md`, “Live test of machine links”).
- `prepare_worktree` exists in `crates/retinue-daemon`, tasks are merged by an owner-approved card, and abandoned
  worktrees are surfaced (`apps/desktop/src/ui/AbandonedWorktrees.tsx`, `docs/plans/cleanup-2026-12` on the
  theme-packs branch).
- `fanout.start` copies one conversation to several bots [listing].

The failure modes are the same ones every project below has met: a worktree folder that exists but is not registered, a
branch that already exists, a `node_modules` junction left behind, and two agents in the same checkout.

## Vibe Kanban — the most complete worktree manager

`crates/worktree-manager/src/worktree_manager.rs`:

- **A per-path lock** around creation (`WORKTREE_CREATION_LOCKS`, `:15`, `:95`–`104`): “prevent race conditions” when
  two tasks start at once.
- **`ensure_worktree_exists` as the single entry point** (`:86`–`116`): get the lock, check the path *and* its git
  metadata, recreate if either is wrong, then continue. Callers never call `git worktree add` themselves.
- **A validity test that is two checks** (`:155`–`178`): the folder must exist **and** appear in git's worktree list —
  “Directory exists but not registered in git metadata - needs recreation”.
- **Cleanup that trusts the CLI over libgit2** (`:229`–`258`): remove the registration with `git worktree remove --force`,
  force-clean the admin directory, then the folder, then any stale admin entries.
- **Retry on “path already exists”** from a metadata conflict (`:145`).

Retinue's `AbandonedWorktrees` page is the UI for the state this manager prevents; adopting `ensure_worktree_exists`
would let the page become rare.

## T3 Code

- **Recreating a worktree that vanished** — `apps/server/src/workspace/restoreMissingWorktree.ts`: recreates branch and
  folder from the recorded base, and knows the Windows leftovers: “`git worktree remove` skips pnpm junctions on Windows,
  leaving these behind without a checkout” (`:53`–`54`, `LEFTOVER_WORKTREE_ENTRIES = {node_modules, .next}`), and a
  `t3-submodules-pending` mark in the worktree's git admin folder so an interrupted recovery is completed on the next
  attempt (`:56`–`58`). **This is exactly Retinue's failure**: `git worktree remove` on Windows leaves the junction, and
  the next `worktree add` fails on a path that “exists”.
- **A guard for a shared checkout** — `apps/server/src/git/sharedCheckoutGuard.ts:44`–`56`: switching a checkout's ref
  while a thread is working there is refused, with a message that names the threads: “'X' and 'Y' are still working in
  this checkout. Wait for them to finish, or use a worktree for a separate branch.” Retinue's UI offers a worktree but
  the daemon does not refuse the switch.
- **Prune** is a first-class RPC (`git/GitWorkflowService.ts:153`, `:593`).
- **Task folders** (`workspace/TaskFolders.ts`) hold per-task scratch files under the managed root, separate from the
  checkout [listing].

## Orca

`src/main/agent-launch/startup-agent-worktree-create.ts`, `agent-launch-created-workspace.ts`,
`workspaces`, `project-groups` [listing]: a launch decides *where* it runs (host, workspace, worktree) as one intent
before spawning, and the launch refuses cleanly when the place is unavailable (`agent-launch-surface-refusal.ts`,
`disabled-agent-launch-refusal.ts`). The refusals name the reason — the same habit as T3's busy-checkout message.

## Monocode

`crates/monocode-core/src/worktree_management.rs` [listing] with a test named
`detached_commits_cannot_be_orphaned` (`:100` [grep]) — the invariant is that a detached HEAD in a worktree must never
be lost. Worth reading before Retinue adds “reset this task copy”.

## OpenBot, OpenHands, Cappy, Synara

- **OpenBot** models parallel work as agent *tasks* and *threads* with explicit waits (`src/backend/agent-tasks`,
  `agent-threads`, `agent-waits`, `routine-flows`) [listing]. The naming is useful: a “wait” is a first-class record, so
  “this agent is waiting for that one” is data, not a message.
- **OpenHands** fronts an agent server per conversation (`src/api/agent-server-adapter`, `backend-registry`) [listing];
  the sandbox lives elsewhere.
- **Cappy** advertises multi-agent swarms; nothing in `cli/src` I read implements a worktree manager [listing].
- **Synara** is a T3 fork and inherits the above; its own additions are subagent-oriented [listing].

## What Retinue should take

1. **Adopt `ensure_worktree_exists` as the only way a task copy is created** (VK `:86`–`116`): lock per path, verify
   folder *and* registration, recreate when either is wrong. This closes the `AbandonedWorktrees` class.
2. **Clean Windows leftovers explicitly** (T3 `restoreMissingWorktree.ts:53`–`54`): delete `node_modules` as a link only
   (`[System.IO.Directory]::Delete`), then `git worktree remove --force`, then prune — the same order the release
   cleanup uses (`AGENTS.md`, 14 October amendment).
3. **A pending mark** for a half-finished creation (T3 `:56`–`58`), so a crash between `worktree add` and the submodule
   update is completed rather than left as an “existing” path.
4. **Refuse the destructive switch** (T3 `sharedCheckoutGuard.ts:44`–`56`): name the busy conversations in the error.
5. **A hard link between a task and its copy** (Monocode's `detached_commits_cannot_be_orphaned` intent): never reset or
   delete a task copy whose branch has commits not on the base.

## What not to copy

- Vibe Kanban's per-task *container*: Retinue's model is a folder on the owner's machine, and a container per task
  changes where the agent runs on every platform.
- Orca's project groups and launch-intent matrix: larger than the problem here.

## Still open

- Does Retinue's task copy survive `git worktree prune` after its folder is deleted by hand? That is the exact case
  T3's recreation handles.
- Whether `prepare_worktree` writes the branch name before or after `worktree add` — it decides which half of VK's
  validity check a crash leaves behind.
