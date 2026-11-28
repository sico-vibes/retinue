# How T3 Code ships Linux

Research question 1 of `00-summary.md`. Date 27 November 2026. T3 Code read at `09418562d` in `C:/Users/Sico Vibes/Desktop/DevCN/_research/t3code`; Retinue at `63b6f0df` plus the working-tree edits listed by `git status` (none in `src-tauri`). Research only: nothing built, nothing run on Linux.

Marks: **[V]** verified in code or docs in one of the two repositories, with a citation; **[I]** inferred, with the reason.

---

## 1. The short answer

T3 ships two Linux files per architecture, **an AppImage and a `.deb`**, built on Ubuntu 24.04 runners for `x64` and `arm64`. It ships no Snap, Flatpak or RPM of its own; a community AUR `t3code-bin` PKGBUILD repacks the release AppImage. Auto-update works only for those two, because `electron-updater` replaces an AppImage in place and installs a `.deb` through `dpkg`.

Its GUI is identical across Windows, macOS and Linux because every platform runs **the same Chromium** (`electron` 44.10.1) rendering **the same web client**. That is the one structural reason for "1:1", and it is the reason Retinue, which renders with WebKitGTK on Linux, cannot claim it without work. `02-webview-fidelity.md` takes that up.

T3 also pays a Linux tax that is easy to miss from the outside: a GNOME Shell extension, two native screenshot helpers (KDE and Hyprland), a freedesktop portal global-shortcut client over D-Bus, a password-store backend chooser, an XDG colour-scheme watcher and Hyprland version checks. Its 1:1 widgets do not make its *features* free.

---

## 2. Packaging formats

| Format | Shipped by T3 | Evidence |
|---|---|---|
| AppImage (x64, arm64) | Yes, primary | `scripts/build-desktop-artifact.ts:2962` (`target === "AppImage" ? [target, "deb"]`); `release.yml:716-723`, `:742-748` |
| deb (x64, arm64) | Yes | same lines; `build-desktop-artifact.ts:2988-3008` |
| rpm | No | `build-desktop-artifact.ts:2962` names only AppImage and deb |
| Snap | No | no `snap` target anywhere in `scripts/build-desktop-artifact.ts` |
| Flatpak | No | same |
| AUR | Community, `t3code-bin` repacks the release AppImage | `packaging/aur/t3code-bin/PKGBUILD:1-6`; `packaging/aur/README.md` |

**[V]** The AppImage runtime is pinned to `appimage: "1.0.3"` so hosts with only FUSE 3 do not need `libfuse2` (`build-desktop-artifact.ts:2955-2957`).

**[V]** The `deb` declares its dependency names for both the Debian 13 / Ubuntu 24.04 64-bit-time names and the older names, for example `libasound2t64 | libasound2` (`build-desktop-artifact.ts:2994-3007`). It also installs an AppStream metainfo file and the licence text (`:2990-2993`).

**[V]** `afterPack` (`scripts/linux-after-pack.ts:22-38`) does two Linux-only jobs: it strips group/other write bits that Electron's Linux zip carries into the bundle, and it scans the packaged binaries' glibc needs to write `libc6 (>= <minor>)` into the deb's `Depends`.

**[V]** Deb and AppImage artefacts are named with a version (`artifactName: "T3-Code-${version}-${arch}.${ext}"`, `:2826`) except when publishing, where the AppImage drops the version so `electron-updater` can replace it in place (`:2981-2987`).

Desktops entry, icon, category and protocol handler come from electron-builder:

- **Linux config:** `executableName: "t3code"`, `icon: "icons"`, `category: "Development"`, `synopsis`, `maintainer`, `protocols: [{ schemes: ["t3code", "t3code-dev"] }]`, and `desktop.entry.StartupWMClass: "com.t3tools.T3Code"` to match Electron's `WM_CLASS` so the dock associates the window with the launcher (`build-desktop-artifact.ts:2961-2979`).
- **Icons:** nine PNG sizes 16 to 512 (`LINUX_ICON_SIZES`, `:65`), resized with ImageMagick at build time, which is why the build image installs it (`release-desktop.yml:513-527`).
- **Protocol handler:** `x-scheme-handler` for `t3code` in the desktop file, which is what makes sign-in and deep links return to the app; at runtime the scheme is also registered as a privileged Electron scheme (`apps/desktop/src/electron/ElectronProtocol.ts:111-130`).

