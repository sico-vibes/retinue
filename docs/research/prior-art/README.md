# Prior art for Retinue

Lane G8, 11 December 2026. The owner's directive that day: **before building anything, look at how other open-source
agent environments already do it, and borrow what works rather than improvising.** This folder is the catalogue every
lane reads. Read the area file for the job in front of you, then its “What Retinue should take” list.

The clones are shallow, sparse and outside the repository (see [projects.md](projects.md)); nothing here is vendored.
Every claim carries `[read]`, `[grep]`, `[listing]`, `[api]` or `[docs]`, as defined there.

## Read by area

| If your task is about… | Read | The strongest single source |
|---|---|---|
| spawning, killing, orphans, idle, sleep | [process-lifecycle.md](process-lifecycle.md) | T3 Code's Windows job object + ownership record; Monocode's `retire` |
| memory, list cost, event batching, lazy loading | [performance.md](performance.md) | T3 Code's shell/detail wire and identity-keyed encoding |
| usage bars, quota windows, what happens at 100% | [usage-limits.md](usage-limits.md) | T3 Code's per-driver window semantics and fallback |
| account sign-in, device codes, account folders | [sign-in.md](sign-in.md) | Monocode's one-rule login; Orca's device auth |
| task copies, worktrees, parallel agents | [multi-agent-worktrees.md](multi-agent-worktrees.md) | Vibe Kanban's worktree manager; T3 Code's recreation |
| approval cards, modes, ceilings, policy | [approvals-permissions.md](approvals-permissions.md) | T3 Code's managed ceiling |
| status dots, working lines, thinking animation | [status-indicators.md](status-indicators.md) | T3 Code's four working phrasings, shimmer rule |
| installers, update failure paths, channels | [updates.md](updates.md) | T3 Code's annotated updater |
| phone, paired devices, linked machines | [remote-mobile.md](remote-mobile.md) | Orca's layout snapshot; T3 Code's phone as a client |
| “does anyone do X at all?” | [features-retinue-lacks.md](features-retinue-lacks.md) | the gap list, smallest first |
| which component library to copy from | [ui-libraries.md](ui-libraries.md) | licence table + Base UI recommendation |
| who these projects are | [projects.md](projects.md) | licence, stars, commit, what to clone again |

## The 10 highest-value ideas, ranked

Ranked by (visible benefit to the owner) ÷ (size of the change), and only ideas that survived reading the source.
“Owner decision” names the AGENTS.md rule that would need changing **before** the work starts; where it says none, the
work fits the existing rules.

### 1. A Windows job object per agent process, plus an ownership record
- **Source:** T3 Code `apps/server/src/process/windowsJob.ts:132`–`161`, `assignDescendants` `:104`–`124`;
  `apps/server/src/process/providerProcesses.ts:17`–`145`. Vibe Kanban `crates/local-deployment/src/container.rs:803`–`809`
  for the post-run sweep.
- **Why:** Retinue kills only the direct child (`crates/retinue-adapter-claude/src/lib.rs:839`, `:842`). Every MCP
  server or `node` worker a CLI starts survives the turn and the app. Two mechanisms fix it: a job object at spawn (catches
  what the CLI starts later, after its launcher exited) and a pid + start-time record (reaps what a crash left).
- **Retinue files:** `crates/retinue-adapter-claude/src/lib.rs`, `crates/retinue-adapter-acp/src/lib.rs`,
  `crates/retinue-adapter-codex/src/lib.rs`, `crates/retinue-daemon/src/sessions.rs` (turn end),
  `crates/retinue-daemon/src/main.rs` (startup reap).
- **Owner decision:** none.

### 2. Stop a CLI the way it can survive: close stdin, SIGTERM the leader, SIGKILL the group
- **Source:** Monocode `crates/monocode-core/src/process.rs:89`–`130`, with the reason at `:92`–`96`: Claude Code
  rotates its OAuth refresh token through a `security -i` child, and a group kill in that window leaves the keychain
  holding a spent token, which signs the account out.
- **Why:** Retinue spawns the same CLI and stops it the same blunt way. A user-visible “I have to sign in again” is one
  bad kill away.
- **Retinue files:** every adapter's stop path; `crates/retinue-adapter-claude/src/lib.rs:996` (`kill().await`).
- **Owner decision:** none.

### 3. `ensure_worktree_exists` instead of “create once and hope”
- **Source:** Vibe Kanban `crates/worktree-manager/src/worktree_manager.rs:86`–`116` (per-path lock, folder *and*
  registration check, recreate), `:113` retry on metadata conflict; T3 Code
  `apps/server/src/workspace/restoreMissingWorktree.ts:53`–`58` (`node_modules`/`.next` leftovers on Windows, a pending
  submodules mark).
- **Why:** Retinue already lists abandoned worktrees, so the failure is live. The Windows leftover rule is the exact
  cause (a junction survives `git worktree remove`, and a link must be deleted as a link).
- **Retinue files:** `crates/retinue-daemon/src/team.rs` (`prepare_worktree`), `crates/retinue-daemon/src/tasks.rs`,
  `apps/desktop/src/ui/AbandonedWorktrees.tsx`.
- **Owner decision:** none.

### 4. A permission ceiling above a bot's mode, with the launcher pinned under it
- **Source:** T3 Code `apps/server/src/policy/policyTemplates.ts:45`–`74` — “the broadest permission mode any thread
  may use, including threads agents and scheduled tasks start… a thread already above it cannot run another turn until
  someone lowers its mode”; `apps/server/src/policy/managedProviders.ts:87`, `:342`–`365` pins binary, args and
  environment, including the bypass flags.
