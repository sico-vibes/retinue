# A silent, in-app update for Retinue: Tauri 2 updater + our NSIS installer

> **What this is:** research for the Director's brief of 3 December 2026, answering "how can we do that as well so when I click the update button a dialog like that will show and then the app will restart once done", and the four sub-questions in the brief (install modes, elevation, relaunch, daemon and turns, failure cases).
> **Status:** research and a recommendation. Nothing here is built or changed.
> **Recommendation in one line:** switch `plugins.updater.windows.installMode` from `"passive"` to `"quiet"`, keep the per-user install, put the confirmation in Retinue's own dialog, let the installer's `/R` do the relaunch, and add an "update in progress" marker so a silent failure can still be explained.

Everything is marked **[code]** (a file and line in this repository or in `tauri-plugin-updater` 2.10.1), **[doc]** (a published page), **[measured]** (checked on this machine today), or **[inferred]**.

---

## 1. What Retinue does today, exactly

### 1.1 The configuration

**[code]** `apps/desktop/src-tauri/tauri.conf.json`:

| Key | Value today | Line |
| --- | --- | --- |
| `bundle.targets` | `["nsis"]` | 64-66 |
| `bundle.windows.nsis.installMode` | `"currentUser"` | 72-74 |
| `bundle.createUpdaterArtifacts` | `true` | 45 |
| `plugins.updater.pubkey` | the minisign public key | 79 |
| `plugins.updater.endpoints` | GitHub `releases/latest/download/latest.json` | 80-82 |
| `plugins.updater.windows.installMode` | `"passive"` | 83-85 |

There is **no** `bundle.windows.nsis.template`, `headerImage`, `sidebarImage` or `installerIcon` today, and no `.nsi` or `.nsh` file anywhere in the repository **[measured: `Get-ChildItem -Recurse -Filter *.nsi`, empty]**. So the installer is the stock Tauri one, and the updater runs it passively.

### 1.2 The flow from click to restart

1. **Background check and download.** `updates::start_background_checker` waits 30 s, then every 4 h runs `run_cycle`, which checks and **downloads** into memory; `StagedUpdate` holds the bytes **[code: `updates.rs:855-874`, `515-569`]**. It never installs by itself **[code: `updates.rs:513-514`]**.
2. **The badge appears.** `UpdateBadge` shows "Downloading update · 42%" with a 64 px bar, then "Restart to update" **[code: `ui/UpdateBadge.tsx:110-129`]**.
3. **The click.** The badge calls `updatesInstall()` directly, with **no dialog** **[code: `ui/UpdateBadge.tsx:84-96`]**. Settings › Updates does ask first, but only when a session is running **[code: `ui/UpdatesPanel.tsx:183-187`, `272-285`]**.
4. **Install.** `updates_install` takes the staged bytes and calls `install_staged`, which first publishes the `installing` phase, then calls the plugin's `Update::install` **[code: `updates.rs:571-588`, `774-836`]**.
5. **The plugin does the rest, then kills our process.**
   - It writes the installer to `%TEMP%\<AppName>-<version>-updater-XXXX\<AppName>-<version>-installer.exe` **[code: `tauri-plugin-updater-2.10.1/src/updater.rs:891-949`]**.
   - It builds the arguments `installMode.nsis_args()` + `/UPDATE` + `/ARGS <our current args>` **[code: `updater.rs:801-817`]**.
   - It calls `ShellExecuteW` on the installer **[code: `updater.rs:854-863`]**, then **`std::process::exit(0)`** **[code: `updater.rs:865`]**.
6. **What that means for the UI:** on Windows `updatesInstall()` **never resolves**. The `installing` phase event is the only signal, and the badge already renders it as "Restarting…" **[code: `ui/UpdateBadge.tsx:118-123`]**. `UpdatesPanel.runInstall`'s `await updatesInstall()` line is unreachable on Windows **[code: `ui/UpdatesPanel.tsx:196-197`]**.
7. **The installer runs, replaces files, and relaunches.** With `passive`, the owner sees a small NSIS window with a progress bar and no questions. That window is what the brief calls "a new installer".

### 1.3 What dies with the shell, and what does not

