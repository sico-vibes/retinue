# How T3 Code notices a newer CLI and updates them all from one button

Research for the Director and the frontend, 3 December 2026. Research only. Read at `pingdotgg/t3code` commit `97d385152c80d4d8b9741d8b5bc28b53218fc0b1` (2026-12-03).

Markers: **[code]** `path:line` at that commit. **[docs]** `docs/user/*.md` in the same tree. **[measured]** not used here. **[inference]** my reasoning.

**Scope.** Behaviour only: what the app shows, when, in what order, and what it refuses to do. Not the look: T3 draws a round icon in the sidebar and Retinue's design language forbids circles for controls, so the shape will differ while the behaviour should not.

---

## 1. Where it lives, in one paragraph

Provider updates are a **server** feature, exposed in the **bottom of the sidebar** as one round icon button, and confirmed in a dialog. The same button also updates the connected servers and (on desktop) the app itself, in one run, in a fixed order. The server does the work; the window only shows state and sends the command. That separation matters for Retinue, whose daemon is already the right process to run an installer.

---

## 2. Noticing that a CLI is behind

### 2.1 The version the app knows

Each provider reports `installedVersion` (what the binary says now) separately from `version` (the newest known). A provider is "behind" when `installedVersion !== version` and its **`versionAdvisory.status === "behind_latest"`** **[code]** `apps/server/src/provider/providerMaintenanceRunner.ts:96-100, 296-298`. The advisory also carries `current`, `broken`, `unsupported` — a version the app should not install gets a message ("This version is no longer recommended…") and is never offered **[code]** `:575-593, 565-580`.

### 2.2 The lookup, cached and shared

`ProviderLatestVersions` is a per-key cache: **1 hour** for a found version, **1 minute** for "none found", one lookup in flight per key, a killed lookup does not kill the shared one, and `lastKnown` keeps the last non-null answer so a network blip does not flicker a known update away **[code]** `packages/provider-core/src/server/ProviderLatestVersions.ts:12-13, 77-99, 41-49`.

### 2.3 What triggers a check

- **A refresh of provider status**: `refreshModels: true` in the client "always drops the server's hour-long latest-version cache" **[code]** `apps/web/src/components/ProviderUpdatesAction.tsx:26-27`.
- **A provider's own update check**, rate-limited, only when the setting is on: "Provider update checks in **Settings → Maintenance** must be enabled to fetch model catalog updates" **[docs]** `updating.md:41`; the gate is `enableProviderUpdateChecks`, and installation watchers fork `checkForUpdate` when it is true **[code]** `apps/server/src/provider/Driver.../AntigravityDriver.ts:694-698, 776-788`; `providerInstallation.ts:179-194`.
- **Opening a provider's install/update panel**: "Watching an installation is when its owner can act on an update, so the lookup runs then, in the background, unless update checks are off" **[code]** `providerInstallation.ts:177-182`.

### 2.4 What the person sees before clicking

The sidebar button's tooltip is the summary line ("N provider updates" is folded into the run summary), and **hovering opens a popover of release notes** when the *app* has an update; provider-only updates are summarised in the tooltip and the dialog **[code]** `SidebarUpdatePill.tsx:265-287, 589-608`. The user doc states the intent plainly: "Hover to preview what will update; click while running to view per-machine progress or retry failures." **[docs]** `updating.md:9`

---

## 3. The button, its states and its copy

One control at the **bottom of the sidebar** ("Click the **Update** button at the bottom of the sidebar (web or desktop)") **[docs]** `updating.md:7`.

| State | What it shows | What a click does |
|---|---|---|
| Idle, nothing to update | a plain icon, tooltip "Check for updates" | runs an app check and a provider check together; the icon spins while checking |
| Checking | animated icon; disabled | nothing (disabled) |
| App update available | filled icon, tooltip from the update state | **download** (desktop) |
| App update downloaded | "downloaded" icon | **install**, after a confirm dialog |
| Provider updates available (no app update) | "everything" icon; tooltip is the run summary, e.g. "3 provider updates" | opens the **confirm dialog**, and refreshes the provider list *while the dialog is open* so rows that appear late are included |
| Running | replaced by a **capsule**: label, elapsed, one action ("Later" / "Retry" / "Dismiss") | opens the same popover with per-machine status |
| Finished | capsule or toast | dismiss |

Sources: **[code]** `SidebarUpdatePill.tsx:221-385`, `SidebarUpdateCapsule.tsx:109-170`.

**Three behaviours worth copying exactly:**