- **Why:** a `bypass` bot on a machine someone else can reach is Retinue's real risk, and a mode the CLI's own
  `--dangerously-skip-permissions` flag can route around is not a ceiling.
- **Retinue files:** `crates/retinue-daemon/src/shared_settings.rs` (`.retinue.json`), `sessions.rs` (turn start),
  `crates/retinue-adapter-claude/src/lib.rs:250` (`permission_args`), `ui/ApprovalRulesPage.tsx`,
  `docs/reference/approval-modes.md`.
- **Owner decision:** **yes** — it constrains what the owner may choose, so it amends the 30 November Full access rule
  and the 31 October `.retinue.json` amendment. The shape to propose: a trusted `.retinue.json` may set a ceiling
  (never raise it above what the app allows), and a linked machine's tier implies one.

### 5. A shell/detail split so the sidebar stops carrying transcripts
- **Source:** T3 Code `packages/contracts/src/orchestrationV2ShellWire.ts:14`–`50`,
  `packages/client-runtime/src/platform/threadCacheEncoding.ts:141`–`198` (identity-keyed encode, 2 ms slices, size cap).
- **Why:** the single largest memory win; Retinue's lazy snapshot already exists but the window leans on the full one.
- **Retinue files:** `crates/retinue-daemon/src/sessions.rs`, `apps/desktop/src/types.ts`,
  `apps/desktop/src/ui/ConversationsPanel.tsx`, `scripts/perf-gate.mjs` budgets.
- **Owner decision:** none.

### 6. Per-driver quota semantics, then a fallback model
- **Source:** T3 Code `packages/shared/src/usageLimits.ts:27`–`79` (Codex `individual` credits block only when there
  are no plan windows; Antigravity's Gemini vs `3p-` pools; OpenCode's `go_*` only for `opencode-go/`), then `:81`–`118`
  (`resolveNewThreadModelSelection` moves a *new* thread to a fallback and reports the reason).
- **Why:** Retinue's quota rows are correct but the *decision* they imply is missing; a full window currently becomes a
  failed turn. The per-driver part is a bug fix; the fallback is a product choice.
- **Retinue files:** `crates/retinue-daemon/src/quota_poll.rs`, `ui/quotaModel.ts`, `ui/QuotaBar.tsx`,
  `crates/retinue-daemon/src/sessions.rs`.
- **Owner decision:** **yes for the fallback** — it decides which provider runs a turn without the person choosing,
  and it spends a different subscription. The per-driver semantics need none.

### 7. Refuse to switch a checkout another conversation is working in
- **Source:** T3 Code `apps/server/src/git/sharedCheckoutGuard.ts:44`–`56`: “'X' is still working in this checkout.
  Wait for it to finish, or use a worktree for a separate branch.”
- **Why:** two bots in one checkout is the failure that corrupts work, and the message teaches the fix.
- **Retinue files:** the daemon's git checkout RPC (`crates/retinue-daemon/src/git.rs`), `ui/ProjectsSidebar.tsx`.
- **Owner decision:** none.

### 8. Three sign-in states from quota, not two
- **Source:** Monocode `crates/monocode-core/src/usage/claude.rs:50`–`72`: an expired access token **with** a refresh
  token is “updates after your next Claude message”, not a sign-out; never refresh or write the token (`:18`–`19`).
- **Why:** Retinue shows “Sign-in needed” for both, which sends someone to a terminal they did not need.
- **Retinue files:** `ui/quotaModel.ts:34`–`42`, `crates/retinue-daemon/src/quota_poll.rs`.
- **Owner decision:** none.

### 9. A remote layout snapshot
- **Source:** Orca `src/main/remote-layout-snapshot` [listing]; OpenHands
  `src/contexts/conversation-websocket-context.tsx:1533` for the reconnect half.
- **Why:** a phone that reconnects should land on the conversation the desktop had open, and a frozen tab should
  resubscribe on `visibilitychange` rather than time out.
- **Retinue files:** `apps/desktop/src/remote/RemoteApp.tsx`, `crates/retinue-daemon/src/remote/`,
  `docs/remote/THREAT_MODEL.md`.
- **Owner decision:** **yes** — the 17 November amendment allows a linked machine to receive *content-free* change
  events. A layout snapshot (conversation id, panel, scroll) is new data crossing the link; it needs a threat-model row
  and the owner's approval, even though it carries no message text.

### 10. A packaged-build startup benchmark with epoch marks
- **Source:** OpenCode `packages/desktop/perf/startup.bench.ts:9`–`25` (the main process writes `entry`, `ready`,
  `window`, `served`, `bundle`, `logging` marks into its log; the bench reads the packaged app's log).
- **Why:** Retinue's perf gate measures the preview and the daemon; nobody measures the installed build the owner
  actually opens.
- **Retinue files:** `crates/retinue-daemon/src/main.rs` (marks), `apps/desktop/src-tauri` (window marks),
  `scripts/perf-gate.mjs`, `.github/workflows/ci.yml` (nightly job).
- **Owner decision:** none.

## Watch items (not in the top 10, but decide before shipping)

- **React Bits' Commons Clause versus the theme market.** The 10 December amendment plans a market selling themes.
  React Bits' licence allows use inside a product but not selling the software itself; a theme that bundles its
  components may be a grey area. Get the owner's read (or a lawyer's) before the market ships anything built on
  `ui/reactbits/`. See [ui-libraries.md](ui-libraries.md).
- **`border-shape` in the installed app.** The corner status card is verified in Chrome/WebView2 158 in the preview
  only; the installed build has not been checked in this lane.
- **Cappy is ambiguous.** `capy.ai` is closed source; `cecon/cappy` is a small MIT VS Code tool. If the owner meant
  the former, the only thing to learn is its product shape (see [projects.md](projects.md)).
