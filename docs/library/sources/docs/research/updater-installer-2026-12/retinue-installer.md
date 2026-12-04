# A stylized Retinue installer with Tauri's NSIS bundler

> **What this is:** research for the Director's brief of 3 December 2026, answering "how can we have a stylized installer like that and also the option to create an icon on the desktop during the installation".
> **Status:** research and a plan. Nothing here is built.
> **Shape of the answer:** three steps of rising cost — (1) brand images and an installer icon through `tauri.conf.json` alone, (2) a custom `installer.nsh` that remembers the desktop-shortcut choice, (3) a forked `.nsi` template with our own page set. Step 2 covers what the owner asked for. Step 3 is what makes it look like DeepSeek's.

Everything is marked **[code]** (a file and line in this repository or in Tauri's bundler), **[doc]** (a published page), **[measured]**, or **[inferred]**.

---

## 1. What Retinue has today

**[code]** `apps/desktop/src-tauri/tauri.conf.json`:

- `bundle.targets: ["nsis"]`, `bundle.icon` points at `assets/icon/retinue.ico` and `retinue-master.png` (lines 52-55). That icon is used by the app *and* the installer, because `installerIcon` is unset.
- No `bundle.windows.nsis.template`, `headerImage`, `sidebarImage`, `installerIcon`, `languages`, `installerHooks` or `startMenuFolder`.
- No `.nsi` or `.nsh` file in the repository **[measured]**. The 19 November FIX11 lesson records that an earlier `installer-hooks.nsh` was removed after a whole-tree rename made it uninstall the current app on every manual reinstall **[code: `.claude/skills/retinue-development/references/lessons/gates.md:344`]**.

So today the installer is the stock Tauri wizard: default NSIS art, the default wizard icon, a welcome page, a directory page, the install page, a finish page with a "launch Retinue" checkbox, and — on that finish page — a checkbox that creates a desktop shortcut, **checked by default** (see §3).

## 2. Step 1 — brand it through configuration only

Every key below is a path to a file, resolved from `apps/desktop/src-tauri` (the folder holding `tauri.conf.json`); confirm with one local `tauri build` before relying on it.

```json
"bundle": {
  "windows": {
    "nsis": {
      "installMode": "currentUser",
      "installerIcon": "../../../assets/icon/retinue.ico",
      "headerImage": "installer/header.bmp",
      "sidebarImage": "installer/sidebar.bmp",
      "uninstallerIcon": "../../../assets/icon/retinue.ico"
    }
  }
}
```

| Key | What it changes | Size | Format |
| --- | --- | --- | --- |
| `installerIcon` | The icon in the installer's title bar, its taskbar button and the setup `.exe` in Explorer | multi-size `.ico`, 16/24/32/48/64/128/256 | `.ico` |
| `headerImage` | The strip at the top-right of the inner pages (directory, install) | **150 × 57 px** recommended | **BMP** |
| `sidebarImage` | The tall image on the welcome and finish pages | **164 × 314 px** recommended | **BMP** |
| `uninstallerIcon` | The uninstaller's icon | `.ico` | `.ico` |
| `uninstallerHeaderImage` | The uninstaller's header strip; it defaults to `headerImage`, and setting it alone leaves the installer pages with NSIS's default header **[code: config schema text]** | 150 × 57 px | BMP |

"Recommended" is NSIS's word, not Tauri's: MUI stretches to the control with `FitControl` by default, so a different size renders stretched rather than failing **[doc: MUI 2 reference]**. Keep to the recommended sizes and design for a 1× pixel grid.

**Two limits worth knowing before the art is drawn:**

- **BMP only.** Tauri passes the path straight to `MUI_HEADERIMAGE_BITMAP` / `MUI_WELCOMEFINISHPAGE_BITMAP`, and NSIS loads those as bitmaps. A PNG fails at compile time. Export 24-bit BMP with a **solid background** — MUI bitmaps have no alpha, so a transparent margin paints as the dialog colour or black.
- **The uninstaller's tall image is not a configuration key.** Tauri 2 exposes `uninstallerIcon` and `uninstallerHeaderImage`, not an uninstaller sidebar. With the stock template the uninstaller's welcome page keeps NSIS's default artwork **[code: Tauri's `installer.nsi` defines only `MUI_WELCOMEFINISHPAGE_BITMAP`]**. A custom template is the only way to brand it.