---

## 3. How it builds them

**[V]** One reusable workflow, `release-desktop.yml`, called once per platform and architecture from `release.yml`. The Linux calls are:

- `desktop_linux_x64`: runner `blacksmith-32vcpu-ubuntu-2404`, target `AppImage`, `arch: x64`, `rust_target: x86_64-unknown-linux-gnu`, `cli_archive: true`, `launch_check: true` (`release.yml:701-723`).
- `desktop_linux_arm64`: runner `blacksmith-16vcpu-ubuntu-2404-arm`, `arch: arm64`, `aarch64-unknown-linux-gnu`, no launch check (`release.yml:727-748`), because `node-pty` has no Linux prebuild and compiles from source, so arm64 is built on arm64 hardware rather than cross-built (`release.yml:725-726`).

**[V]** The Linux job installs `libsecret-1-dev pkg-config libgtk-3-0t64 libnss3 libasound2t64 libgbm1` plus ImageMagick (`release-desktop.yml:513-527`). `libsecret` is needed because a native helper the app ships links against it, and the build refuses to run off Linux for that reason (`build-desktop-artifact.ts:485-492`).

**[V]** The JS bundle is built once (`build_bundle`) and downloaded by every platform job, so only packaging and native helpers happen per platform (`release-desktop.yml:1-7`, `:278-283`).

**[V]** Packaging is one command, `vp run dist:desktop:artifact --platform linux --target AppImage …`, which is `scripts/build-desktop-artifact.ts` building electron-builder's config in code (`release-desktop.yml:590-680`).

**[V]** A packaged-app launch check runs on the x64 job: it installs `xvfb`, extracts the AppImage with `--appimage-extract`, and opens the app against a seeded database before anything is uploaded (`release-desktop.yml:735-754`). This is the closest thing T3 has to "it actually starts on Linux", and Retinue has no equivalent today.

---

## 4. Auto-update on Linux

**[V]** `electron-updater` 6.8.9 (`apps/desktop/package.json:32`). The rule is explicit: "Automatic updates on Linux require the AppImage or the .deb package" (`apps/desktop/src/updates/DesktopUpdates.ts:370-372`).

**[V]** AppImage: the updater replaces the file in place, which only works when the artefact name carries no version (`build-desktop-artifact.ts:2981-2987`).

**[V]** deb: the app reads a `package-type` marker next to its resources and, when it says `deb`, lets `electron-updater` install with `dpkg` (`DesktopUpdates.ts:469-478`).

**[V]** Everything else is off with a reason string: a development build, an unpacked build, no update feed, or `T3CODE_DISABLE_AUTO_UPDATE` (`DesktopUpdates.ts:348-374`). Update feeds are the release's `latest*.yml`, merged per channel by the release job (`release-desktop.yml:808-837`; `scripts/merge-release-update-manifests.ts`).

**[I]** So a user who installs an RPM, a distro package or an unpacked tarball gets no updates. T3 accepts that rather than building its own updater.

---

## 5. Desktop integration, item by item

