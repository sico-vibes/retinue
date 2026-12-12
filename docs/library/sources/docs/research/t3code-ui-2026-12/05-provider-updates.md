# 5. Provider and CLI updates

T3 Code: `apps/web/src/components/SidebarUpdatePill.tsx`, `SidebarUpdateCapsule.tsx`, `UpdateEverythingDialog.tsx`, `updateEverything.logic.ts`, `apps/server/src/provider/providerMaintenanceRunner.ts`. Retinue: `apps/desktop/src/ui/UpdateBadge.tsx`, `CliUpdatesNotice.tsx`, `HarnessUpdatesNotice.tsx`, `ProvidersPage.tsx`, `App.tsx`. The behaviour-level T3 study is [`../providers-2026-12/t3code-cli-updates.md`](../providers-2026-12/t3code-cli-updates.md); this file answers placement.

---

## What T3 does, in one paragraph

One control at the **bottom of the sidebar** notices that an app, a server or a provider CLI is behind. It has a state per situation: plain (nothing), spinning (checking), filled (app update), "everything" (provider updates), and a **capsule** while a run is in progress (`SidebarUpdatePill.tsx:221-385`, `SidebarUpdateCapsule.tsx:109-170`). Clicking opens a confirm dialog that lists **what will be skipped and why**, and counts the running threads the restart will interrupt (`UpdateEverythingDialog.tsx:255-349`). One run updates providers, then servers, then counts down five seconds and installs the app last (`updateEverything.logic.ts:466-512`). A provider update waits behind a live turn in adopt mode, or lands beside the runtime in managed mode (`providerMaintenanceRunner.ts:643-647`; `ProviderInstallationGate.ts:7-70`). Settings › Providers repeats a per-provider "Update now" (`ProviderUpdatesAction.tsx:127-165`).

The details are in the sibling file; do not re-derive them. **Caveat on line numbers:** the T3 `path:line` citations in this paragraph are the sibling study's, read at commit `97d3851` (2026-12-03); I re-read the T3 tree at `cc8599f` only to confirm the shape, and I did not re-open every `SidebarUpdatePill` line. The Retinue line numbers below were re-checked in this checkout at `f2308072`.

---

## What Retinue does today

### Two different places for "something is newer"

**The app update is top-right.** `UpdateBadge` renders inside `.header-update` in the main header (`App.tsx:3435`). It has states for downloading (a real bar and a percentage), ready ("Restart to update"), installing ("Restarting…"), error (`UpdateBadge.tsx:143-169`), and a 12-second "Updated to …" notice after a quiet update (`:103-107, 137-141`). It is compact below 1180px (`:58-78`). The install confirmation is `UpdateDialog.tsx`.

**The coding-agent updates are a floating card above the sidebar's bottom row.** `CliUpdatesNotice` mounts at `App.tsx:3390` (`inDesktop`), anchors to the sidebar's bottom row (`CliUpdatesNotice.tsx:78-108`), and lists each provider with `installed → latest` (`:197-220`). It has per-row phases (`queued`, `downloading`, `checking`, `installing`, `done`, `failed`, `skipped`, `:28`), a dismiss that lasts until a newer version (`:32-37, 202`), `Update all` whose label is never a bare number (`:51-57`), blocked reasons ("Waits for its current turn", "Needs your OK once", "Retinue cannot update this copy", `:39-46`), and a finish sentence (`:71-76`). It is a good component; it is simply in a second place.

**Settings has a third path.** `HarnessUpdatesNotice.tsx` is the old per-harness npm notice (Claude/Codex/OpenCode only), and `ProvidersPage.tsx:66-73` has per-provider `Install…`/`Update…` dialogs through `AgentInstall`.

### The governance conflict to resolve

The 3 December 2026 amendment says: "**Coding-agent updates show above the sidebar's bottom row.** When an installed agent has a newer version, a notice lists each one with both versions and **Update all**…" (AGENTS.md). The owner's request of 10 December 2026 is the opposite: "provider (coding-agent CLI) updates offered from the top-right corner, like the app-update badge".

**Recommendation:** the newer instruction wins for placement, and the amendment should be edited to say "in the top-right Updates control" once the owner confirms. Do not ship both placements; two notices for the same fact is exactly the inconsistency the owner is asking to remove. This is a wording change in `AGENTS.md` and `design-language.md`, not a second feature.

### What the daemon already provides

- `runtime.updates.list`, `runtime.updates.check`, `runtime.updates.installAll` (`tiers.json:334-353`), built on `runtime.install.plan/install/status/cancel/remove` (`:299-330`).
- Events `runtime.updates.changed` and `runtime.install.changed` (`tiers.json:2376-2377`).
- A periodic check 5 minutes after start and every 6 hours, and per-provider `agents.<provider>.mode`, `.consent`, `.autoUpdate` (`crates/retinue-daemon/src/agent_install.rs:1722-1753, 226-234`).
- A plan that knows `runs_turn` and refuses an adopt-mode install while a turn runs (`:487-494, 956-958`).

So the top-right control needs **no new backend**. It needs one component and one popover.

---

## Recommended design: one top-right Updates control

### Placement and shape