Step 1 is low risk and needs no fork, but it changes **only** the art. The page layout, the fonts and the colours stay the stock wizard, which is the part that does not look like Retinue.

## 3. The desktop shortcut, as the stock template handles it

Three facts decide the whole design, all from Tauri's template **[code: `includes/shortcuts.nsh`]**:

1. **The GUI finish page's checkbox is checked by default.** It is `MUI_FINISHPAGE_SHOWREADME` relabelled "Create a desktop shortcut", whose function is `CreateOrUpdateDesktopShortcut` **[code: `installer.nsi`, `!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(createDesktop)"`]**. In MUI2's own source the box is checked unless `MUI_FINISHPAGE_SHOWREADME_NOTCHECKED` is defined — `!ifndef MUI_FINISHPAGE_SHOWREADME_NOTCHECKED` → `BM_SETCHECK ${BST_CHECKED}` **[code: `kichik/nsis`, `Contrib/Modern UI 2/Pages/Finish.nsh`]**, and the docs describe the switch as "Do not check … by default" **[doc: MUI 2 reference]**.
2. **An update never touches the shortcut.** Both `CreateOrUpdateStartMenuShortcut` and `CreateOrUpdateDesktopShortcut` return immediately when `$UpdateMode = 1` or `/NS` was passed, except when migrating from an old WiX install **[code: `shortcuts.nsh`]**. The updater always passes `/UPDATE` **[code: `tauri-plugin-updater-2.10.1/src/updater.rs:812`]**, so an in-app update neither re-creates nor removes the shortcut.
3. **Uninstall removes it only when it belongs to this install and is not an update.** The uninstaller checks that the `.lnk` target is `$INSTDIR\Retinue.exe` before deleting it, and skips the whole block when `$UpdateMode = 1` **[code: `installer.nsi`, `Section Uninstall`]**.

So Retinue's current behaviour is already close to what the owner wants: **checked by default at first install, remembered by Windows for as long as the shortcut exists, ignored by every update.**

What is missing is that the choice is **not remembered**. Uncheck it during a manual reinstall or a repair, and nothing records it; every later *manual* installer run asks again (updates never ask, because they skip the page).

### 3.1 What an installer hook can and cannot do here

An `installerHooks` file is `!include`d at the top of the template and its macros are expanded inside the install section and before the finish page **[code: `installer.nsi`]**. Three consequences decide whether step 2 is even possible:

- **A hook cannot add a page.** `Page custom` has to be at the top level of the script, in page order; a macro body expands where it is inserted (inside `Section Install`), where a page command is invalid.
- **A hook cannot learn the owner's answer from the stock finish page**, because `NSIS_HOOK_POSTINSTALL` runs *before* the finish page exists. To read it you must replace the finish page's own callbacks through `NSIS_HOOK_PREFINISHPAGE` — the stock template deliberately allows a hook to `!undef` and redefine the finish page defines **[code: `installer.nsi`]**.
- **A hook cannot reuse `CreateOrUpdateDesktopShortcut` on an update**, because that function returns immediately when `$UpdateMode = 1` (that is the very guard that protects the shortcut). An update-side hook has to call `CreateShortcut` itself.