| Item | What T3 does | Evidence |
|---|---|---|
| Single instance | `app.requestSingleInstanceLock()`; the second process exits and the first gets the deep link | `apps/desktop/src/app/DesktopClerk.ts:112`; `electron/ElectronApp.ts:167` |
| Protocol handler | `t3code://` and `t3code-dev://` declared in the Linux config and registered as privileged schemes; deep links arrive as `RunEvent::Opened` on the running process | `build-desktop-artifact.ts:2968-2973`; `ElectronProtocol.ts:111-130` |
| Autostart | **Not implemented.** No `setLoginItemSettings`, no `~/.config/autostart` writer | grep of `apps/desktop/src` for `setLoginItemSettings` and `autostart` finds only test names |
| Tray | **None.** T3 has no tray icon on any platform | grep for `new Tray` finds nothing in `apps/desktop/src` |
| Global shortcuts | Only one, the SnapShot capture key. X11 uses `globalShortcut.register`; Wayland uses the freedesktop portal `org.freedesktop.portal.GlobalShortcuts` over D-Bus, with a consent prompt | `apps/desktop/src/snapShot/DesktopSnapShot.ts:748-756`, `:1349`; `snapShot/PortalCaptureShortcut.ts:19-24` |
| Notifications | In-app; the dock/taskbar badge is `app.setBadgeCount` on Linux and macOS, an overlay icon on Windows | `ipc/methods/notificationBadge.ts:20-42` |
| Secrets | Chromium/libsecret via Electron `safeStorage`, with a chosen backend; see §6 | `linuxSecretStorage.ts` |
| Window chrome | Frameless with a native title-bar overlay: `titleBarStyle: "hidden"` plus `titleBarOverlay` for the window buttons, on Windows and Linux alike; macOS uses `hiddenInset` and native traffic lights | `window/DesktopWindow.ts:335-357`, `:502` |
| Transparent decorations | The overlay colour is `#01000000`, with the comment that `#00000000` "does not work correctly on Linux" | `window/DesktopWindow.ts:95` |
| Window opacity | "Linux lacks Electron window opacity" (`setOpacity`) | `window/DesktopWindow.ts:331-332` |
| Never-blank reveal | On Linux the first reveal also waits for `did-finish-load`, not only `ready-to-show` | `window/DesktopWindow.ts:1033-1036` |
| Colour scheme | Watches the XDG settings portal `org.freedesktop.appearance color-scheme` so the app follows GNOME's dark mode | `electron/LinuxColorScheme.ts:1-45` |
| Terminal/pty | `node-pty` 1.2.0-beta in the local server process, spawned shells inherit the login-shell environment (below) | `apps/server/package.json:71` |
| Agent CLI `PATH` | The desktop probes the user's login shell with `-ilc` and a capture command, keeps `PATH` plus a fixed list (`SSH_AUTH_SOCK`, `XDG_*`, `DBUS_SESSION_BUS_ADDRESS`, `DISPLAY`, `LANG`…), and hands that environment to the backend over fd 4 | `shell/DesktopShellEnvironment.ts:102-120`; `packages/shared/src/shell.ts:159-177`, `:243-300`, `:385-400` |

**[V]** The `PATH` rule is the one that actually decides whether agents work: a desktop launched from a GUI session often has a shorter `PATH` than a terminal, and T3 reads the login shell's own `PATH` instead of guessing (`packages/shared/src/shell.ts:385-400`).

---

## 6. Secrets: `linuxSecretStorage.ts` and the keyring

**[V]** The file is small and is about *choosing a backend*, not about storing. Electron's `safeStorage` reaches libsecret through Chromium, and Chromium picks a password store from `XDG_CURRENT_DESKTOP` (`apps/desktop/src/linuxSecretStorage.ts:11-24`).

**[V]** Chromium's own choice is trusted for GNOME, Deepin, Pantheon, UKUI, Unity, X-Cinnamon, XFCE and KDE. LXQt is the exception where Chromium "still selects basic text", so T3 forces `gnome-libsecret`; any desktop Chromium does not recognise also gets `gnome-libsecret`, because that is the freedesktop default (`:37-65`).

**[V]** The preference (`auto`, `gnome-libsecret`, `kwallet`, `kwallet5`, `kwallet6`) is read from the settings file *before* Electron starts, because the switch must be passed as a Chromium command-line flag before `app` is ready (`app/DesktopEarlyElectronStartup.ts:69-83`).

