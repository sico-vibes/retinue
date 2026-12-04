# The DeepSeek Harness installer, and what a stylized Retinue installer can learn from it

> **What this is:** research for the Director's brief of 3 December 2026, answering "check deepseek harness opensource project and check how their installer look like, how can we have a stylized installer like that".
> **Status:** research only.
> **Found:** `deepseek-ai/deepseek-harness`, **MIT licence**, with a desktop app under `apps/desktop/` that ships on Windows as **electron-builder NSIS with a fully custom, hand-drawn installer UI** — not the stock NSIS wizard, not MUI pages, and not a web view. Its own README documents the installer screen by screen, and the installer sources are in the repository.

Everything is marked **[code]** (a file I read at the path given), **[doc]** (a published page linked at the end), or **[inferred]**. I did **not** run their installer; the visual description below is from their source and their written specification, not from screenshots.

---

## 1. The project

| Fact | Value | Source |
| --- | --- | --- |
| Repository | `deepseek-ai/deepseek-harness` | [doc] |
| Licence | **MIT** | [doc] repository header and `LICENSE` |
| What it is | "an open-source agent harness … everything is a plugin", command `dsh` | [doc] README |
| Desktop app | Electron shell around the Harness web app, `apps/desktop/` | [code] `apps/desktop/README.md` §"The desktop application is an Electron shell…" |
| Windows package | electron-builder NSIS, x64 `.exe`, per-user | [code] `apps/desktop/electron-builder.config.mjs` |
| Installer source | `apps/desktop/installer/` — about twenty files of `.nsh`, `.h`, `.cpp` plus assets and per-language JSON | [code] |
| Installer spec | `apps/desktop/README.md` §"Windows installer interface" and §"Updates" | [code] |

The installer is not a thin skin over electron-builder's default. `electron-builder.config.mjs` sets `oneClick: false`, `perMachine: false`, `allowElevation: false`, `differentialPackage: true`, `installerLanguages` from its own locale files, and then **points `include` at its own `installer.nsh`**, which pulls in `pages.nsh`, `theme.nsh`, `drawing.nsh`, `path.nsh`, `lifecycle.nsh` and `uninstall.nsh` **[code]**. `beforeBuild` runs `prepare-windows-installer.ps1`, which produces `installer-ui/` (the brand bitmaps, the generated `strings.nsh`, and a compiled **`window-frame.dll`** that is code-signed alongside the installer) **[code: `electron-builder-config.mjs`, `beforeBuild`]**.

So: **electron-builder builds the payload; a custom NSIS UI does the presenting.** That is the pattern Retinue would copy, translated from electron-builder to Tauri.

## 2. What the screens look like

All layout numbers are 96-DPI logical pixels from `installer/theme.nsh` **[code]**.

### 2.1 One 600 × 600 window, not a wizard

- `INSTALLER_WINDOW_SIZE 600`; the window is a **borderless `nsDialogs` page** (`nsDialogs::Create 1018`) with its own caption drawn from controls: a draggable title strip (`InstallerDrag`), a minimise button at x=504 and a close button at x=548, each 40 × 32 **[code: `pages.nsh`, `InstallerCreate`]**.
- A brand bitmap sits at y=174 and is 196 px tall (`brand.png` in light, `brand-dark.png` in dark) **[code: `theme.nsh`, `pages.nsh`]**.
- One 120 × 44 primary button (`INSTALLER_BUTTON_X 240`, `Y 490`, corner diameter 20) **[code: `theme.nsh`]**.
- A **6 px progress track** at `(64, 482)`, 472 wide, with 4 px rounded ends, and a 14 px status line under it **[code: `theme.nsh`]**.
- Everything is scaled with `MulDiv(…, $InstallerDpi, 96)` so 200% displays get the same layout **[code: `pages.nsh`, `InstallerPlace`]**.

### 2.2 The pages

| Screen | What it shows |
| --- | --- |
| Welcome | brand art, one primary button, an editable **installation path** field with a Browse button (`InstallerEdit`, `InstallerBrowse`, `path.nsh` validation), minimise and close in the caption **[code]** |
| Progress | the same window with the 6 px bar and a status line; close is disabled and dimmed; the bar reads the pinned 7-Zip extractor's percentage, then eases to 100% over 600 ms before the finish state **[code: README]** |
| Finish | launch checkbox, checked by default; Close exits without launching; a launch failure restores the page for retry **[code: README]** |
| Uninstaller | its own welcome and finish pages using `uninstaller-sidebar.png`, converted to a **164 × 314 BMP** at build time **[code: README]** |

### 2.3 How the styling is actually done

- **GDI+, not images.** `pages.nsh` starts GDI+ (`gdiplus::GdiplusStartup`) and `drawing.nsh` draws the rounded progress bar, button states and text into memory bitmaps, which are painted into static controls on `WM_NOTIFY` **[code: `pages.nsh:43-48`, `drawing.nsh`]**.
- **Two palettes, chosen at startup.** `theme.nsh` defines light (`#FFFFFF` background, `#0F1115` text, `#0F1115` primary) and dark (`#151517` background, `#FFFFFF` text, `#F9FAFB` primary), reads `HKCU\…\Themes\Personalize\AppsUseLightTheme` for `auto`, and accepts `/THEME=light|dark|auto` **[code: `theme.nsh`, `InstallerResolveTheme`]**.
- **Cascadia-free typography:** `Microsoft YaHei UI`, 16 px buttons and 14 px status, loaded as a pixel-size font through their own `InstallerPixelFont` macro **[code: `theme.nsh`]**.
- **Eight languages** from one JSON file per language in `installer/locales/`, rendered into `strings.nsh` at build time; a repository check (`pnpm run check:i18n`) fails when keys, placeholders or command examples drift **[code: README]**.
- **DPIAwareness and hit-testing are hand-written**: `window-frame.cpp` is a 30 KB C++ NSIS plugin that supplies the caption, resize and paint behaviour the stock wizard cannot **[code: `installer/window-frame.cpp`]**.

