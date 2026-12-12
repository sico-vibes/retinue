# Updates

What this file answers: how does each app ship a new build, and what does it do when the update itself goes wrong?
Retinue ships an installer through `tauri-plugin-updater` and has its own release scripts; the value in prior art is
almost entirely in the *failure* paths.

## What Retinue does today (the baseline)

- `tauri-plugin-updater` 2.10.1 against a GitHub release feed; `scripts/release-windows.ps1`,
  `scripts/update-round-trip.mjs`, `make-update-manifest.mjs`, and `update-round-trip.test.mjs` prove the manifest
  round-trips against the plugin's own reader (`references/verification.md`).
- The release refuses a red commit and a stale version (`release.yml`'s `require-ci`, the round-trip check).
- Coding-agent updates are a separate notice above the sidebar's bottom row, through `runtime.install`
  (3 December amendment; `apps/desktop/src/ui/HarnessUpdatesNotice.tsx`).

## T3 Code — the comments are the design

`apps/desktop/src/updates/DesktopUpdates.ts` is unusually well annotated; each line below is a real failure that
shaped the code:

- **“The Windows installer can take over a minute to replace the app (Defender scans the payload), and an old-version
  launch in that window is not a failed install”** (`:71`). Retinue's installer is NSIS through Tauri; the same window
  exists, and the same wrong conclusion (“update failed”) is one poll away.
- **“Install refreshes before downloading, and a second check could pick a stale, older release”** (`:687`): a
  download found by a check hours ago may be older than the one a fresh check would find.
- **“electron-updater compares a stale feed with the running build, not the retained download”** (`:1127`).
- **“A machine that slept through releases checks when it wakes, not at the next interval”** (`:1193`): a wake event
  triggers a check.
- **“A failed check does not withdraw the offer an earlier check found”** (`:687` region), and **“An offer stays on
  screen while re-checking”** — two rules that stop the UI flickering during a retry.
- **A track switch has a migration floor** (`:9`–`12` region: nightly ↔ stable): “version order alone cannot tell
  whether a Stable knows a Nightly's migrations”, so crossing tracks requires a database check and never goes below
  the release that check cleared. Retinue has one channel; this is the design it would need before a beta/stable split.
- **-install stops sidecars first** (`:1050` region comment): “Stop pooled backends and SSH tunnels before
  `quitAndInstall` can outrun their scope finalizers.” For Retinue: stop the daemon's children (agents, terminals)
  *before* handing over to the installer, or they outlive the app.
- `AUTO_UPDATE_RETRY_DELAY = "2 minutes"` (`:69`) and a single retry after a wake (`:1193` region).

## Orca

- **A required update, with snooze**: `src/main/updater/updater-service.ts:84` `snoozeRequiredUpdate()`, `:92`
  `isNativeUpdateInstallUnderWay()`, `:30` `resolveUpdateInstallMode(isServeMode)` — when the app is acting as a server
  for other devices, the install mode changes.
- **Team policy before quit**: `:96` `applyTeamPolicyBeforeQuit()` — a managed update can defer the quit until policy
  allows it.
- **Updating a remote runtime**, not just the app: `:42`–`62` `getRemoteServerUpdaterSnapshot`, `checkForRemoteServerUpdate`,
  `downloadRemoteServerUpdate`, `installRemoteServerUpdate`. This is the shape Retinue needs if a linked machine is
  ever to be updatable from the machine in hand (17 November amendment makes the reverse possible already).
- **Linux packages get instructions instead of an auto-update**: `:100` `getLinuxPackageInstallInstructions()`, `:104`
  `showLinuxPackage()` [read/grep]. Honest: an AppImage does not self-update; say so.

## Monocode

- `crates/monocode-core/src/app_update/{mod.rs,install.rs}` [listing]: the installer is spawned in its own process group
  (`mod.rs:218` `.process_group(0)`) so a helper it starts cannot take the app down with it.
- `crates/monocode-core/src/harness_updates.rs` [listing]: the *agent CLI's* update, separate from the app's — the same
  split Retinue made on 3 December with `HarnessUpdatesNotice`.

## OpenCode, OpenBot, OpenHands, Vibe Kanban, Cappy, Synara

- **OpenCode** updates its CLI by npm/bun and the desktop by electron-updater; nothing notable beyond that in what I
  read [listing].
- **OpenBot**: Electron + electron-updater [listing].
- **OpenHands**, **Vibe Kanban**, **Cappy**, **Synara**: no update material in the folders I read [listing].

## What Retinue should take

1. **A wake-triggered check and a 2-minute retry** (T3 `:69`, `:1193`): cheap, and it fixes the most common “it says
   it can't check” report on a laptop.
2. **Never withdraw an offer on a failed check** (T3 `:687` region): the card should say “checking failed, last found
   v…” rather than vanish.
3. **Stop the daemon's children before the installer runs** (T3 `:1050` region): agents and terminals must not survive
   the app.
4. **A migration floor before any channel split** (T3 `:9`–`12`): do not add a nightly channel until a database check
   gates the switch.
5. **Remote update, read-only, for a linked machine** (Orca `:42`–`62`) — later, and only after the machine-link threat
   model gains the row.

## What not to copy

- Orca's combined “serve mode” install semantics: Retinue's web listener is a tab over the same daemon, so there is no
  second app to keep serving during an update.
- A required update with no off switch: Retinue's owner is one person; a snooze is enough, but a *forced* update on a
  machine mid-task would be worse than a stale one.

## Still open

- Whether Retinue's installer already stops `retinued` and its children; the NSIS template is vendored on the
  theme-packs branch (`docs/plans/cleanup-2026-12/tauri-nsis-2.12.1/installer.nsi`), so the answer is readable there.
- The exact WebView2/Defender delay on this machine: the release checklist has install times but not a per-step one.
