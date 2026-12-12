# Features Retinue lacks

The previous eight files each end with “what to take”. This one is the other half of that question: **what these
projects have that Retinue has no equivalent of at all**, smallest first. Each entry says where it was seen, what
Retinue has instead (if anything), and what it would cost.

Retinue is not behind on everything: it already has the task board, change review, pull requests, terminal, browser,
computer control, skills, memory, connectors, automations, vault, channels, machine links, remote tiers and a preview
harness with a coverage test. None of those appear below.

## 1. A model fallback when the chosen one is exhausted
**T3 Code**, `packages/shared/src/usageLimits.ts:81`–`118`. Retinue shows a full window and then the turn fails with the
provider's error. Cost: a per-bot optional fallback, resolved in the daemon when a new turn starts, with the reason shown
once. Touches `crates/retinue-daemon/src/sessions.rs` (turn start), `quota_poll.rs`, `ui/quotaModel.ts`.

## 2. A permission ceiling above a bot's mode
**T3 Code**, `apps/server/src/policy/policyTemplates.ts:62`–`74` and `policy/managedProviders.ts:87`, `:342`–`365`.
Retinue has three modes per bot and maps them straight into CLI flags
(`crates/retinue-adapter-claude/src/lib.rs:250`) with nothing above them. A trusted `.retinue.json` or a remote tier
could carry a ceiling; today neither does. Touches `crates/retinue-daemon/src/shared_settings.rs`,
`docs/reference/approval-modes.md`, `ui/ApprovalRulesPage.tsx`.

## 3. A shell/detail split for the conversation list
**T3 Code**, `packages/contracts/src/orchestrationV2ShellWire.ts:14`–`50` and the client cache in
`packages/client-runtime/src/platform/threadCacheEncoding.ts:141`–`198`. Retinue's snapshot carries messages per
session. Cost: a second RPC for a transcript and a row type for the list; the largest single memory win available.
Touches `crates/retinue-daemon/src/sessions.rs`, `apps/desktop/src/types.ts`, `ui/ConversationsPanel.tsx`.

## 4. A guard against switching a checkout that another conversation is working in
**T3 Code**, `apps/server/src/git/sharedCheckoutGuard.ts:44`–`56`. The message names the busy threads and offers a
worktree. Retinue's UI offers a worktree but the daemon does not refuse the switch. Touches
`crates/retinue-daemon/src/git.rs` (or wherever `git.checkout` lives), `ui/ProjectsSidebar.tsx`.

## 5. Worktree creation that verifies *and recreates*
**Vibe Kanban**, `crates/worktree-manager/src/worktree_manager.rs:86`–`116`; **T3 Code**,
`apps/server/src/workspace/restoreMissingWorktree.ts:53`–`58`. Retinue can list abandoned worktrees
(`ui/AbandonedWorktrees.tsx`) but has no single “ensure this worktree is real” step. Touches
`crates/retinue-daemon/src/team.rs`/`tasks.rs` (`prepare_worktree`).

## 6. A background-work field on a running turn
**T3 Code**, `packages/contracts/src/orchestrationV2.ts:2825`–`2829` (`pendingRuntimeRequest`,
`pendingBackgroundTasks`) and **OpenBot**'s explicit waits (`src/backend/agent-waits`, listing). Retinue has only a
session state, so “waiting for you” is inferred from permissions. Cost: one field, and the UI can stop guessing.
Touches `crates/retinue-daemon/src/sessions.rs`, `ui/ProBadge.tsx`.

## 7. A cost view with owner-set prices
**T3 Code**, `apps/web/src/components/usage/UsagePriceOverrides.tsx`, `usagePriceTable.ts`, `UsageShareBar.tsx`
(listing). Retinue has the quota strip and a Usage panel but no per-conversation cost, and no place to enter a price the
provider does not publish. Touches `ui/QuotaBar.tsx`, `ui/analyticsFixtures.ts`, `crates/retinue-storage`.

## 8. A quick composer that does not boot the main window
**Monocode**, `vite.config.ts:35`–`42` (its own HTML entry so it “does not boot the whole workspace”). Retinue has a
companion window and a dictation island, but no single-field “send to this bot from anywhere” surface. Cost: one small
page and a hotkey. Touches `apps/desktop/corner-status.html`-style entry, `src-tauri` window code.

## 9. Account transfer between machines
**Monocode**, `crates/monocode-core/src/accounts/transfer/` (listing) — moving the *folder*, never a token. Retinue
supports named account folders (`crates/retinue-daemon/src/accounts.rs:1`–`6`) but no move between machines. Touches
`accounts.rs`, `ui/AccountsPage.tsx`, `docs/remote/THREAT_MODEL.md` (a new egress row).

## 10. A remote layout snapshot
**Orca**, `src/main/remote-layout-snapshot` (listing). A reconnecting phone lands on what the desktop had open. Touches
`apps/desktop/src/remote/RemoteApp.tsx`, `crates/retinue-daemon/src/remote/`.

## 11. A login that can be finished on another device
**Orca**, `src/main/codex-accounts/login/codex-login-session.ts:35`–`60` (`deviceAuth.onPrompt({url, userCode})`).
Retinue's 4 December amendment covers a code pasted to the child on the same machine. Touches
`crates/retinue-daemon/src/signin.rs`, `ui/AccountsPage.tsx`.

## 12. A hang watchdog for the app itself
**Orca**, `src/main/hang-watchdog/` (30 files, listing). A main-thread stall is captured with a stack and a record of
the last incident. Likely not worth it for Retinue yet; listed so nobody claims it was never considered.

## The two ideas deliberately left out

- **Per-task containers** (Vibe Kanban, `crates/local-deployment/src/container.rs`): Retinue's model is a folder on the
  owner's machine. A container changes what “the project” means on every platform and would break the worktree and
  merge flow.
- **A hosted relay** (T3 Code's tunnel, Vibe Kanban's seven relay crates): Retinue's rules forbid sending content
  through a third party, and the two local paths (Tailscale, Native) already work.