That is the honest answer to "how did they make it look like that": **they wrote a small application**, drew it with GDI+, and compiled a helper DLL for the window chrome. There is no theme file, no CSS and no image-only shortcut that reproduces it.

## 3. What the installer does about updates

This is the part that matters most for the owner's first question, because DeepSeek solved the "gap" Retinue will have in `quiet` mode.

> "During a confirmed Windows update restart, a separate process displays a draggable status notice until the installation stage ends. The status process starts in the Windows system directory so it cannot pin the installation directory during replacement. The installer does not wait for this window; installation and relaunch continue if it cannot start or stops responding. A gap can remain before the new application window appears." **[code: README, §Windows installer interface]**

In code that is `installer/restart-status.h` and `restart-banner.h` **[code]**, plus a note that installation "waits for its local analytics intake before locking API admission and stopping the Host", teardown checks for running tasks, and `quitAndInstall()` after the confirmation **[code: README, §Updates]**.

Two lessons for Retinue:

1. **The helper must not live in the install directory.** Starting it from `%SystemRoot%\System32` is deliberate: a process running from `$INSTDIR` would lock the very files the installer replaces.
2. **The installer must not wait for the helper.** If it hangs, the update still completes.

Also worth noting: silent updates **wait up to ten seconds** for the affected app to exit and then **stop with exit code 2** if it is still running **[code: README]** — a deliberate alternative to killing it.

## 4. What transfers to Tauri, and what does not

| DeepSeek mechanism | In Tauri NSIS | Verdict |
| --- | --- | --- |
| Custom `include` that replaces the page set | `bundle.windows.nsis.template` replaces the whole `.nsi`; there is no page-only hook, but `installerHooks` can extend the stock template | **Template fork**, not an include |
| 600 × 600 borderless window with drawn caption | Possible in raw NSIS (`nsDialogs`, GDI+), but Tauri's template ships MUI2 pages and `/S` silent mode for updates | Doable, expensive |
| GDI+ rounded bar and buttons | Same technique works; NSIS is the same compiler | Doable |
| Two palettes from `AppsUseLightTheme` | Same registry read; the stock template has no dark mode | Doable in a custom template |
| Eight languages from JSON | Tauri has `languages` + `customLanguageFiles` (`.nsh` per language), generated the same way | Cheaper in Tauri |
| Editable install path | Tauri's stock directory page already offers it | Already there (GUI mode) |
| Separate status process during updates | Nothing in Tauri; would be our own sidecar | Optional |
| Brand images | Tauri has `headerImage` (150 × 57) and `sidebarImage` (164 × 314), both BMP | Cheapest first step |

## 5. What I recommend taking from it

1. **The shape of the effort, not the whole thing.** DeepSeek's installer is a designed product with its own caption, palette, DPI handling and tests (`test:installer` renders it off-screen at 100% and 200% in both palettes **[code: README]**). Retinue can reach 80% of the perceived quality with Tauri's brand images plus one custom page, and pay the last 20% only if the owner wants the full look.
2. **The update status process**, if the gap in `quiet` mode bothers the owner (see `retinue-silent-update.md` §5, option B).
3. **The ten-second wait then exit code 2** instead of force-killing a running app — Retinue's installer currently force-closes through the Restart Manager **[code: Tauri `process.nsh`]**, which is fine because our shell exits first, but the pattern is worth remembering for the helper case.
4. **The per-language JSON → generated `.nsh`** pipeline, if Retinue ever ships more than English. It is the only way to keep eight installers honest.

## 6. Not settled here

- **The real pixels.** I read the layout constants and the drawing code but did not build or run their installer, so I cannot say how it *feels*: easing, focus rings, hover timing. **[unverified]**
- **Whether electron-builder's own pages remain underneath.** `pages.nsh` calls `nsDialogs::Create 1018` and draws everything itself; whether any electron-builder page still renders behind it is not visible from the include alone. **[inferred]**
- **The exact window-frame API**, since `window-frame.cpp` is compiled into a DLL and I read only the build wiring, not the C++.
- **Which release first shipped it**: the README documents current `master`; the v0.2 desktop preview (29 September 2026) may have looked different. **[doc]**

## 7. Sources

- Repository: <https://github.com/deepseek-ai/deepseek-harness> (MIT).
- Desktop reference, including §"Windows installer interface" and §"Updates": <https://github.com/deepseek-ai/deepseek-harness/blob/master/apps/desktop/README.md>.
- Installer sources: <https://github.com/deepseek-ai/deepseek-harness/tree/master/apps/desktop/installer> — `pages.nsh`, `theme.nsh`, `drawing.nsh`, `path.nsh`, `uninstall.nsh`, `restart-status.h`, `restart-banner.h`, `window-frame.cpp`, `assets/`.
- Build configuration: <https://github.com/deepseek-ai/deepseek-harness/blob/master/apps/desktop/scripts/electron-builder-config.mjs>.
- Product page for context: <https://www.deepseek.com/en/download/>.