1. **The confirm dialog is opened after a fresh check, not before.** With no app update on offer, the click starts `bridge.checkForUpdate()` and `checkProviderUpdates({quiet:true})` **while the dialog is already open**, and the dialog says "Checking for more…" until they settle (`UpdateEverythingDialog.tsx:182-185`) **[code]** `SidebarUpdatePill.tsx:303-316`.
2. **The dialog lists what will be skipped, with reasons**, behind a collapsible "N skipped" row: offline machines, manual-only installers, a Mac that must switch track on that Mac **[code]** `UpdateEverythingDialog.tsx:255-280`; reasons come from the planner (`updateEverything.logic.ts:400-455`).
3. **The dialog counts the running threads that the run will interrupt**, separately from those that can resume: "3 running threads will be interrupted. 2 can resume after the restart." A machine that is only being updated (not restarted) counts as "running" but says so per row **[code]** `UpdateEverythingDialog.tsx:289-321, 335-349`.

---

## 4. "Update all": the sequence

The planner is `runUpdateEverything`, and its doc comment is the contract: *"Finish provider installs before server restarts; servers stage meanwhile and each server's update waits only on its own stage. Install this app last when localReady; failed downloads skip only that install."* **[code]** `updateEverything.logic.ts:466-486`

The order, step by step:

1. **Stage servers** (only where the server advertises `serverUpdateStaging`), concurrently, in the background; each stage promise is caught so a failed stage cannot abort the run **[code]** `useUpdateEverything.ts:225-244`; `updateEverything.logic.ts:476-478`.
2. **Download the app update** (desktop) in parallel with everything else. A failed download skips only the app install **[code]** `updateEverything.logic.ts:479-484`.
3. **Update providers**, all machines at once, **one update per provider** (the server joins concurrent callers per provider, `providerMaintenanceRunner.ts:381`). This runs *before* any server restart so a CLI update is never cut off by a restart.
4. **Update servers**, each waiting on its own stage, in parallel across machines.
5. **Install the app last**, after a **5-second countdown** (`UPDATE_RESTART_DELAY_MS = 5_000`) during which the capsule says "restarts in Ns" and offers **Later** **[code]** `useUpdateEverything.ts:43, 278-287`; `SidebarUpdateCapsule.tsx:61-76`. If the person chooses Later, the run closes and nothing is lost.

The run's phases are literally `providers → servers → countdown → installing` **[code]** `updateEverything.logic.ts:512`, and the capsule labels them: `providers` = "…", `waiting`, `downloading N%`, `restarting`, `done`, `failed` **[code]** `:488-494, 596+`.

### 4.1 One provider's update, server side

`providerMaintenanceRunner.ts`, in order:

1. "Checking for the latest version" **[code]** `:519`
2. Offered a specific `targetVersion`? verify the compatibility advisory accepts it; otherwise abort with a sentence (`:570-593`).
3. Already current? "Already up to date." (`:595-629`)
4. "Waiting for running provider work to finish." then the installation gate, then "Running `<command>`" (`:631-642`).
5. Exit code non-zero → `failed`, with the **last line that names an error** as the message and bounded output (`:649-665, 273`).
6. "Verifying the installed version" — re-probe and require the new version, or answer `unchanged` with one of: "Update command completed, but T3 Code still detects an outdated provider version.", "…could not verify the provider version.", or "OpenCode CLI updated. Restart the configured local OpenCode server to use the new version." (`:667-723, 91-92`)

Constants: **30-minute** timeout ("Native updaters (`claude update`) download a ~300 MB binary without printing progress, and killing one mid-download leaves a truncated binary that the next run treats as installed"), **10 000 bytes** of output kept, progress at most **once a second**, **200 characters** per progress line, a partial line capped at **4 KiB** **[code]** `:43-48`.

### 4.2 The running-turn guard, precisely

Two different mechanisms, and the distinction is the useful part:

- **The owner's own CLI copy (adopt): ** the update **waits** behind in-flight work. `ProviderInstallationGate.update` holds a turnstile so new executions queue behind the update, and waits for the instance's `room` permits, which every execution holds while it runs **[code]** `ProviderInstallationGate.ts:7-70`. The status line during the wait is "Waiting for running provider work to finish." The intent: never replace the binary under a live turn.
- **A managed install: ** it lands **beside** the running runtime, so nothing drains and nothing waits (`providerMaintenanceRunner.ts:643-647`: "A managed install lands beside the runtime that open sessions hold, so nothing drains").

Then the user-facing rule: "Running chats keep using their current CLI until they end; new sessions and model catalogs refresh automatically." **[docs]** `updating.md:41`

### 4.3 Progress and failure, as shown

- **Capsule** (replaces the button during a run): label, the slowest machine's status in an alert tone, elapsed seconds for the slowest, and one inline action **[code]** `SidebarUpdateCapsule.tsx:55-76, 125-184`.
- **Popover from the capsule**: a line per machine — label, status (`waiting`, `providers`, `downloading`, `restarting`, `done`, `failed`), elapsed; the failure sentence under the row; "This app" first with its own status **[code]** `SidebarUpdateCapsule.tsx:185-240`; `updateEverything.logic.ts:488-494`.
- **Retry** retries only the failed **server** rows, skipping any that came back on the target version already **[code]** `updateEverythingRun.tsx:85-150`.
- **Dismiss** removes settled rows, leaving live ones **[code]** `updateEverythingRun.tsx:152-161`.
- **A final toast** summarises: app, servers, providers, failures **[code]** `updateEverythingRun.tsx:292-304`; `getUpdateEverythingToastView` in `updateEverything.logic.ts`.
- **Across the app's own restart** the result is saved in `localStorage` with a 10-minute freshness window and re-shown on the next launch, along with the still-running server rows (32-minute handoff timeout) **[code]** `updateEverythingRun.tsx:207-230, 422-451`.
- If the app restarted into an older version than it installed: toast "Update did not apply. T3 Code is still on X. Install Y again from the update button." **[code]** `updateEverythingRun.tsx:431-448`.