- `std::process::exit` skips every destructor, so **`AppState::drop` does not run** and the shell does not stop the daemon through `stop_daemon` **[code: `lib.rs:3360-3364`, `3332-3350`]**.
- The daemon notices anyway: it holds a Windows handle to the shell process (`RETINUE_PARENT_PID`) and `WaitForSingleObject`s on it **[code: `crates/retinue-daemon/src/main.rs:762-800`]**. When the shell dies it leaves the server loop **[code: `main.rs:984-985`]**, then shuts down remote, console, terminal and the three adapters **[code: `main.rs:988-998`]**, bounded by a 5-second sleep before a hard `exit(0)` **[code: `main.rs:784-786`]**. The test proving it is `crates/retinue-daemon/tests/parent_watchdog.rs:42-105`.
- **Running turns end.** Shutting the adapters down cancels them; nothing is resumed on the next start except the ordinary restart recovery (`recover_restart_state`).
- **The daemon is a private copy**, `%LOCALAPPDATA%\Retinue\runtime-processes\retinued-<size>-<stamp>.exe`, so the installed `retinued.exe` is not locked while it runs, and a new build gets a new copy name **[code: `lib.rs:294-334`]**. Old copies are removed best-effort, and a copy still in use is skipped **[code: `lib.rs:308-316`]**.
- **Measured today:** this machine is a per-user install in `C:\Users\Sico Vibes\AppData\Local\Retinue` (`Retinue.exe`, `retinued.exe`, `retinue-hook.exe`, `uninstall.exe`, `retinue.db` all in one folder), registered under `HKCU\…\Uninstall\Retinue`, version `0.2.0-beta.20`, with a desktop shortcut present. The uninstaller writes no HKLM entry.

## 2. The three Windows install modes, and what each actually runs

**[code]** `tauri-plugin-updater-2.10.1/src/config.rs:36-45`:

| `installMode` | NSIS arguments | What the owner sees | Elevation |
| --- | --- | --- | --- |
| `basicUi` | *none* | The full installer: welcome, directory, install, finish page with a "launch" and a "create a desktop shortcut" checkbox | The installer can prompt (UAC) if it needs to |
| `passive` *(today)* | `/P /R` | Only the install-files page: a small window with a progress bar, auto-closing; no questions | Same as above, but normally nothing to ask, because the install is per-user |
| `quiet` *(recommended)* | `/S /R` | **Nothing.** No window, no bar, no questions | **Cannot ask**; it must not need to |

Both also receive `/UPDATE` and `/ARGS <current command line>` **[code: `updater.rs:808-816`]**.

