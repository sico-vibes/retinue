# How the Codex app updates on Windows without an installer window

> **What this is:** research for the Director's brief of 3 December 2026, answering the owner's first question: "how codex run updates inside the app itself without opening a new installer".
> **Status:** research only. Nothing here changes Retinue.
> **Short answer:** the Codex app on Windows is not an installer-based app at all. It is an **MSIX package**, and Windows installs it: the app asks the Windows deployment service to download and register a newer package, then restarts itself. No `setup.exe` is ever run, so no installer window exists to show. What the owner sees is the app's own dialog, a short close, and the app reopening.

Everything below is marked **[code]** (a file I read, with its path), **[doc]** (a published page linked at the end), or **[measured]** (something I ran or inspected today). Anything I could not verify is **[inferred]** and listed in section 6.

---

## 1. What the owner sees today

1. The app checks the update feed in the background. An update indicator sits at the bottom left of the sidebar (users describe a blue circular download/update icon **[doc: #29172, #51603]**). The application menu has **Check for Updates…**, and **Settings → General** has an **In-app updates** row that reads **Managed** when an organisation has turned the feature off **[doc: OpenAI, "Manage app updates"]**.
2. Clicking the update or the restart action shows an in-app dialog. Users' reports quote the wording: an **"Installing update"** dialog "indicating that ChatGPT would restart after installation" **[doc: #38843]**, and, on the broken path, **"Preparing the update"** with the bar about half filled **[doc: #44601]**.
3. The app closes. Windows applies the package update. The app reopens.
4. When it goes wrong, the app closes and does **not** reopen: "Click blue button. Codex closes and never reopens." **[doc]** The same report thread carries several recurrences, including Store deployment errors `0x800700E9` / `0x80073CF9` ("Cannot install because the following apps need to be closed"). A separate report describes the update ending in `restart_required`, with the update still offered after several restarts. **[doc]**

So the "no new installer" experience is real, but it is not a clever quiet installer: there is no installer process. The failures are the price of that model.

## 2. What actually installs the update

### 2.1 The app is a package, not a folder of files an installer wrote

The Windows Codex app ships as an **MSIX** package:

- Package family `OpenAI.Codex_2p2nqsd0c76g0`; the About box reports "Codex Desktop (Windows) … About ChatGPT version 26.1117.41037"; the registered *package* version is a separate number (`26.1117.4957.0`). **[doc]** (issue #63039 and the recurring reports quote both).
- The Microsoft Store is the recommended channel (`winget install --id 9PLM9XGG6VKS -s msstore`), and OpenAI also publishes **offline MSIX** packages for managed machines. **[doc]**

An MSIX app has no `Program Files` tree chosen by an installer and no `uninstall.exe` written by one. Windows owns the package: its files, its registry view, its identity. That is why an update can never show an NSIS or MSI window — there is no such program.

### 2.2 The update path is the Store/AppX deployment API

From a user's Process Monitor-style trace in the Codex issue tracker: at update time the app calls `TrySilentDownloadAndInstallStorePackageUpdatesAsync` (Windows Store SDK), Windows deploys the new package seconds later, the old process disappears and Windows registers a new packaged `ChatGPT.exe` process (AppModel-Runtime event 201). **[doc]**

The documented enterprise control matches this: OpenAI's own page says the desktop app "normally checks for and installs updates on its own", and an organisation turns that off with `[features] in_app_updates = false` in managed configuration. **[doc]**

For offline (non-Store) MSIX installs, the same page family says the app keeps updating from `persistent.oaistatic.com`. **[doc]** That is the AppX installer API (`PackageManager.AddPackageByUriAsync` / `AddPackageAsync`), not a downloaded `.exe`. **[inferred]** — the app is closed source and the page does not name the API.

### 2.3 The restart is Windows' job, not the installer's

Microsoft's own guidance for exactly this case:

> "If your application is a UWP app, passing in `AddPackageByAppInstallerOptions.ForceApplicationShutdown` OR `AddPackageOptions.ForceTargetAppShutdown` when applying an update should schedule the app to restart after the shutdown + update. For non-UWP apps you need to call `RegisterApplicationRestart` before applying the update." **[doc]**

The Codex app is a full-trust desktop app in an MSIX wrapper, so it is the second case. Which of the two the app actually uses is **[inferred]**: the issue's author asks OpenAI the same question ("Windows `RegisterApplicationRestart`, an Electron relaunch mechanism, Microsoft Store/MSIX package activation?") and no answer is in the thread. **[doc]**

### 2.4 It is an Electron app inside that package

The evidence is consistent and comes from users' own traces and environment variables: `ChatGPT.exe`, `codex-code-mode-host.exe`, `CODEX_ELECTRON_USER_DATA_PATH`, `--user-data-dir`, and a reporter describing "an Electron relaunch mechanism" as one candidate. **[doc]**

Electron matters for one reason: **it rules out the two mechanisms people usually assume.** Squirrel/`electron-updater` cannot replace files inside an MSIX package, and the Win32 updater cannot either. The only writer is Windows.

### 2.5 Where the bytes go

| Step | Who does it | On disk |
| --- | --- | --- |
| Download | Windows Store / Delivery Optimization (or the app for the non-Store MSIX path) | `%ProgramFiles%\WindowsApps\…` staging, plus the Delivery Optimization cache |
| Stage and register | AppX Deployment Service (`AppXSvc`) | Package version directories under `WindowsApps`; registered per user |
| Close the old process | Restart Manager / AppX shutdown, driven by the flags above | — |
| Relaunch | Windows activation (or the app's own restart registration) | — |

**[doc]** for the services and version directories; the exact staging paths vary by Windows build and I did not reproduce them on this machine.

## 3. Why this looks so smooth — and what it costs

**What makes it smooth.** Download happens in the background while the app runs; nothing is written over the running app's own files until it has exited; the restart is a package activation, which Windows does quickly; there is no second UI because the deployment service has no UI.

**What it costs, from the same issue tracker:**

- **The relaunch race.** Closing the app is not the same as releasing the package's files: a helper or a sandbox service can still hold them, registration fails with `0x800700E9`, and the app never returns. Reporters trace this to the app not waiting for full shutdown before the deployment step. **[doc]**
- **`restart_required` loops.** Some updates end with the updater reporting `restart_required` after the app already restarted, so the same update is offered again. **[doc]**
- **The commit is attempted from inside the process being replaced** in one reported variant, which can never succeed, and leaves a paused Store queue item that also disables the Store's own Update button. **[doc]**
- **Interrupting work.** There is an open request to defer the restart until active tasks finish or the user confirms — the same problem Retinue's "Install and restart?" dialog already handles. **[doc]**
- **Organisation control is all-or-nothing**: the in-app updater is on or off; there is no version pinning. **[doc]**

## 4. What is directly transferable to Retinue, and what is not

| Codex behaviour | Can Retinue do it? | Why |
| --- | --- | --- |
| Update with no separate installer window | **Yes**, with `installMode: "quiet"` on the NSIS updater (see `retinue-silent-update.md`) | The NSIS installer supports `/S` (silent); Tauri passes it |
| The app shows its own dialog, then closes and reopens | **Yes** | Retinue already has the dialog and the restart is automatic (`/R`) |
| Windows replaces files while the app is closed, with no UI at all | **Not with NSIS** | NSIS is the thing doing the replacing; silent mode means "no UI", not "no installer" |
| Download and stage while the app keeps running | **Already true** | `updates.rs` downloads in the background before the owner clicks anything |
| Survive a failed install invisibly and say so | **Partly** | Needs an "update in progress" marker, which Codex does not appear to have either |
| Zero installer artefacts on disk | **No** | The plugin writes the installer to `%TEMP%` and runs it |

**The honest conclusion.** Codex cannot be copied structurally without copying MSIX, and MSIX means the Microsoft Store (or an enterprise deployment tool), which is the opposite of Retinue's own GitHub update channel. Retinue's `packaging/msix/` already exists for a future Store copy **[code: `packaging/msix/AppxManifest.xml`, `docs/operations/distribution.md`]**, and a packaged Retinue would indeed update like Codex — but the Store would control when, and the built-in updater is deliberately off in a packaged copy **[code: `apps/desktop/src-tauri/src/distribution.rs`, `is_packaged()`]**. The owner's update button lives on the direct-download build, so the transferable part is the **UX and lifecycle**, not the packaging.

## 5. The three things worth copying exactly

1. **One dialog owns the whole update.** Not a dialog, then a second installer window. Retinue's badge currently goes straight to the installer; that is the gap.
2. **The restart is automatic and quick.** Codex's worst reports are all "it closed and didn't come back". Retinue gets this free from `/R`, but it must not *also* call `relaunch()` (double start), and it needs a way to tell the owner when the update did not happen (see the marker design in `retinue-silent-update.md`).
3. **Never replace files under a running app.** Codex's `0x800700E9` failures are this rule broken. Retinue's `on_before_exit` hook exists precisely to make the ordering explicit **[code: `tauri-plugin-updater-2.10.1/src/updater.rs:837-840`]**.

## 6. Not settled here

- **Which restart call Codex uses** (`RegisterApplicationRestart` vs AppX activation). Closed source; no answer in the issue. **[inferred]**
- **Whether the non-Store MSIX path uses the AppX installer API or a bundled updater.** The evidence is a third-party guide's description of the download host, not source. **[inferred]**
- **Whether the app checks, downloads and stages entirely through the Windows Store SDK in the Store build.** One trace strongly suggests yes; one report says "Microsoft Store / AppX update" ambiguously. **[inferred]**
- **What the dialog looks like.** I read users' quotations of its text ("Installing update", "Preparing the update", "restart_required"), not a screenshot. **[doc]**
- **Whether Codex defers the restart when work is running.** An open feature request says it does not; that is a request, not a statement of current behaviour. **[doc]**

## 7. Sources

- Issue #63039, the Store update trace (`TrySilentDownloadAndInstallStorePackageUpdatesAsync`, AppModel-Runtime event 201, package family and both version numbers), and the question about which restart mechanism is used: <https://github.com/openai/codex/issues/63039>
- Issue #29787, "Codex app doesn't restart after update" (the blue button, app closes, no reopen): <https://github.com/openai/codex/issues/29787>
- Issue #57611, repeated failures with `0x800700E9` and the package still in use: <https://github.com/openai/codex/issues/57611>
- Issue #44601, "Preparing the update" hang, a commit attempted from inside the replaced process, and `ForceTargetApplicationShutdown` as the expected fix: <https://github.com/openai/codex/issues/44601>
- Issue #38843, the "Installing update" dialog wording and the hung "Preparing the update" variant: <https://github.com/openai/codex/issues/38843>
- Issue #50145 and #29172, `restart_required` and the update still offered after a restart: <https://github.com/openai/codex/issues/50145>, <https://github.com/openai/codex/issues/29172>
- Issue #36447, request to defer the restart until tasks finish or the user confirms: <https://github.com/openai/codex/issues/36447>
- OpenAI, "Manage app updates" (`[features] in_app_updates = false`, Settings → General → In-app updates): <https://developers.openai.com/codex/enterprise/manage-app-updates>
- OpenAI, "Deploy the Windows app" (offline MSIX as a deployment method, `persistent.oaistatic.com` for automatic updates): <https://learn.chatgpt.com/docs/enterprise/windows-deployment>
- OpenAI, "ChatGPT desktop app for Windows" (`winget install --id 9PLM9XGG6VKS -s msstore`): <https://developers.openai.com/codex/windows/windows-app>
- Microsoft Learn, "Update non-Store published apps from your code — MSIX" (`ForceTargetAppShutdown`, `RegisterApplicationRestart`): <https://learn.microsoft.com/en-us/windows/msix/non-store-developer-updates>
- A third-party guide listing the offline package URLs (`persistent.oaistatic.com/codex-app-prod/ChatGPT-x64.msix`): <https://contenox.com/guides/codex-on-windows> — **[doc]**, not OpenAI's own page.