---

## 5. Two smaller screens that do the same job alone

- **Settings › Providers**: a per-provider **Update now** and an **Update all** across connected environments. "Running chats keep using their current CLI until they end" is repeated there **[docs]** `updating.md:41`; the component is `ProviderUpdatesAction.tsx`, which shows the tooltip "machine: Provider, Provider" and a button that becomes "Updating…" while it runs **[code]** `ProviderUpdatesAction.tsx:127-165`.
- **Settings › Environments**: per-server "Update server" **[docs]** `updating.md:28-34`.

---

## 6. What Retinue already has, and the gap

Retinue is further along than the November report assumed. Checked in this checkout:

| Piece | Where it already exists |
|---|---|
| Per-provider install/update, windowless, digest-checked, with a consent card | `crates/retinue-daemon/src/agent_install.rs` (`runtime.install.plan/install/status/cancel/remove` at `:380-386`), `apps/desktop/src/ui/AgentInstall.tsx` |
| Newer-version comparison | `agent_install.rs:1759-1770` (`is_newer`); plan carries `version`, `installed_version` |
| A periodic check (5 min after start, then every 6 h) that updates only when keep-up-to-date is on | `agent_install.rs:1722-1753` (`auto_update_once`) |
| Per-provider settings keys | `agents.<provider>.mode`, `.consent`, `.autoUpdate` (`agent_install.rs:226-234`) |
| Running-turn knowledge in the plan | `plan.runs_turn`, `provider_has_running_turn` (`agent_install.rs:487-494, 518`); an adopt-mode install is refused while a turn runs (`agent_install.rs:956-958`), a managed one proceeds |
| A per-provider list with Install…/Update… buttons | `apps/desktop/src/ui/ProvidersPage.tsx:68-73` |
| An old per-runtime notice with its own npm lookup | `apps/desktop/src/ui/HarnessUpdatesNotice.tsx` (Claude/Codex/OpenCode only; "Harness update available") |

**The gaps, stated plainly.**

1. **No "there is an update" anywhere outside Settings.** Nothing in the shell says a CLI is behind; `HarnessUpdatesNotice` lives in Settings › Agents and is the old npm path.
2. **No "update all".** Each provider is updated one dialog at a time.
3. **No run state to show.** `runtime.install` starts a job and `runtime.install.status` answers per job; there is no single "the fleet update" object with per-provider rows, phases and a terminal summary.
4. **The check is not announced.** `auto_update_once` runs on a timer and starts installs only when `autoUpdate` is on, but it never publishes "there is a newer version" for the UI to read.

---

## 7. The design to build, in behaviour

**One footer control, above the Settings row**, that appears only when at least one enabled provider has `plan.version` newer than its installed version.

1. **Appearance.** A small button with a count: "2 updates". No polling loops beyond the existing 6-hour pass; add one check at startup and after any install.
2. **Tooltip on hover** lists each provider and both versions: "Codex 0.171.0 → 0.172.1". If one is adopt-mode with a turn running, the tooltip says "Codex waits for its current turn". (Retinue has no remote machines, so there is no fleet table to show.)
3. **Click** opens a confirm dialog:
   - the list, one row per provider: name, `installed → latest`, mode (adopt/manage/link);
   - a collapsible "N skipped" with the reason (`page`-only providers such as Cursor and Antigravity today, a system-wide install, insufficient space);
   - the running-turn sentence for adopt rows only: "1 running turn on Codex. It finishes before the update starts.";
   - **Cancel** and **Update all**; **Update all** disabled while the list is empty.
4. **On confirm**, one daemon call starts the run (`runtime.update.all` below) and the footer control becomes a capsule: "Updating 1 of 2 · Codex", then "Checking…", then "Done".
5. **Order, per provider, in parallel, capped at one job per provider**; adopt rows wait for their turn to end (the existing plan already refuses), managed rows proceed at once.
6. **Failure** keeps the row with its sentence and offers **Retry** (failed rows only) and **Dismiss** (settled rows only). No dialog with a command to copy.
7. **Finish** posts one toast: "Updated Codex and Claude Code." or "Codex updated. Antigravity could not be updated: the download did not match the publisher's checksum."

That is T3's behaviour with Retinue's vocabulary and one structural simplification: no servers, no app restart countdown, no per-machine table.