So the only version that works **without** forking the template is: redefine the finish page function and add a leave callback that reads `$mui.FinishPage.ShowReadme` (MUI2's own variable for that checkbox), write `HKCU\Software\Retinue\Install\DesktopShortcut`, and add an update-side hook that re-creates the shortcut when the stored value is 1:

```nsh
; apps/desktop/src-tauri/windows/shortcut-pref.nsh  (phase 1, no template fork)
!define RETAIN_KEY "Software\Retinue\Install"

!macro NSIS_HOOK_PREFINISHPAGE
  ; Replace the stock "create shortcut" function so the answer is recorded.
  !undef MUI_FINISHPAGE_SHOWREADME_FUNCTION
  !define MUI_FINISHPAGE_SHOWREADME_FUNCTION RetainDesktopShortcut
  !undef MUI_PAGE_CUSTOMFUNCTION_PRE
  !define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
  !define MUI_PAGE_CUSTOMFUNCTION_LEAVE RememberDesktopShortcut
!macroend

Function RetainDesktopShortcut
  WriteRegDWORD HKCU "${RETAIN_KEY}" "DesktopShortcut" 1
  CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
  !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
FunctionEnd

Function RememberDesktopShortcut
  ; $mui.FinishPage.ShowReadme is MUI2's checkbox handle; BM_GETCHECK = 0x00F0.
  SendMessage $mui.FinishPage.ShowReadme ${BM_GETCHECK} 0 0 $0
  WriteRegDWORD HKCU "${RETAIN_KEY}" "DesktopShortcut" $0
FunctionEnd

!macro NSIS_HOOK_POSTINSTALL
  ${If} $UpdateMode = 1
    ReadRegDWORD $0 HKCU "${RETAIN_KEY}" "DesktopShortcut"
    ${If} $0 == 1
      ${IfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
        CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
        !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend
```

It works, and it leans on three things upstream can change without notice: the hook's include position, `MUI_FINISHPAGE_SHOWREADME_FUNCTION` being redefinable, and `$mui.FinishPage.ShowReadme` existing (it does today: it is declared and filled in MUI2's `Pages/Finish.nsh`, and the custom LEAVE callback runs before the checkbox's function is called **[code]**). That is why it is a phase, not the destination. It also inherits the FIX11 lesson's risk: any hook is code that runs inside an installer, and a wrong registry key or a wrong path there has already uninstalled Retinue once **[code: `lessons/gates.md:344`]**.

### 3.2 The clean version: one custom page

A `.nsi` template we own can put a checkbox **on the directory page** (or its own page before it), store the answer under `HKCU\Software\Retinue\Install\DesktopShortcut`, and apply it in the install section for both paths:

```nsh
; in the template, after the directory page
Var DesktopShortcutCheckbox
Var DesktopShortcutChoice
!define RETAIN_KEY "Software\Retinue\Install"

Page custom DesktopShortcutPage DesktopShortcutPageLeave

Function DesktopShortcutPage
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "Desktop shortcut" "Retinue can put a shortcut on your desktop."
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateCheckbox} 0 0 100% 12u "Create a desktop shortcut"
  Pop $DesktopShortcutCheckbox
  ; First install: checked. Later runs: the remembered answer.
  ReadRegDWORD $1 HKCU "${RETAIN_KEY}" "DesktopShortcut"
  ${If} ${Errors}
    StrCpy $1 1
  ${EndIf}
  ${If} $1 == 1
    ${NSD_Check} $DesktopShortcutCheckbox
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function DesktopShortcutPageLeave
  ${NSD_GetState} $DesktopShortcutCheckbox $0
  StrCpy $DesktopShortcutChoice $0
FunctionEnd
```

and in `Section Install`, after the files are copied, two branches — a first or manual install writes the choice, an update applies the stored one without ever deleting anything:

```nsh
${If} $UpdateMode = 1
  ; An update: the page never ran, so apply the remembered answer only.
  ReadRegDWORD $1 HKCU "${RETAIN_KEY}" "DesktopShortcut"
  ${If} $1 == 1
    ${IfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
      CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}
  ${EndIf}
${Else}
  WriteRegDWORD HKCU "${RETAIN_KEY}" "DesktopShortcut" $DesktopShortcutChoice
  ${If} $DesktopShortcutChoice == 1
    CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
  ${EndIf}
${EndIf}
```

Rules to keep straight:

- **`$DESKTOP` is the shell's desktop folder**, so a OneDrive-redirected Desktop gets the shortcut, not `%USERPROFILE%\Desktop`. Never hard-code the path.
- **An update must not run this code at all** (`$UpdateMode = 1` → skip page and section), and a *manual reinstall* pre-seeds from the stored value, so the owner's "no" survives.
- **Uninstall deletes the shortcut** only when it points at our exe (keep the stock `IsShortcutTarget` check), and deletes the `HKCU\Software\Retinue\Install` key — but never on an update.
- **Unchecking must not delete an existing shortcut.** If the owner unticks on a reinstall, the safest reading is "don't create another", not "remove the one I have". Say so in the copy or accept the shortcut staying.

**Default: checked.** Reasons, in order: the owner asked for an icon on the desktop; the per-user installer makes the shortcut trivially removable; the stock finish page already defaults to checked, so changing it to unchecked would be a regression nobody asked for; and with the remembered answer, someone who unticks it is never asked again.

## 4. Step 3 — a custom template, and what it costs

`bundle.windows.nsis.template` replaces `crates/tauri-bundler/src/bundle/windows/nsis/installer.nsi` entirely. The file is Handlebars with placeholders the bundler fills (`{{product_name}}`, `{{version}}`, `{{main_binary_name}}`, `{{main_binary_path}}`, `{{out_file}}`, `{{#each resources}}`, `{{#if installer_hooks}}` …) and NSIS logic we must not lose. **[code: Tauri's `installer.nsi`]**

**What the fork must keep, or the update path breaks:**

| Piece | Why |
| --- | --- |
| `!define OUTFILE "{{out_file}}"` and `MAINBINARYSRCPATH` | The bundler expects the artifact at that name, and `scripts/release-windows.ps1` looks for `*-setup.exe` **[code: `release-windows.ps1:198-220`]** |
| `/P`, `/S`, `/UPDATE`, `/R`, `/ARGS`, `/NS` parsing | Every install mode and the silent relaunch |
| `!insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"` | Closes the running app before files are replaced |
| The uninstaller registry keys (`${UNINSTKEY}`, `MainBinaryName`, `DisplayVersion`, `EstimatedSize`) | `Add or remove programs`, and upgrade detection |
| The `$UpdateMode` guards on shortcuts, Run key and app data | An update must not delete what it is updating |
| `webview2.nsh`, the `resources`/`binaries` `File` loops, `WriteUninstaller`, the `uninstall.exe` section | The app will not start or uninstall without them |
| `{{#if installer_hooks}}!include "{{installer_hooks}}"{{/if}}` | Otherwise every future hook silently stops working |

**Cost.** Tauri's template is a moving target: in the version read today it contains a WiX-migration path, a Restart Manager process check, multi-user support, `/NS`, per-language `.nsh` includes and the `MUI_FINISHPAGE_SHOWREADME` shortcut trick. A fork means diffing it on every Tauri upgrade. Budget: one file to re-read per upgrade, and one release-time check that the installer still installs, updates and uninstalls.

**A cheaper experiment worth trying first:** a hook file that declares `Page custom` at its top level. Tauri `!include`s the hook near the top of the template **[code: `installer.nsi`, `{{#if installer_hooks}}`]**, which is before the MUI pages are inserted, so the page may compile and appear first. It is unsupported and depends on that include staying where it is — treat it as a probe, not a design. **[inferred]**

## 5. Making it look like Retinue, not like NSIS

NSIS pages are native Win32 dialogs. The realistic ceiling without writing a C++ plugin (what DeepSeek did) is:

| Achievable with config + a light template | Achievable only with a drawn UI |
| --- | --- |
| Our logo on the welcome and finish pages | Rounded window corners |
| Our header strip on inner pages | A custom caption (minimise/close as we draw them) |
| Our icon on the setup file and in the window | A 6 px rounded progress bar |
| Our surface colour behind the pages (`SetCtlColors`) | Smooth dark-mode transition for every control |
| Our copy, sentence case | Hover and press states that match the app |

**Design translation** (`docs/design/design-system.md`: flat surfaces, no gradients, no glow, rounded rectangles, sentence case, monochrome chrome with status colour only when something is happening):

- **Palette.** One flat background per theme (light and dark), the app's text colour on top, and the primary button in the app's primary style. No translucency — the installer is not WebView2 and cannot blur; no gradient, no glow (`docs/design/design-system.md`).
- **Art.** The logo mark (rounded square) at 1× in the sidebar image and the header strip; nothing photographic, no gradient wash.
- **Copy**, sentence case, no exclamation marks:
  - Welcome: **"Install Retinue"** / "Retinue runs your coding agents as a team, on this computer."
  - Shortcut page: **"Create a desktop shortcut"** (checkbox), body "You can delete it at any time."
  - Finish: **"Retinue is ready."** / launch checkbox **"Start Retinue now"**.
  - Update (our app, not the installer): **"Updating. Retinue will reopen."** — the same sentence as the badge.
- **Where the art lives:** `apps/desktop/src-tauri/installer/` (new folder) for the two BMPs, so the bundle config stays short and the sources sit beside the config. The `.ico` files come from `assets/icon/`.

`docs/legal/third-party-notices.md` needs no line: BMP and ICO are output, not libraries.

## 6. Plan

### 6.1 Backend lane (config, template, hook)

1. **Assets.** Nothing to build yet: agree the file names and paths with the Director — `installer/header.bmp` (150 × 57) and `installer/sidebar.bmp` (164 × 314) in a new folder beside the config; the installer and uninstaller icons can reuse `assets/icon/retinue.ico`, which `bundle.icon` already points at (`../../../assets/icon/retinue.ico` from `src-tauri`).
2. **Config.** Add `installerIcon`, `headerImage`, `sidebarImage`, `uninstallerIcon` under `bundle.windows.nsis` in `tauri.conf.json`. Leave `installMode: "currentUser"`.
3. **Shortcut preference, phase 1 (hook only).** Add `windows/shortcut-pref.nsh` exactly as in §3.1: `NSIS_HOOK_PREFINISHPAGE` replaces the finish-page shortcut function and adds a LEAVE callback, and `NSIS_HOOK_POSTINSTALL` re-creates the shortcut on an update only when the stored value is 1. Wire it with `"installerHooks": "windows/shortcut-pref.nsh"`. Put a comment at the top saying it depends on the hook's include position and on MUI2 internals, so the next reader does not treat it as supported.
4. **Shortcut preference, phase 2 (template).** Copy Tauri's `installer.nsi` to `apps/desktop/src-tauri/windows/installer.nsi`, set `"template": "windows/installer.nsi"`, and add the page from §3.2 on the directory page. Keep the diff against upstream small and documented at the top of the file (upstream commit and date). Drop the phase-1 hook at that point: the page and the section do the job with no MUI internals.
5. **Tests.** NSIS has no unit tests worth writing here; the honest test is `scripts/installer-smoke.ps1` (the repository's `scripts/` folder, beside `release-windows.ps1`) — build the bundle, install silently into a temp directory, assert `uninstall.exe` and the shortcut, run the installer with `/UPDATE` over it, assert the shortcut is untouched, uninstall, assert both are gone. Wire it as an opt-in script (`npm run installer:smoke`), not CI: it needs an interactive desktop.
6. **CI.** `release.yml` builds on a Windows runner and SignPath signs the installer. Nothing new is needed: `tauri build` compiles the template there. Check the first PR's CI log shows `makensis` succeeded, and that the uploaded installer is the new one.
7. **Docs.** Update `docs/operations/updater.md` (§Installer), `docs/operations/release-checklist.md` (one line: "the installer still installs, updates and uninstalls"), and—if the template is forked—`.claude/skills/retinue-development/references/lessons/gates.md` with the FIX11 lesson repeated in a sentence ("a forked template is code you own; diff it every Tauri upgrade").

### 6.2 Director (art and copy, following `docs/design/design-system.md`)

1. Draw the two BMPs and the two ICOs at the exact sizes (§2), flat, our logo, sentence case, no gradient, no glow.
2. Write the copy in §5, in the product's voice, and check it against `docs/design/product.md`.
3. Check both looks: a light Stone installer and a dark Haze installer (Haze's dark is the one most people see).
4. Decide the phase-2 default if the owner wants otherwise: the recommendation is **checked by default, remembered**.
5. Look at the result on a real screen at 100% and 200% scaling. NSIS's `FitControl` stretch is the most likely visual defect.

### 6.3 Demo coverage

The 21 November rule ("everything is demoable") covers the *app's* screens. The installer is outside the preview bundle and cannot be demoed there. Record it in the demo coverage list with that reason: "the Windows installer is not part of the app bundle; its screens are checked by the installer smoke script and by eye."

## 7. Risks and what to verify before shipping

| Risk | Why it matters here | Check |
| --- | --- | --- |
| Fork drift | Upstream changes the template; our copy silently loses the process check or `$UpdateMode` | A dated diff review each Tauri upgrade |
| A hook that acts on other products (FIX11) | The 11 October incident: a rename made a hook uninstall the current app | No registry key outside `HKCU\Software\Retinue`; no `ExecWait uninstall.exe` |
| Shortcut re-created after the owner said no | The whole point of remembering the answer | Smoke test: untick, reinstall, no shortcut; update, no shortcut |
| Shortcut deleted by an update | Would look like data loss | Smoke test with `/UPDATE` |
| A stretched header at 200% | `FitControl` stretch is the default | Visual check at 100% and 200% |
| A PNG slipped into a BMP key | Build fails late, in `makensis` | File extension check in the smoke script |
| Signed installer and a changed template | Signing happens after the bundle is built, so this is fine — but the CI job must build the template, not a cached one | One release from a clean runner |

## 8. Open questions

- **Does Tauri resolve `template`/`headerImage` paths relative to `src-tauri` or to the repository root?** Tauri's other bundle paths are relative to the config file; verify with one build before committing paths. **[inferred]**
- **Does the stock template already create the desktop shortcut during a *passive manual* install?** Yes by code (`$PassiveMode = 1` → `CreateOrUpdateDesktopShortcut`), and with `$UpdateMode = 0` it wins. That is not a path Retinue ships today, but it will be if the updater ever falls back to passive. **[code]**
- **Whether NSIS's `$DESKTOP` follows a OneDrive-redirected desktop on this machine.** It should (it asks the shell), but the owner's Desktop is on `C:\Users\…\Desktop` today **[measured]**, so the redirected case is untested. **[inferred]**
- **How much of the custom page survives at 150% text scaling** (Windows accessibility). Untested.

## 9. Sources

- Tauri, Windows Installer (custom template, hooks, install modes): <https://v2.tauri.app/distribute/windows-installer/>
- Tauri config schema for `bundle.windows.nsis` (`template`, `headerImage` 150×57, `sidebarImage` 164×314, `installerIcon`, `uninstallerIcon`, `uninstallerHeaderImage`, `installerHooks`, `languages`, `startMenuFolder`, `compression`): `node_modules/@tauri-apps/cli/config.schema.json` in this checkout **[measured]**.
- Tauri's default NSIS template: <https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle/windows/nsis/installer.nsi>
- Shortcut rules and the `$UpdateMode` guard: <https://github.com/tauri-apps/tauri/blob/dev/crates/tauri-bundler/src/bundle/windows/nsis/includes/shortcuts.nsh>
- NSIS Modern UI 2 reference (bitmap sizes, `MUI_FINISHPAGE_SHOWREADME` and `_NOTCHECKED`, `SetCtlColors`): <https://nsis.sourceforge.io/Docs/Modern%20UI%202/Readme.html>
- DeepSeek Harness's installer as the art reference: `deepseek-installer.md` in this folder.
