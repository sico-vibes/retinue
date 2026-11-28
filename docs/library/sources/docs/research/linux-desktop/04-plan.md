# The Linux work plan, in batches

Research question 5 of `00-summary.md`. Date 27 November 2026. Read `01` to `03` first. Research only: nothing built.

Marks: **[V]** verified in code, with a citation; **[I]** an estimate or an inference, with the reason.

---

## 0. Where this corrects the three lanes already running

The Director has Ada starting three lanes: **(A)** make `retinue-desktop` compile and run on Linux with cfg gates and a CI job, **(B)** speech crate and daemon Linux parity, **(C)** Linux bundles (deb, AppImage) and the release/updater pipeline. The plan below keeps that shape. Five corrections, in order of how much they would cost if missed:

1. **"Compiles" is a much smaller milestone than it looks, and the first blocker is not in `lib.rs`.** `scripts/stage-daemon.mjs:28-36` hard-codes `retinued.exe` and writes `<name>-<target-triple>.exe`. Tauri's `externalBin` looks for `binaries/retinued-<triple>` on Linux, so **lane A cannot reach a bundle at all until this script is fixed** — which sits in lane C's area. Give the script to lane A (it is a build input, not a release artefact) and note it in C. **[V]** `stage-daemon.mjs:28-36`, `Cargo.toml`/`tauri.conf.json:50`.
2. **A deb cannot self-update.** Tauri's updater on Linux ships an AppImage artefact and nothing else ([V] `v2.tauri.app/plugin/updater`, "On Linux, Tauri will create the normal AppImage … It will be re-used by the updater"). Lane C must write the honest path for a deb install (compare versions, open the release page) rather than promise an update. This is the single most likely place to over-claim in the release notes.
3. **Speech is bigger than "parity".** Whistle's engine is `windows-x86_64/needle.exe` from a pinned revision ([V] `crates/retinue-speech/src/catalog.rs:180-207`); there is no Linux engine to point at, so the Linux catalogue must drop Whistle rather than swap a URL. Lane B should hand speech to its own small batch (§5, batch 6) and finish the daemon items it can actually test on the existing Linux CI job.
4. **`agent_install` is not parity, it is a feature port.** `platform_supported()` is `cfg!(windows)` ([V] `crates/retinue-daemon/src/agent_install.rs:455-460`) and every asset name carries a Windows suffix (`:134-164`). It is 3-4 days, not a flag. Put it in its own batch so it does not hold lane B.
5. **Do not spend lane A on the companion on Wayland.** Always-on-top and absolute placement are upstream no-ops ([V] tauri#3117, tauri#14913); the honest Linux behaviour is a documented fallback (§4). Time spent there is time not spent on the main window, which can be 1:1.

One addition nobody has in the three lanes: **the frontend batch** (§5, batch 4). It is not optional — without it the Linux app has default scrollbars, Segoe-less fonts and a Settings page that says "Start with Windows".

---

## 1. Rules that apply to every batch

- Lanes never commit; the Director reviews, runs the gates, merges, releases ([V] `AGENTS.md`, "Delegation pipeline"; skill `references/pipeline.md`).
- One owner per file. Where two batches must touch the same file, the plan says which one owns it and how the other asks (a config overlay, or a proposed line in the report).
- Every change updates the skill (`retinue-development`), and any new user-visible state gets its preview fixture and demo entry ([V] `AGENTS.md`, "everything is demoable").
- The build proof is **GitHub `ubuntu` runners**, because Smart App Control blocks local native builds on the owner's Windows PC and there is no WSL. A lane that cannot build must say so and leave the change unverified rather than claim it works.

---

## 2. Batch order and why

```
1  shell compiles, starts, main window          (Ada, 5-8 d)
2  daemon Linux gaps                            (Ada, 3-4 d)      runs beside 1
3  staging, bundles, Linux CI job               (Ada, 4-5 d)      starts after 1's first green build
4  frontend parity                              (Director, 3-4 d) starts after 1
5  release + updater honesty                    (Ada, 2-3 d)      after 3
6  speech on Linux                              (Ada, 2-3 d)      after 1, independent of 2-5
7  the owner's real-desktop pass                (owner, 1 d)      after 1-4
```

Everything before batch 7 is provable on CI. Batch 7 is the only part that needs a desktop.

---

## 3. Batch 1 — the shell compiles, starts, shows the main window

**Owner:** Ada lane A. **Gate:** `ubuntu-latest` builds the bundle and the app opens a window under `xvfb` (this job is written in batch 3; until it exists, "it runs" is unverified).

**Files it owns, exclusively:**

| File | Change |
|---|---|
| `apps/desktop/src-tauri/Cargo.toml` | Add `[target.'cfg(target_os = "linux")'.dependencies]` only if needed (e.g. a D-Bus or inhibitor crate for `power.rs`); keep `window-vibrancy`/`windows-sys`/`windows` under `cfg(windows)` (already, `:47-51`) |
| `apps/desktop/src-tauri/src/lib.rs` | Move the tray (`build_tray`, `build_tray_menu`, `refresh_tray_sessions`, `approval_overlay`, `set_approval_badge`'s tray half, `lib.rs:655-712`, `:3632-3690`) behind `#[cfg(windows)]` with a Linux equivalent that is a no-op plus an event, so the UI's `refreshTrayMenu` call still answers; `SettingsSheet.tsx` reads state, not the tray. Give `runtime_terminal` a Linux launcher (`lib.rs:2042-2268`): `xdg-terminal-exec`, then `$TERMINAL`, then `gnome-terminal`/`konsole`/`xterm`, running `bash -lc "<cli> login"`. Make `program_on_path` honour `$PATH` without `.exe` (`:2236`). Keep every window-placement function; they are portable maths |
| `apps/desktop/src-tauri/src/power.rs` | A Linux backend behind the existing `PowerBackend` trait (`:111-131`): try `org.freedesktop.ScreenSaver.Inhibit` on the session bus, fall back to `systemd-inhibit --what=idle --mode=block sleep infinity`. Report `false` honestly when neither answers; do not keep the `NoopPower` lie |
| `apps/desktop/src-tauri/src/pty.rs` | Shell picker for Linux (`:218`, `:247-250`): `$SHELL`, then `/bin/bash`, then `/bin/sh`; drop the PowerShell labels |
| `apps/desktop/src-tauri/tauri.conf.json` | `bundle.targets: ["deb", "appimage"]` as the base list, with NSIS kept in `bundle.windows`… **or** leave the base file to batch 3 and only add the Linux window flags here. **Ownership decision: batch 1 owns this file** and batch 3 uses `src-tauri/tauri.linux.conf.json` with `tauri build --config` (a documented Tauri merge), so the two never collide |
| `scripts/stage-daemon.mjs` | Drop `.exe` for a non-Windows host triple (`:28-36`). *Moved here from lane C* (§0.1) |
| `apps/desktop/src/desktopIntegrations.ts` | Nothing structural: `isStoreCopy()` already resolves `false` because `distribution.rs:33-36` answers `Direct`. Only the taskbar flash needs a Wayland guard |

**Explicitly not in this batch:** anything on Wayland window placement, the tray's Linux *appearance*, deep links, and the updater.

**Definition of done:** `cargo check`/`clippy` clean on Linux for `retinue-desktop`; a bundle exists; under `xvfb` the main window opens, the daemon starts, and a conversation loads (the launch check in batch 3 proves it).

---

## 4. Batch 2 — the daemon's remaining Linux gaps

**Owner:** Ada lane B. **Files:** `crates/retinue-daemon/src/{agent_install.rs, owner_computer.rs, sandbox.rs, upkeep.rs, main.rs}`. No overlap with batch 1; no `src-tauri` files.

1. **`agent_install.rs`**: add a Linux asset row per provider (Claude's bare-executable manifest already serves per-platform binaries; Codex publishes `codex-x86_64-unknown-linux-musl`; Pi ships a Linux zip; OpenCode's npm platform package is `opencode-linux-x64`). Widen `platform_supported()` (`:455-460`), make the `.exe` suffix in `ROWS` (`:134-164`) a per-platform column, and replace the refusal text at `:537-540`. Tests already run through a stub origin, so they need no network.
2. **`owner_computer.rs`**: gate the module on `cfg!(windows)` in `main.rs:157` and `:718` (`mcp.owner.` routing), so no `owner_*` tool is offered on Linux. The owner's-computer capability is Windows UI Automation all the way down (`owner_computer.rs:1-40`); do not port it.
3. **`sandbox.rs`**: on Linux, chmod the data folder `0700` (and files `0600`) instead of `icacls` (`:53-58`), and make `folder_is_owner_only` read the mode bits so the doctor row answers `ok` on Linux (`:119-126`).
4. **`upkeep.rs`**: `free_bytes` through `statvfs` (`:284-286`), so the storage card stops saying "unknown".
5. **A regression test per item**, in the existing Linux CI job (`.github/workflows/ci.yml:433-448`), which is the proof for this batch.

---

## 5. Batch 3 — staging, bundles and the Linux CI job

**Owner:** Ada lane C. **Starts after batch 1's first successful `cargo build` on a Linux runner.**

**Files:**

| File | Change |
|---|---|
| `src-tauri/tauri.linux.conf.json` (new) | The Linux overlay: `bundle.targets: ["deb", "appimage"]`, `category: "Development"`, `shortDescription`, `longDescription`, a `linux` section with `deb.depends` (`libwebkit2gtk-4.1-0`, `libgtk-3-0`, `libayatana-appindicator3-1` if the tray stays on Linux) |
| `scripts/ci-scope.mjs` + `scripts/ci-scope.test.mjs` | A new job id in the path table, so the Linux desktop build is selected by `src-tauri/**`, `apps/desktop/src/**`, `Cargo.toml`, `crates/**` |
| `.github/workflows/ci.yml` | A `linuxDesktop` job: `ubuntu-24.04`; `apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev pkg-config`; `npm ci`; `npm run build`; `npm run build:remote`; `stage-daemon`; `npx tauri build --config src-tauri/tauri.linux.conf.json --bundles deb,appimage`; then the launch check |
| The launch check | `xvfb-run` plus `GDK_BACKEND=x11`, open the built AppImage (or the unpacked binary) against a seeded database, assert the window opened and the daemon answered, and upload the log on failure. This is T3's own gate (`release-desktop.yml:735-754`) and the only automated proof that the app *starts* on Linux |
| `.github/workflows/release.yml` (new job or new workflow) | Build both arches on Ubuntu 24.04 (`x86_64` natively; `aarch64` on `ubuntu-24.04-arm`), attach `*.deb`, `*.AppImage` and their `.sig`s, plus a `latest.json` that carries the `linux-x86_64` and `linux-aarch64` platform keys |
| `scripts/make-update-manifest.mjs` | Add the Linux platform entries next to the Windows one (this file already writes `latest.json`) |
| `scripts/release-linux.sh` (new) | The Linux sibling of `release-windows.ps1`: set `TAURI_SIGNING_PRIVATE_KEY`, build, verify the `latest.json` with `scripts/update-round-trip.mjs` (already exists), copy the artefacts |

**Two things T3 does that we should copy here** (both cheap, both easy to forget):

- a **glibc floor** written into the deb, so it installs on Debian 13 / Ubuntu 24.04 and newer (`scripts/linux-after-pack.ts:25-37`). Tauri has no `afterPack` hook, so this is a small script that reads `objdump -T`/`readelf` output and rewrites `debian/control` before `dpkg-deb`, or simply states a floor in the package metadata and the release notes. **[I]** half a day; if it is fiddly, state the floor in words instead of enforcing it.
- an **AppStream metainfo file** and the licence under `/usr/share/doc/retinue/` (`build-desktop-artifact.ts:2990-2993`). Tauri's deb bundler copies extra files; **[I]** 2 hours.

**Definition of done:** the CI job is green, both formats exist for both arches, `latest.json` has Linux entries, and a deb install is honest about updating.

---

## 6. Batch 4 — the frontend batch (Director)

**Files** are in `apps/desktop/src` only. No `src-tauri` file. The work list is `02-webview-fidelity.md` §4, in that order:

1. `ui/polish.css` (global `::-webkit-scrollbar` block) and the 7 existing rules.
2. `ui/fonts.ts`, `ui/theme.css`, `ui/themes/haze.css` (Linux defaults: Inter, Geist Mono).
3. `transport/platform.ts` (an OS field, `tray: false` on Linux).
4. `ui/SettingsSheet.tsx` (labels and rows driven by the flags), plus `ui/settingsIndex.ts` copy if a label changes.
5. Copy: `ui/ConnectorsPage.tsx`, `ui/PiPage.tsx`, `ui/SecretsPage.tsx`, `ui/FirstRunOnboarding.tsx`, `ui/NewProjectDialog.tsx`, `ui/App.tsx:4138`, `ui/ProposalCard.tsx`.
6. `ui/NativeRemote.tsx` hidden on Linux.
7. `@supports` belts where `:has()` carries layout.

**Also in this batch:** preview fixtures and demo entries for the Linux states, because the demo coverage test enforces them ([V] `AGENTS.md`, "everything is demoable"). Suggested preset: `?platform=linux` that flips the capability flags and hides the Windows-only pages, so the Director can see the Linux UI in the browser preview without a Linux machine.

---

## 7. Batch 5 — release, updater and the honest limits

**Owner:** Ada, after batch 3. **Files:** `apps/desktop/src-tauri/src/updates.rs`, `apps/desktop/src/ui/*` for the update card only (coordinate with the Director), `docs/operations/release-checklist.md`, `docs/operations/updater.md`.

1. Linux update state: AppImage → normal in-app update; deb → "a new version is available" with a download link; anything else → updates off with a reason. The shape already exists for Windows channels (`updates.rs:23-46`).
2. A `package-type` marker or a `cfg!(target_os)`+bundle check, the way T3 writes and reads `package-type` (`Updater.ts` in T3: `DesktopUpdates.ts:469-478`).
3. Release checklist rows for Linux: the two arches, the launch check, the `latest.json` platform keys, the digests.
4. `docs/operations/linux.md`: install per format, the WebKitGTK minimum, the Wayland limits (honest wording), the keyring vs file secret store, where the data folder is.

---

## 8. Batch 6 — speech on Linux

**Owner:** Ada. **Files:** `crates/retinue-speech/**`, `apps/desktop/src-tauri/src/speech.rs`. Independent of batches 2-5.

1. Drop the Whistle row from the Linux catalogue (`catalog.rs:180-223`) — there is no Linux `needle` engine; keep Parakeet and Zipformer, which are sherpa models and already the default.
2. Build sherpa-onnx and cpal on Linux (`libasound2-dev`, C++ toolchain); the `native` feature is already on in `src-tauri/Cargo.toml:16`.
3. Confirm the microphones path (PipeWire/PulseAudio through ALSA) on the owner's VPS desktop.
4. If sherpa-onnx cannot build on the runner, gate `native` on Linux and ship dictation-off with an honest reason in the UI rather than a build failure. **[I]** Acceptable for a first release.

---

## 9. What only a real Linux desktop can prove

Everything below is invisible to CI. Batch 7 is the owner's pass, on the VPS desktop (Harbor, X11-shaped) and, if wanted, a Wayland session.

The last column is a label for the owner's own checklist, not a code identifier.

| # | Check | Why CI cannot do it | Checklist label |
|---|---|---|---|
| 1 | The window frame and dock icon | `StartupWMClass` and the GTK CSD only appear with a window manager | `linux: startupwmclass` |
| 2 | Companion: always on top, placement, resize handles, hotkey | Needs a compositor; Wayland is a no-op by protocol | `linux: companion x11`, `linux: companion wayland` |
| 3 | Dictation bubble transparency and position, `Ctrl+E` | Same, plus a microphone | `linux: dictation` |
| 4 | Haze looks right when the backdrop is opaque | The blur fallback is visual | `linux: haze` |
| 5 | Scrollbars and fonts across every screen | Rendering | `linux: scrollbars fonts` |
| 6 | Tray icon present/absent (GNOME vs KDE) and close behaviour | Needs a panel | `linux: tray` |
| 7 | The keyring: first-use unlock prompt, and the file fallback when no keyring runs | Needs a session keyring | `linux: secrets` |
| 8 | Notifications accepted by the desktop | Needs a notification daemon | `linux: notifications` |
| 9 | Terminal dock and provider sign-in terminal | Needs a terminal emulator | `linux: terminal` |
| 10 | Agent CLIs found after launch **from the GUI**, not a shell | The login-shell `PATH` gap (§ `01` §5) | `linux: path from gui` |
| 11 | deb installs, launches, and the desktop entry shows; AppImage needs no `libfuse2` | Package manager | `linux: deb install`, `linux: appimage` |
| 12 | An AppImage updates itself in place | Needs a published release | `linux: update` |
| 13 | Keep-awake actually holds against the session's idle timer | Needs a session | `linux: keep awake` |
| 14 | WebGL lanyard and long-conversation scrolling feel | Frame rate | `linux: perf` |

---

## 10. If the owner chooses Electron instead (option c)

Nothing in batches 2, 5 and 6 changes: the daemon work, the release/updater rules and the speech decision are shell-independent. Batch 3's packaging becomes `electron-builder` with T3's own config as the template (`scripts/build-desktop-artifact.ts:2955-3008`), and batches 1 and 4 shrink to "a new `apps/desktop-electron` main process that implements the 81 commands in `lib.rs:3863-3930`, reusing `apps/desktop/dist` and `retinued` unchanged". The Wayland limits in §9 rows 2 and 3 stay exactly where they are.
