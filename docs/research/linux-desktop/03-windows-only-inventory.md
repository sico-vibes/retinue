# Retinue's Windows-only surface: the complete inventory

Research question 4 of `00-summary.md`. Date 27 November 2026. Retinue at `63b6f0df` plus the working-tree edits `git status` lists (none in `src-tauri` or `crates/`). Research only.

Marks: **[V]** verified in code, with a citation; **[I]** inferred (mostly effort estimates).

Read this as a work list, not a problem list: the daemon and four shell modules were already written with `#[cfg(not(windows))]` arms, so "Windows-only" is often "Windows-only behaviour, cross-platform skeleton".

---

## 1. `apps/desktop/src-tauri/src` — the shell

| File | Lines | What it does on Windows | State today on Linux | The Linux equivalent | Job |
|---|---|---|---|---|---|
| `lib.rs` | 4,345 | Windows, tray, hotkeys, single instance, daemon launch and supervision, 81 commands, companion/dictation placement and resize, terminal launcher | Compiles only in principle: `use std::os::windows::process::CommandExt` is behind `#[cfg(windows)]` (`lib.rs:40-41`), the hook bridge name switches on `cfg!(windows)` (`lib.rs:497`), but the tray, the hotkey registration and `runtime_terminal` are unconditional | Tray → **none** (see §5); hotkeys → X11 only, portal on Wayland; terminal → `xdg-terminal-exec`/`$TERMINAL`/`x-terminal-emulator` with `bash -lc` | **Large**: split into `#[cfg]` modules and add a Linux launcher. **[I]** 5-8 days |
| `backdrop.rs` | 361 | Haze frosted glass: DWM acrylic, then blur; reads `EnableTransparency` | **Done**: `apply_effect`/`clear_effect`/`transparency_effects_off` all have `#[cfg(not(windows))]` no-ops (`backdrop.rs:204-243`) | Haze paints opaque; `data-backdrop` stays unset and the CSS follows (`ui/windowBackdrop.ts:16-25`) | **None**, except deciding the main window should not be transparent on Linux |
| `power.rs` | 357 | Keep the machine awake during a turn (`SetThreadExecutionState` on a parked thread, `power.rs:133-210`) | **Stub**: `NoopPower` returns `Ok(())` and claims success (`power.rs:116-131`) — a lie on Linux | D-Bus `org.freedesktop.ScreenSaver.Inhibit` / `org.gnome.SessionManager.Inhibit`, or `systemd-inhibit` | **Small**: one backend behind the existing trait. **[I]** 1-2 days |
| `pty.rs` | 681 | Terminal dock: `portable-pty`, shell picker (PowerShell, pwsh, cmd), resize, scrollback | Unix arms exist: `sh` → `/bin/sh` (`pty.rs:247-250`), `cfg(not(windows))` at `:218`, `:599` | Shell picker from `$SHELL`, then `/bin/bash` | **Small**: mostly the picker and the labels. **[I]** 1 day |
| `speech.rs` | 911 | On-device dictation (cpal capture, sherpa-onnx) plus the Whistle `needle.exe` runner | `retinue-speech` features `native` are always on in the desktop (`Cargo.toml:16`) | ALSA via cpal (`libasound2-dev`), sherpa-onnx builds on Linux, Whistle has no Linux engine | **Medium**: build deps plus a catalogue decision. **[I]** 2-3 days |
| `updates.rs` | 1,161 | Tauri updater: channels, background check every 4 h, download and install | Works, but Tauri's updater artefact on Linux is the **AppImage only** | AppImage in place; a deb build must say "download the new version" | **Small-medium**: honest messaging per package type. **[I]** 2 days |
| `harness_updates.rs` | 231 | Runs a discovered CLI directly to read or apply its version | Platform-neutral (no shell, no window) | Same | **None** |
| `clipboard.rs` | 47 | Clipboard image for paste | `arboard` 3.7 is cross-platform | Same; needs a Wayland data-device backend, which arboard has | **None** |
| `distribution.rs` | 167 | Is this the Microsoft Store copy (MSIX)? Reads the package identity and toggles the startup task | `detect_packaged` returns `false` off Windows (`distribution.rs:33-36`), startup task arms are `#[cfg(windows)]` (`:84-141`) | Always `Direct` | **None** |
| `main.rs` | 5 | `windows_subsystem = "windows"` | Harmless on Linux | — | **None** |