**[I]** So T3 does not write its own secret store on Linux; it depends on a running keyring service and reports honestly when the backend is "basic text" (unencrypted). Retinue's daemon already went further: `crates/retinue-daemon/src/secrets.rs:186-330` uses the Secret Service keyring when it is running and unlocked, and owner-only `0600` files otherwise, with a verified migration between them.

---

## 7. What `gnome-extension/` is for (it is not the tray)

**[V]** It is the **SnapShot** capture helper, not a tray or AppIndicator shim. Its whole description: "Allows T3 Code to capture the focused window, identify it for optional accessibility text, and animate it into T3 Code. Disable this extension to revoke access." (`apps/desktop/gnome-extension/metadata.json:1-8`). It declares `shell-version` 45 to 51.

**[V]** It ships as five files listed in `gnome-extension/bundle.json`, bundled into the app resources (`scripts/build-desktop-artifact.ts:23`, `:1006-1007` exclude the source tree and ship the bundle).

**[V]** The equivalent on other desktops is a native helper per compositor: `native/kde-snap-shot` for KDE and `native/hyprland-snap-shot` for Hyprland, built and cached in the Linux release job (`release-desktop.yml:217-225`). The app picks a backend and carries per-compositor quirks, down to checking Hyprland release commits (`app/DesktopEarlyElectronStartup.ts:79-120`).

**[I]** This is the concrete proof of the claim in §1: T3's *rendering* is identical everywhere, and its *features* are not. Three separate capture implementations exist, none of them shared with Windows.

---

## 8. Why its GUI is 1:1

**[V]** The main window loads `t3code://app/`, a scheme served from the shipped web client (`electron/ElectronProtocol.ts:15-28`, `:250-280`), inside Electron 44's Chromium (`apps/desktop/package.json:25`). The same bundle runs on Windows and macOS, so the CSS engine, layout, fonts (where bundled), canvas and WebGL are the same build of Chromium.

**[V]** The window is frameless on Windows and Linux with a native overlay for the buttons, so the *title bar* is also the same on those two (`window/DesktopWindow.ts:335-357`). The only platform-specific chrome is macOS's traffic lights.

**What that costs**, from the same repository: about 150 MB of Chromium per install **[I]** (the AppImage is Electron-sized; the release collects `release/*.AppImage`, `*.deb`, `*.exe`, `*.dmg` from one Electron bundle, `release-desktop.yml:794-818`), a Chromium security-update cadence in the app's own release train, and the three capture implementations in §7.

---

## 9. What Retinue should copy from this, and what it cannot

**Copy directly** (each is cheap and independent of the webview choice):

1. **Two formats, x64 and arm64, AppImage and deb**, built per architecture on Ubuntu runners. Tauri produces both from one `tauri build` (§ `04-plan.md`, CI batch).
2. **A pinned AppImage runtime and a glibc floor written into the deb**, so the package installs on Debian 13 / Ubuntu 24.04 and newer (`linux-after-pack.ts:22-38`).
3. **An AppStream metainfo file and the licence in `/usr/share/doc`** (`build-desktop-artifact.ts:2990-2993`).
4. **A launch check on the runner**: install under `xvfb`, open the app against a seeded database, only then upload (`release-desktop.yml:735-754`).
5. **A `StartupWMClass`** in the desktop entry, or the dock shows a second, unnamed icon (`build-desktop-artifact.ts:2974-2979`).
6. **The login-shell `PATH` probe.** Retinue currently inherits the environment of the process that launched it (`apps/desktop/src-tauri/src/lib.rs:448` onward starts `retinued` as a child), which on a Linux desktop session can miss `~/.local/bin`, `~/.cargo/bin` and nvm's `PATH`.

**Cannot copy**: the 1:1 rendering. That needs Chromium, and Tauri 2 does not offer it (`02-webview-fidelity.md` §3).

**Should not copy**: T3's habit of an in-app badge only, with no tray. Retinue's close-to-tray and tray session menu are real Windows behaviour the owner uses; Linux needs its own answer, not a silent removal (`03-windows-only-inventory.md` §8).