**What `/P`, `/S`, `/R` and `/UPDATE` mean in the installer itself [code: Tauri's `installer.nsi` and `includes/shortcuts.nsh`, `includes/process.nsh`]:**

- `/P` sets `$PassiveMode`; the welcome, licence, directory, start-menu and finish pages abort themselves in passive mode (`SkipIfPassive`), so only the install-files page is shown **[code: `installer.nsi`, `Function SkipIfPassive`]**.
- `/S` is NSIS's own silent switch; all pages are skipped by the Modern UI runtime.
- `/R` is read in `.onInstSuccess`, and only when passive or silent: it runs `nsis_tauri_utils::RunAsUser "$INSTDIR\Retinue.exe" "$LaunchArgs"` — the **relaunch**, as the invoking user, with the args our process was started with **[code: `installer.nsi`, `Function .onInstSuccess`]**.
- `/UPDATE` sets `$UpdateMode`, which makes the installer **skip creating the Start-menu and desktop shortcuts** and keeps the uninstaller from deleting them **[code: `shortcuts.nsh`, `CreateOrUpdateStartMenuShortcut` / `CreateOrUpdateDesktopShortcut`; `installer.nsi`, `Section Uninstall`]**.
- In silent **and** passive mode, a running Retinue is force-closed through the Windows Restart Manager before files are copied; if the installer lacks permission it aborts with a message that, in silent mode, goes to a console nobody sees **[code: `includes/process.nsh`, `CheckIfAppIsRunning`]**.

## 3. Does quiet mode need elevation for a per-user install?

**No.** Two independent confirmations:

1. Tauri's own updater page: *"`quiet`: There will be no progress feedback to the user. With this mode the installer cannot request admin privileges by itself so it only works in user-wide installations or when your app itself already runs with admin privileges. Generally not recommended."* **[doc]**
2. The template writes `RequestExecutionLevel user` whenever `INSTALLMODE` is `currentUser`, and `$INSTDIR` becomes `$LOCALAPPDATA\<ProductName>` **[code: `installer.nsi`, `.onInit`]**. A per-user install writes only to `%LOCALAPPDATA%` and `HKCU`, so there is nothing to elevate.

**The caveats that make it fail, and how to handle them:**

| Case | What happens with `/S` | Handling |
| --- | --- | --- |
| A previous **per-machine** install left `InstallLocation` in `Program Files` | The template restores `$INSTDIR` from the old `UninstallString` **[code: `installer.nsi`, `RestorePreviousInstallLocation`]**, and a silent write there fails | Before offering "quiet", check that the *current* install folder is writable by the user; otherwise use `passive` (the installer can then ask) or tell the owner to reinstall |
| Retinue was started **elevated** | The installer inherits the elevated token, so it can write anywhere, but `RmShutdown` of the elevated app from a non-elevated token would be refused; when the installer *is* elevated this is not the case | [inferred] — verify by running the installed app as administrator once. If it ever bites, fall back to `passive` when `IsUserAnAdmin()` |
| Install on a **network or removable** drive | Writes can be slow or refused | Same writability check |
| **Microsoft Store** copy | Built-in updater is off already **[code: `distribution.rs`, `updates.rs:840-842`]** | Nothing to do |

The owner's machine is per-user and writable **[measured]**, so quiet works there today.

## 4. How the app comes back

Three mechanisms exist; only one should be used.

| Mechanism | Where | Verdict |
| --- | --- | --- |
| **NSIS `/R`** | The installer's `.onInstSuccess`, run as the invoking user | **Use this.** It is already in both modes' argument lists, and it runs *after* files are replaced and the process check is done |
| `relaunch()` / `app.restart()` from `tauri-plugin-process` | Capability already allows it: `process:allow-restart` **[code: `capabilities/main-updates.json`]**, plugin registered **[code: `lib.rs:4039`]** | **Do not call it on Windows.** The app would start a second instance while the installer is still replacing files; the single-instance plugin would swallow the new one **[code: `lib.rs:4002`]**, and the owner may see the window appear and vanish |
| The updater's own restart | Does not exist on Windows: it starts the installer and exits **[code: `updater.rs:865`]** | — |

**Side finding (not Windows):** on Linux the AppImage is replaced in place and the process is **not** exited, so nothing restarts the app. The capability already allows `restart`; the frontend never calls it. If the Linux release is to keep self-updating, the install path needs `relaunch()` after a successful install, guarded to Linux/AppImage only.

**Ordering problem to fix while we are here.** Right now the shell is killed by the plugin, and the daemon's parent watchdog does the shutdown. That works, but it races the installer's Restart Manager check by design. The plugin offers a hook for exactly this: `on_before_exit`, set on the updater builder and called just before `ShellExecuteW` **[code: `updater.rs:289`, `837-840`]**. Using it to stop the shell's daemon first makes the sequence explicit (stop the daemon, write the marker, then let the plugin exit), instead of relying on two independent watchdogs.

## 5. What the owner will see, if we switch to quiet

1. Click "Restart to update" (or "Install and restart" in Settings) → our dialog.
2. Confirm → the badge changes to "Restarting…" immediately (the install phase event arrives before the process dies) **[code: `updates.rs:580`]**.
3. The window closes within about a second.
4. **No window at all** for a few seconds while NSIS unpacks and copies. The payload is large: `Retinue.exe`, `retinued.exe`, `retinue-mcp.exe`, `retinue-hook.exe` and the two bundled web folders total roughly 180 MB before LZMA compression **[measured: file sizes in `%LOCALAPPDATA%\Retinue`]**, so on a slow disk the gap may be tens of seconds. Measure it on the first real update.
5. The app reopens. The new version shows in Settings › Updates.

The gap in step 4 is the only regression against `passive`, which at least shows a progress bar. Two ways to soften it, in cost order:

- **A (recommended now):** nothing on screen. It is a few seconds, once per release, and it is exactly what the owner asked for ("a dialog like that will show and then the app will restart once done").
- **B (later):** a tiny always-on-top "Updating Retinue…" splash, a separate process started by the installer *before* it replaces files, dismissed when the app reappears. This is what DeepSeek Harness ships; it is described in `deepseek-installer.md` §5.3. It needs a new binary and careful placement (it must not sit in the install folder, or it pins the very files being replaced).

## 6. Failure cases, and what each looks like to the owner

| Failure | With `/S` the owner sees | Mitigation in the design |
| --- | --- | --- |
| **UAC** | Nothing, because per-user installs never ask. If the folder ever needs elevation, the install fails silently | Writability pre-check; fall back to `passive` |
| **App still running when the installer starts** | The installer force-closes it through Restart Manager and continues **[code: `process.nsh`]** | `on_before_exit` stops the daemon first |
| **Antivirus quarantine or delete of the temp installer** | App closes, never returns | Marker file; next manual start says "The update did not finish. Retinue is unchanged." |
| **Smart App Control (Windows 11)** | Blocked outright, in *every* mode **[doc: `docs/operations/distribution.md`]**. Signing is the only fix | Signed release installers (SignPath, already the gate) |
| **SmartScreen** | Not shown: the installer is written by our own process, so it carries no Mark-of-the-Web | — |
| **File lock on `Retinue.exe`** | Restart Manager closes it, or the install aborts | `on_before_exit`; the daemon runs from a private copy **[code: `lib.rs:294-334`]** |
| **File lock on a resource folder** (`web/`, `remote-web/`, `binaries/`) | Possible if the daemon still runs from the install folder | It does not: only its private copy runs |
| **Disk full or read-only profile** | App closes, never returns | Marker file |
| **WebView2 missing and the bootstrapper fails** | Silent install aborts; app never returns | Marker file; WebView2 is part of Windows 10/11 **[doc: installer docs]** |
| **Network down mid-install** | The installer does not need the network except for WebView2 | Already-downloaded bytes are used |
| **A crash *after* the new version starts but before the marker is cleared** | A stale marker could make a healthy app complain | Clear the marker as the first thing after the version check, and only warn when `current == from` and `current != to` |

**The marker is the one part of this design that is not optional.** Quiet mode removes every visible failure surface; without it, "the app is gone and did not come back" is the only symptom.

## 7. Recommended design, as steps

**Name:** quiet install, our dialog, automatic relaunch, honest failure.

**Configuration (one line each):**

```json
// apps/desktop/src-tauri/tauri.conf.json
"plugins": { "updater": { "windows": { "installMode": "quiet" } } }
```

`bundle.windows.nsis.installMode` stays `"currentUser"`. No `installerArgs` needed. `process:allow-restart` stays (Linux needs it; Windows must not use it).

### 7.1 Backend lane (Rust, `apps/desktop/src-tauri`)

1. **Set the mode.** Change `plugins.updater.windows.installMode` from `"passive"` to `"quiet"` in `tauri.conf.json`. Add a comment in `docs/operations/updater.md` §Decisions replacing "Installer mode for updates: passive" with quiet and the reason.
2. **Add `on_before_exit` in `perform_check`.** Where `updater_builder()` is built **[code: `updates.rs:461-468`]**, chain `.on_before_exit(move || { … })`. The closure (the `AppHandle` is captured by clone) should: mark the daemon supervisor stopping, POST `daemon.shutdown` with a short blocking timeout (the body of `quit_retinue` **[code: `lib.rs:3308-3330`]**, **without** its `app.exit(0)` — the plugin owns the exit), then call `stop_daemon`. It runs inside the plugin's blocking install thread, so a synchronous call is fine.
3. **Write the marker before the exit.** A small module (`updates_marker.rs`, or a section of `updates.rs`) with:
   - `mark(app, from, to)` → `%LOCALAPPDATA%\Retinue\update-in-progress.json` (`retinue_data_dir()` already resolves that folder **[code: `lib.rs:1571-1590`]**), containing `{from, to, startedAt}`;
   - `settle(app) -> Outcome` → reads it, compares `app.package_info().version` with `from` and `to`, deletes it, and answers `Updated`, `Incomplete` or `Absent`.
   Call `mark` in `updates_install` immediately before `install_staged` **[code: `updates.rs:829`]** (or give `install_staged` the handle and call it there, before `source.install(bytes)`), so even a crash after the exit leaves it.
4. **Settle it at startup.** In `setup`, after the window is created, call `settle`. `Updated` → emit `retinue-updated { from, to }`. `Incomplete` → emit `retinue-update-incomplete { from, to }`. Both are content-free and need no new permission. Do **not** show a native dialog at startup; the UI draws a line.
5. **Tests.** Unit-test `settle` with a temp folder and three cases (updated, unchanged, absent), and a test that `install_staged` writes the marker before calling `install` (the existing `FakeSource` can assert ordering **[code: `updates.rs:908-955`]**).
6. **Do not touch** `updates_check`, the channel logic, the manifest writer, or the release script: quiet changes only how the already-chosen installer runs.
7. **Verify on a real update**, which is the only proof that matters: publish `beta.N+1`, install `beta.N`, click update, confirm the window closes, confirm it reopens on `beta.N+1`, and confirm `%TEMP%` holds the installer and the marker is gone. Then prove the failure path the cheap way: write `update-in-progress.json` by hand with `from = beta.N` and start the app on `beta.N`; the UI must say the update did not finish and then clear the marker.

### 7.2 Frontend lane (React, `apps/desktop/src`)

1. **Extract the dialog.** Move `InstallConfirmDialog` out of `UpdatesPanel.tsx` **[code: `ui/UpdatesPanel.tsx:272-285`]** into `ui/UpdateConfirmDialog.tsx` with props `{ version, count, onConfirm, onCancel }`. Keep `data-update-confirm` and the focus behaviour (`useDialogAccessibility`) so the existing tests keep working.
2. **Make the badge ask.** In `UpdateBadge` **[code: `ui/UpdateBadge.tsx:84-96`, `125-129`]**, the click opens the dialog instead of calling `updatesInstall`; confirm calls it and sets `busy` **before** the await, because the promise never resolves on Windows. The dialog body: "Retinue closes for a few seconds and reopens on its own." plus `installImpactCopy(count)` when a session is running **[code: `updatesContract.ts:257-260`]**, and the version from the phase state.
3. **Copy.** `updatesContract.ts`: change `INSTALLING_RESTART_MESSAGE` from "Installing. Retinue will restart." to **"Updating. Retinue will reopen."**; add the dialog title "Update and restart?" and the two sentences above; add the startup lines "Updated to {version}." and "The update did not finish. Retinue is unchanged." Keep sentence case and no exclamation marks (`docs/design/design-system.md`).
4. **Show the startup outcome.** Listen for `retinue-updated` / `retinue-update-incomplete` in `UpdatesPanel` (a quiet line under the version row, and an "Open the release page" action on the incomplete line through `openSafeLink`).
5. **Tests.** `FIX37.updateBadge.mounted.test.tsx`: clicking the badge now opens the dialog and calls `updatesInstall` only on confirm; the "Restarting…" state shows while the promise is pending (the existing test at `:125-128` already simulates a promise that never settles). `updates.mounted.test.tsx`: the dialog shows the impact count, and Cancel calls nothing (`:266`).
6. **Demo coverage.** The rule is "everything is demoable" (`AGENTS.md`, 21 November 2026). The preview already has `?update=ready` **[code: `preview/inspector/scenarios.ts:55`]**; add the two startup outcomes as preview states, or list them in the demo coverage file with a reason.

### 7.3 What we deliberately do not do

- No `relaunch()` on Windows (double start).
- No custom NSIS template in this change (that is `retinue-installer.md`).
- No status splash (option B above), until the stylized installer work creates the place to build one.

## 8. Open questions I could not settle

- **How long the silent install actually takes** on the owner's machine, with a ~50 MB app plus resources. **[unverified]** One real update answers it.
- **Whether the installer's Restart Manager closes `Retinue.exe` cleanly enough** that the relaunched app's single-instance lock is free. Ordering says yes; only a live update proves it.
- **Whether the daemon's 5-second hard exit ever truncates a turn's database write.** SQLite in WAL mode plus `synchronous=FULL` makes this unlikely, and `on_before_exit` removes the race anyway. **[inferred]**
- **Whether Defender's heuristics ever quarantine the temp installer.** No evidence either way; the marker covers the outcome.
- **The exact relaunch delay** before the window appears, and whether the owner finds an empty gap acceptable. That is a taste call, and option B exists if not.

## 9. Sources

- Tauri updater plugin, install modes and the Windows auto-exit: <https://v2.tauri.app/plugin/updater/> (`installMode` section, and "On Windows the application is automatically exited when the install step is executed due to a limitation of Windows installers").
- Tauri NSIS bundler options (`template`, `headerImage`, `sidebarImage`, `installerIcon`, `installerHooks`, `installMode`): <https://v2.tauri.app/distribute/windows-installer/>.
- Tauri's default NSIS template, `.onInstSuccess` `/R` relaunch, `$UpdateMode` shortcut rules, `CheckIfAppIsRunning`: <https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle/windows/nsis/installer.nsi>, <https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle/windows/nsis/includes/process.nsh>, <https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle/windows/nsis/includes/shortcuts.nsh>.
- `tauri-plugin-updater` 2.10.1 source in this machine's cargo registry: `src/config.rs:10-45` (modes and arguments), `src/updater.rs:787-866` (install, `on_before_exit`, `ShellExecuteW`, exit), `src/updater.rs:891-949` (temp folder and file names).
- Repository paths quoted above, all read today.
- Smart App Control and SmartScreen facts: `docs/operations/distribution.md` (19 November 2026).
