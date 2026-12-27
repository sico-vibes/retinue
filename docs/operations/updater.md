# Auto-update and release contract

> **What this is:** The auto-update contract: decisions, channels, app behaviour, commands and the release process.
> **Status:** current
> **Last updated:** 2026-12-03

Goal: any release published to the Retinue repository (stable or beta) can be found, downloaded and installed from inside the app.

## Decisions

- Update source: GitHub Releases of `sico-vibes/retinue` (the repository becomes public for this; the app downloads with no login or token).
- Mechanism: the Tauri v2 updater plugin (`tauri-plugin-updater`) plus `tauri-plugin-process` (relaunch). Updates are verified with a minisign signature (the Tauri updater key pair). This is NOT Windows code signing: installers stay unsigned by a certificate, so Windows SmartScreen may warn on a first manual install. The updater key is separate and mandatory.
- Windows bundle target: `nsis` only (the NSIS installer is the updater artifact). MSI is dropped: it cannot carry a `-beta.N` pre-release version.
- Installer mode for updates: **`quiet`** (3 December 2026), which runs the installer with `/S /R`: no window, no questions. The confirmation is Retinue's own dialog, and the installer's `/R` reopens the app. It replaces `passive`, whose small progress window was the "new installer window" the owner did not want. Quiet cannot request elevation by itself, which is why the per-user install stays (`bundle.windows.nsis.installMode: "currentUser"`): a per-user install writes only to `%LOCALAPPDATA%` and `HKCU`, so nothing needs to elevate. A per-machine install inherited from an older copy would make quiet fail silently; the update marker below is what makes that visible.
- The app never calls `relaunch()` on Windows. The plugin starts the installer and exits with `std::process::exit`, so `relaunch()` would start a second instance while the installer is still replacing files, and the single-instance plugin would swallow it. The relaunch is the installer's `/R`.
- The shell stops its daemon before the plugin exits, through `on_before_exit` on the updater builder (`src/updates.rs` `perform_check`; the body is `stop_daemon_for_update` in `src/lib.rs`), rather than leaving it to the daemon's parent watchdog.
- Versions are semver. `0.1.0-beta.1 < 0.1.0-beta.2 < 0.1.0`. The version lives in `package.json` (root and apps/desktop), `apps/desktop/src-tauri/tauri.conf.json` and the Cargo workspace version, and they must always match (the release script checks this).

## Channels

| Channel | Gets | Manifest URL |
| --- | --- | --- |
| `stable` | non-pre-release releases only | `https://github.com/sico-vibes/retinue/releases/latest/download/latest.json` |
| `beta` (default while only betas exist) | every release, beta or stable | `https://github.com/sico-vibes/retinue/releases/download/channel-beta/latest.json` |

`releases/latest` ignores pre-releases, so the `stable` URL only resolves once a normal release exists (a "not found" there is reported as "no stable release yet", never as an error banner). `channel-beta` is a rolling pre-release whose only job is to hold the newest `latest.json`; the release script uploads `latest.json` to it (replacing the old one) for EVERY release, and also attaches `latest.json` to the release itself. Installer download URLs inside the manifest point at the specific release's asset.

Manifest format (Tauri updater static JSON): `{ "version", "notes", "pub_date", "platforms": { "windows-x86_64": { "signature": "<contents of the .sig file>", "url": "<release asset URL of the NSIS .exe>" } } }`.

## App behaviour

- Preferences (persisted on the device, in the same place the existing `closeToTray`/companion preferences live): `channel` (`stable`|`beta`, default `beta`) and `autoCheck` (bool, default true).
- Background checker (Rust): first check about 30 s after start, then every 4 hours, only when `autoCheck` is true. A found update emits `retinue-update-available`. Never installs on its own; the user chooses Install.
- Manual "Check now" works regardless of `autoCheck`.
- Install: downloads with progress events, then writes the update marker and runs the quiet installer, which closes and relaunches the app. The UI asks first (the badge opens a confirm dialog; Settings › Updates asks when a session is running), because the daemon and running turns end when the app exits.
- The update marker: `%LOCALAPPDATA%\Retinue\update-in-progress.json`, holding only `{from, to, startedAt}`. It is written before the installer starts (`src/updates_marker.rs`). The next start reads it, compares its own version with `to`, **deletes it whatever it says**, and reports `retinue-updated {from, to}` or `retinue-update-incomplete {from, to}` when the window has painted. Quiet mode removes every visible failure surface, so this file is the only thing that can tell the owner "the update did not finish". It holds no path, message or installer output.
- A crash after the new version starts but before the marker is cleared cannot make a healthy app complain: a version equal to `to` settles as updated, and the marker is gone after one start.
- Failure handling: network failure, bad signature, missing manifest and no-stable-release are shown as short safe messages, never raw error text, and never block the app. A downgrade is never offered (the plugin compares versions).
- Dev builds (`desktop:dev`) report "Updates unavailable in development builds" and never check.

## Tauri commands and events (UI contract)

Commands (invoke names, camelCase arguments, JSON results):

- `updates_get_state` -> `{ currentVersion: string, channel: "stable"|"beta", autoCheck: boolean, lastCheckedAt: string|null, available: UpdateInfo|null, devBuild: boolean }`
- `updates_set_preferences { channel?: "stable"|"beta", autoCheck?: boolean }` -> the new state (invalid channel -> `invalid_argument`).
- `updates_check` -> `{ status: "up_to_date"|"available"|"no_stable_release"|"error", update?: UpdateInfo, checkedAt: string, error?: string }` where `error` is one of the fixed strings `network`, `signature`, `manifest`, `unavailable`.
- `updates_install` -> resolves when the installer has been launched (the app then exits); rejects with `{code, message}` using the same fixed error strings plus `no_update`.
- `updates_startup_outcome` -> `{ outcome: "updated"|"incomplete", from: string, to: string } | null`: the last silent install's verdict, for a Settings page that mounts after the startup event has gone out (Settings loads its screens on first use). `null` when the last start found no marker.