- Render one `UpdatesControl` in `.header-update`, replacing the current `<UpdateBadge …>` at `App.tsx:3435`.
- It is a **rounded rectangle**, like every Retinue control, not a circle. It uses `--surface-raised`, `--line`, `--text-*` and the existing `.primary-button.small` / `.ghost-button.small` classes.
- It renders **nothing** when there is nothing to update. An always-visible "Check for updates" icon is T3's choice; Retinue's header should stay quiet.

### States

| State | Badge | Click |
|---|---|---|
| Nothing | nothing | — |
| App update downloading | the current `UpdateBadge` downloading state (bar + %) | opens the popover |
| App update ready | "Restart to update" (current) | opens `UpdateDialog` (current) |
| Agent updates only | "2 agent updates" with an up-arrow, `--text-2` | opens the popover |
| App + agents | "Updates · 2 agents" with a dot | opens the popover, grouped |
| Running | "Updating 1 of 2 · Codex" with a thin indeterminate bar | opens the popover for per-row progress |
| Finished | "Updated Codex." for 12s (same duration as `UPDATED_NOTICE_MS`, `UpdateBadge.tsx:21`) | dismiss |
| Error | "Update failed" in quiet text | opens the popover with the failure sentence |

Never show a bare number (owner, 4 December 2026, recorded in `CliUpdatesNotice.tsx:51-57`). "2 agent updates" is a sentence; "2" is not.

### The popover

One popover, two groups:

1. **Retinue** — the app update row, with version and the normal restart action.
2. **Coding agents** — one row per provider: logo, name, `0.130.0 → 0.133.1`, mode (adopt / manage), and either a switch-like action or the blocked reason.

Rules:

- A blocked row stays visible with its sentence; it is not dropped from the list. "Waits for its current turn" and "Needs your OK once" are the two most important (`CliUpdatesNotice.tsx:39-46`).
- A skipped row says why, behind a "N skipped" disclosure if the list grows, as T3 does (`UpdateEverythingDialog.tsx:255-280`).
- `Update all` runs the rows the daemon will actually install. If only one is installable, label it "Update Codex" (`:51-57`).
- Per-row progress lives **inside the popover**: `Waiting`, a bar with `%`, `Checking…`, `Installing…`, `Done`, `Failed`. The badge outside shows only the count and the current provider.
- `Retry` retries failed rows only; `Dismiss` removes settled rows. Do not offer "copy this command"; the daemon owns the install.

### What happens to the sidebar card

- **Main window:** remove the floating `CliUpdatesNotice` mount (`App.tsx:3390`). Keep the component and its tests for the companion window and the browser preview if either has no header; the companion is a separate window and should not grow a header badge.
- **Companion:** if the companion needs to say an agent is behind, put one quiet line in its own settings/status area, not a floating card over the chat.
- **Settings › Coding agents:** keep the per-provider `Update…` button (`ProvidersPage.tsx:69-73`) as the manual path. Remove `HarnessUpdatesNotice` once the daemon's `runtime.updates.*` covers its three providers, so there is one source of truth.

### Why the top-right is the right place

- It is where the owner already looks for "the app has an update" (`UpdateBadge`), so one place answers both questions.
- It does not cover the sidebar's bottom row, which is where the profile, Remote chip and usage meter live (`CliUpdatesNotice.tsx:87-93`).
- It survives the conversations panel being hidden and the sidebar being collapsed, which the floating card does not.
- It matches the owner's words on 10 December 2026.

### Effort and risk

- **Effort:** M. One new component, one popover, reuse `UpdateBar` and the row phase type from `CliUpdatesNotice.tsx:28`. Delete one mount.
- **Risk:** the top bar is narrow at 1180px and below (`COMPACT_BADGE_QUERY`, `UpdateBadge.tsx:63`). The agent variant must compact to an icon plus "Updates" without hiding the app restart action. Test at 1180, 1000 and 900px.
- **Risk:** the companion and the browser preview have no `.header-update`. Render the control only in the main desktop window, as `UpdateBadge` already checks `isCompanionWindow()` (`:29-31, 131`).

---

## Ranked changes

| Rank | Change | Value | Effort |
|---|---|---|---|
| 1 | One `UpdatesControl` in `.header-update` for app + agents | 4 | M |
| 2 | A single popover with a Retinue group and a Coding agents group | 4 | S–M |
| 3 | Keep blocked/skipped rows and their sentences in the popover | 3 | S |
| 4 | Per-row progress in the popover; badge shows count and current provider only | 3 | S |
| 5 | Remove the floating sidebar mount and the old `HarnessUpdatesNotice` | 2 | S |
| 6 | Update the 3 December amendment and design-language once the owner confirms placement | 2 | S |

---

## What not to copy

- T3's round pill icon and its "everything" icon. Retinue uses rounded rectangles and words.
- Its five-second restart countdown inside the same run. Retinue's app update already has `UpdateDialog` and `Restart to update`; do not merge the restart into the agent run.
- Its per-machine fleet table. Retinue is one machine (plus linked machines that update themselves); a fleet table would imply control Retinue does not have.
- Its always-visible "check for updates" icon. The periodic check already exists; the header should be quiet until there is something.