**Where the Windows assumptions hide in `lib.rs`:**

- **Tray** `build_tray`/`build_tray_menu`/`refresh_tray_sessions` (`lib.rs:3632-3690`), `TrayIconBuilder` imported unconditionally (`lib.rs:20`), the approval badge drawn into the tray icon (`approval_overlay`, `lib.rs:655-712`), and the close-to-tray branch (`lib.rs:3827-3845`). Tauri's tray on Linux needs `libayatana-appindicator`, and **GNOME shows no tray icons without a shell extension** — the same gap that makes T3 ship no tray at all.
- **Global shortcuts** registered in `setup` (`lib.rs:3805-3815`) and by `set_companion_hotkey`/`set_dictation_shortcut` (`lib.rs:2928-2946`). X11 only; on Wayland the plugin is disabled by tao upstream.
- **Autostart** `tauri_plugin_autostart::init(..., MacosLauncher::LaunchAgent, None)` (`lib.rs:3723`). On Linux the plugin writes `~/.config/autostart/*.desktop`, which works; nothing to change.
- **Single instance** `tauri_plugin_single_instance` (`lib.rs:3701`). Works on Linux through a D-Bus name; nothing to change.
- **Notifications** `tauri_plugin_notification` (`lib.rs:3724`). On Linux it needs a notification daemon (present on every desktop) and on Wayland may need a portal; works, but the "flash the taskbar" call (`flashMainWindow` → `requestUserAttention`, `apps/desktop/src/desktopIntegrations.ts:38-40`) is X11-only.
- **`runtime_terminal`** launches Windows Terminal or `powershell.exe` with `CREATE_NEW_CONSOLE` for provider sign-in (`lib.rs:2042-2268`). On Linux this is a terminal emulator: `xdg-terminal-exec`, then `$TERMINAL`, then a fixed list (`gnome-terminal`, `konsole`, `xterm`), running `bash -lc "<cli> login"`.
- **`program_on_path`** (`lib.rs:2236`) looks for `.exe` names. On Linux it should honour `$PATH` and not append `.exe`.
- **Companion placement** uses `available_monitors()`, `primary_monitor()` and work areas (`lib.rs:2350-2720`). Tauri returns monitor lists on Linux, but on Wayland the *set_position* that follows is a no-op (tauri#14913), so placement silently fails there. The maths itself is portable.
- **File pickers and export paths** are `tauri-plugin-dialog`; portable. Two copy strings mention Windows (§4).

---

## 2. Crates

| Crate / module | Windows-only part | Linux equivalent | Job |
|---|---|---|---|
| `crates/retinue-speech` (`catalog.rs`, `engine.rs`, `needle.rs`, `capture.rs`) | Whistle's engine is `windows-x86_64/needle.exe` from a pinned Hugging Face revision (`catalog.rs:180-207`, `:272-278`); sherpa-onnx native build | sherpa-onnx on Linux (cpal→ALSA); **remove Whistle from the Linux catalogue** and keep Parakeet/Zipformer (both are sherpa models) | **[I]** 2-3 days |
| `crates/retinue-process` (`lib.rs`) | `CREATE_NO_WINDOW`, job objects, `hide_window` (`lib.rs:11-90`); no console windows to hide on Linux | Arms already exist: `#[cfg(not(windows))]` no-ops at `:63`, `:74`, `:83` | **None** (`cargo test -p retinue-process` already runs on the Linux CI job, `.github/workflows/ci.yml:441-442`) |
| `crates/retinue-wsl` | WSL distro discovery through `wsl.exe` (`src/lib.rs:4-15`), 87 lines | Nothing; WSL does not exist on Linux | **None** — no crate depends on it; exclude it from a Linux workspace check or leave it unbuilt |
| `crates/retinue-daemon/src/secrets.rs` | Windows Credential Manager (`store` arms at `:124-195`) | **Done**: Secret Service keyring when running and unlocked, else `0600` owner-only files, with a verified migration (`:186-330`) | **None**; only the UI copy (§4) |
| `…/sandbox.rs` | `icacls` ACL tightening on the data folder; doctor check re-reads `(I)` markers (`:26-155`) | **Stub** (`:53-58`) — the folder is not restricted on Linux | Real job: `0700` on the data folder (Linux has no inherited ACLs to inherit wrongly) and a doctor row that says "permissions", not "ACL". **[I]** half a day |
| `…/upkeep.rs` | `GetDiskFreeSpaceExW` for the free-space warning (`:272-283`) | **Stub**: `free_bytes` returns `None` (`:284-286`), so storage checks say "unknown" instead of guessing | `statvfs`. **[I]** a few hours |
| `…/owner_computer.rs` | The owner's own Windows computer: a Windows UI-Automation driver (`open-computer-use` v1.1.4, a staged `.exe`), 1,051 lines, behind `experimental.ownerComputer` | **Nothing.** This capability is Windows UI Automation all the way down | Gate it: `cfg!(windows)` so the module offers no MCP server and no `owner_*` tool exists. Do not port. **[I]** half a day |
| `…/agent_install.rs` | Managed CLI downloads: `platform_supported()` is `cfg!(windows)`, and the plan says "One-click installs are for Windows in this version" (`:455-460`, `:537-540`); assets named `claude.exe`, `codex-x86_64-pc-windows-msvc.exe`, `pi-windows-x64.zip`, `opencode-windows-x64` (`:134-164`) | The same releases publish Linux assets; `platform_key()` already answers `linux-x64` (`:578-582`) | **Medium**: a Linux row per provider, `platform_supported` widened, the `.exe` suffix handling made conditional. **[I]** 3-4 days |
| `…/paths.rs` | `%LOCALAPPDATA%\Retinue` | **Done**: `$XDG_DATA_HOME/retinue` or `~/.local/share/retinue` | **None** |
| `…/computer.rs`, `browser.rs`, `channels.rs`, `connectors*.rs`, `media.rs`, `git_ops.rs`, `worktree*.rs` | Windows paths in *data* only (each goes through `paths.rs`) | Fine | **None** |
| `crates/retinue-runtime`, adapters, storage | — | Already tested on Linux (`.github/workflows/ci.yml:433-448`) | **None** |

**The daemon is the part that is nearly ready.** `docs/research/multi-device/04-linux-headless.md` describes the headless Linux host that already ships (`retinued` runs as a systemd user unit on the VPS), and the Linux CI job keeps it honest.

---

## 3. UI: `apps/desktop/src`

| Where | What is Windows-shaped | Linux answer | Job |
|---|---|---|---|
| `transport/platform.ts:29-41` | `DESKTOP_PLATFORM` sets `tray: true`, `autostart: true`, `updater: true` for every desktop | The capability object already gates the UI; add an OS field and set `tray: false` on Linux | **Small** (data + one test) |
| `ui/SettingsSheet.tsx:625-630` | "Start with Windows", "Close to tray" | "Start at sign-in"; hide close-to-tray (there is no tray), or offer "Keep running in the background" | **Small**, plus preview fixtures |
| `desktopIntegrations.ts:1-40` | `app_distribution` (MSIX) and the startup-task commands gated by `isStoreCopy()`; `requestUserAttention` | `isStoreCopy()` already resolves to `Direct` (the Rust side returns `false`), so the branch is inert; drop the taskbar flash on Wayland | **None / small** |
| `ui/ConnectorsPage.tsx:63,65`, `ui/PiPage.tsx:2,56`, `ui/SecretsPage.tsx:1` | "Kept in Windows Credential Manager. Employees never see it." | "Kept in the system keychain" when `console.status` reports `secret-service`, "in a protected file only you can read" for the file backend | **Small** (copy, driven by a daemon fact that already exists) |
| `ui/NativeRemote.tsx:134-181` | Windows Firewall steps and messages | Linux firewalls are per-distro (`ufw`/`firewalld`); **hide this page on Linux** for v1 | **Small** |
| `ui/FirstRunOnboarding.tsx:150` | "Not found on this Windows device" | "Not found on this device" | **Trivial** |
| `ui/NewProjectDialog.tsx:28`, `ui/ProposalCard.tsx:40` | "Windows reserves that name", folder names Windows forbids (`con`, `prn`, `aux`…) | Keep the check on Windows; on Linux only forbid `/` and the empty name | **Trivial** |
| `ui/App.tsx:4138` | "Windows did not report a file path" | "The system did not report a file path" | **Trivial** |
| `ui/theme.css:102`, `ui/themes/haze.css:33`, `ui/fonts.ts:22-24` | Default UI font resolves to Segoe UI | Default to bundled Inter on Linux, Geist Mono for mono | **Small** |
| `ui/polish.css:38` + 7 `::-webkit-scrollbar` rules | `scrollbar-width`/`scrollbar-color` — `scrollbar-color` is never supported in WebKit | One global `::-webkit-scrollbar` block | **Small** |
| `ui/shortcuts.ts` (80 `Ctrl+` labels) | Labels already say "Ctrl" and the handlers accept `metaKey` (`shortcuts.ts:56`, `:112`) | Nothing | **None** — this one is already right |
| `ui/windowBackdrop.ts:16-25` | — | Already degrades honestly | **None** |
| Backslash paths in copy | `ui/*.tsx` show daemon-provided paths; **no** hard-coded `C:\` outside tests | — | **None** found |

**Not found, worth saying explicitly:** no Web Speech API use (dictation is native), no `OffscreenCanvas`, no `<dialog>`, no native `popover` attribute, no `field-sizing`, no `view-transition`. The UI's risk surface is genuinely small.

---

## 4. Packaging and release

| Thing | Today | Linux |
|---|---|---|
| Bundle target | `"targets": ["nsis"]`, `windows.nsis.installMode: "currentUser"` (`tauri.conf.json:51-55`) | Add `"deb"` and `"appimage"` per platform; keep NSIS for Windows |
| Sidecar staging | `scripts/stage-daemon.mjs` hard-codes `retinued.exe`/`retinue-hook.exe` and writes `<name>-<target-triple>.exe` (`:28-36`) | Drop the `.exe` when the triple is not Windows. **[I]** 1 hour |
| WebView install | `windows.webviewInstallMode: downloadBootstrapper` (`tauri.conf.json:53`) | Ignored on Linux; instead depend on `libwebkit2gtk-4.1-0` in the deb |
| Icons | `.ico` plus a master PNG (`tauri.conf.json:45-48`) | Tauri generates the PNG set for Linux from the same source |
| Desktop entry / category | `"category": "DeveloperTool"` (`:39`) | Tauri writes a `.desktop`; needs `StartupWMClass` and `MimeType=x-scheme-handler/...` if deep links matter |
| Updater | `latest.json` on GitHub Releases, minisign key, two channels (`tauri.conf.json:57-64`; `updates.rs:23-30`) | Linux section of `latest.json` points at the AppImage; the deb cannot self-update |
| Signing | Windows: the release script signs; Smart App Control on the owner's PC blocks local native builds | Linux packages are unsigned (normal for AppImage); the deb needs no signature for a self-hosted download |
| Microsoft Store | `packaging/msix/*` and its startup task (`distribution.rs:1-8`) | Not applicable |
| winget | `packaging/winget/make-manifests.mjs` | Not applicable; AUR is the Linux analogue if the owner wants one |
| CI | Nine Windows jobs, one Linux job that builds and tests the daemon only (`.github/workflows/ci.yml:413-448`) | A Linux job that builds the desktop bundle is the missing proof |

---

## 5. The four items with no 1:1 equivalent (decide, do not port)

1. **Tray.** Windows has a tray with a session menu, an approval count badge, and close-to-tray. GNOME without an extension shows nothing; KDE/XFCE show an `AppIndicator`. **Recommendation:** ship a tray where it exists, and on Linux make the close button quit (the default `closeToTray` becomes `false` on Linux), with the companion as the way to keep the app handy. This is the honest reading of "the same app", and it is what T3 avoids by having no tray at all.
2. **Keep-awake.** Silent no-op today. Must become a real inhibitor or an overnight automation can let the machine sleep mid-turn.
3. **Haze frosted glass.** Windows DWM only. Opaque on Linux, by design.
4. **Microsoft Store copy.** A distribution channel, not a feature. `distribution.rs` already answers `Direct` off Windows.

---

## 6. Size of the whole inventory

**[I]** Summing the ranges above: **about 20 to 26 developer-days** for the shell and daemon work to a Linux build the owner can use daily, before the frontend batch (`02-webview-fidelity.md` §4, ~4 days) and before CI and release (`04-plan.md`, ~5 days). The single largest item is `lib.rs`: it is not hard, it is wide.