`UpdateInfo = { version: string, notes: string|null, pubDate: string|null, channel: "stable"|"beta" }`.

Events (listen names): `retinue-update-available` (payload `UpdateInfo`), `retinue-update-progress` (payload `{ phase: "downloading"|"installing", downloadedBytes: number, totalBytes: number|null }`), and the two startup verdicts `retinue-updated` and `retinue-update-incomplete` (payload `{ from: string, to: string }`), each emitted once when the main window reports its first paint.

## Installer and desktop shortcut (3 December 2026)

- **Branding by configuration only.** `bundle.windows.nsis` carries `installerIcon` and `uninstallerIcon` (both `../../../assets/icon/retinue.ico`) and `headerImage` (`installer/header.bmp`, 150 × 57) / `sidebarImage` (`installer/sidebar.bmp`, 164 × 314). The two bitmaps in `apps/desktop/src-tauri/installer/` are **placeholders**: a flat `#0e0e0e` field (the app's `--surface-app`), 24-bit, no alpha, nothing drawn on them, until the art is drawn at those exact sizes. BMP only: Tauri passes the path to `MUI_HEADERIMAGE_BITMAP` and `MUI_WELCOMEFINISHPAGE_BITMAP`, and NSIS loads those as bitmaps, so a PNG fails in `makensis`.
- **The paths are relative to `apps/desktop/src-tauri`, not the repository root.** Verified in the bundler's own source (tauri-cli 2.12.1): `crates/tauri-cli/src/bundle.rs` runs `set_current_dir(dirs.tauri)` before `tauri_bundler::bundle_project`, and the bundler canonicalises each NSIS path from the current directory (`crates/tauri-bundler/src/bundle/windows/nsis/mod.rs`). A missing file fails the build at `dunce::canonicalize`, naming the key.
- **The desktop shortcut is the stock finish page's checkbox**, checked by default on a manual install. Every in-app update passes `/UPDATE`, and the stock template's `CreateOrUpdateDesktopShortcut` returns immediately then, so an update never creates, moves or deletes the shortcut, and an uninstall removes it only when it points at that install. With `quiet` (silent) and `passive` there is no finish page, so neither creates a shortcut.
- **A remembered shortcut choice needs a forked template, not a hook.** The stock template defines `MUI_FINISHPAGE_SHOWREADME_FUNCTION` unconditionally (`crates/tauri-bundler/src/bundle/windows/nsis/installer.nsi` lines 411-413, no `!ifndef`), and MUI2's `MUI_PAGE_FUNCTION_CUSTOM` `!undef`s each `MUI_PAGE_CUSTOMFUNCTION_*` after the first page that uses it (`Contrib/Modern UI 2/Pages.nsh` lines 105-109) — and the welcome page is inserted first. So an `installerHooks` file (the only four hooks are `PREINSTALL`, `POSTINSTALL`, `PREUNINSTALL`, `POSTUNINSTALL`) cannot see or pre-seed the finish page's checkbox. No hook ships. `retinue-installer.md` §3.2 (one custom page in a forked `installer.nsi`) is the way to remember the answer; it is a separate change.
- **Demo coverage.** The rule "everything is demoable" (AGENTS.md, 21 November 2026) covers the app's screens. The Windows installer is not part of the app bundle and cannot be drawn in the preview; its screens are checked by `scripts/installer-smoke.ps1` and by eye, which is the reason this is not a demo entry.
- **The smoke script.** `npm run installer:smoke` (`scripts/installer-smoke.ps1`, opt-in, never CI — it needs an interactive desktop): installs silently into a temp folder with `/S /NS /D=…`, runs the installer again over that copy with `/UPDATE`, asserts nothing was removed and the recorded install location is unchanged, asserts the owner's desktop shortcut (if any) was not touched, uninstalls, asserts the app and the uninstall entry are gone, and restores the two registry keys and the Run value it had to borrow. It cannot prove a real in-app update. With `-Start` it also opens the installed app on an empty database and waits for its own daemon and a window that stays open; the release runs that on its throwaway Windows machine.

## Release process (scripts/release-windows.ps1)

1. Verify a clean working tree on `main`, matching versions everywhere, the given tag does not exist, and `gh` is authenticated.
2. Read the updater private key and password from outside the repo (`%USERPROFILE%\.retinue-release\updater.key` and `updater.pass`, or the `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` environment variables). Never print them, never write them into the repo or logs.
3. Run the existing bundle build (daemon and hook in release, stage the daemon, `tauri build` with updater artifacts), producing the NSIS installer and its `.sig`.
4. Generate `latest.json` for the version, release notes taken from `docs/releases/<version>.md` (or a default line).
5. Create the GitHub release (`--prerelease` when the version has a pre-release part) with the installer, its `.sig` and `latest.json`; then create-or-update the `channel-beta` pre-release and upload `latest.json` to it with `--clobber`.
6. Print the release URL and the SHA-256 of the installer. Support `-DryRun` (everything except the `gh` calls and tagging).

The public key is committed in `apps/desktop/src-tauri/tauri.conf.json` (`plugins.updater.pubkey`); the private key is never committed.
