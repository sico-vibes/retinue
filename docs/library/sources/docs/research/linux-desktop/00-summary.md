# Retinue on Linux: summary and recommendation

Date 27 November 2026. Question from the Director, in the owner's words: "Port my application to be compatible with Linux as well, with the GUI the same as Windows 1:1, like how T3 Code does it. We won't do the app or Mac support for now. See how T3 Code does it so we can do the same."

Full reports: `01-t3-linux.md` (how T3 ships Linux), `02-webview-fidelity.md` (why its GUI is 1:1, what WebKitGTK costs, the three options), `03-windows-only-inventory.md` (every Windows-only thing, with a Linux answer), `04-plan.md` (batches, files, gates, what needs a real desktop).

Marks in those files: **[V]** verified in code or docs with a citation; **[I]** inferred.

---

## The three lines

1. **Keep Tauri on Linux** and ship AppImage plus deb for x64 and arm64: one codebase, one UI, one daemon — the cheapest path to "the same app" and the only one that does not add a second shell to maintain.
2. **"1:1" is achievable for the main window and not for the floating windows.** T3 gets pixel parity from Chromium; we can close the CSS and font gap in about four frontend days, but Haze's desktop blur and the companion's always-on-top cannot exist on native Wayland with Tauri **or** with Electron — Wayland has no such protocol, and Electron documents `alwaysOnTop` as unsupported there.
3. **Do not switch to Electron now.** It costs a second shell (81 native commands to reimplement), a second release pipeline and ~150 MB **[I]**, fixes only rendering, and leaves the biggest fidelity gap exactly where it is. Revisit only if the Windows build moves to Electron too.

---

## Why not Tauri-with-Chromium (option b)

The tempting middle path does not exist in Tauri 2. CEF is a **Tauri 3.0 alpha** runtime: "not available in Tauri 2.0", a 1 GB build download, a C++ wrapper, hundreds of megabytes of bundle, and no help with the Wayland window limits. There is a community fork for Tauri 2 crates; it is one maintainer deep and unproven.

---

## Top risks, in order

1. **The owner's expectation of "1:1" exceeds what WebKitGTK and Wayland allow.** The honest promise: the main window looks the same; Haze is opaque rather than frosted; the floating companion is fully itself on an X11 session and a plain window on Wayland; the default font is Inter rather than Segoe UI. Say this before work starts, not after.
2. **Wayland.** Always-on-top, absolute placement and global hotkeys are upstream no-ops (tauri#3117, tauri#14913, tao PR #543). Any plan that assumes them is wrong. The Linux release notes must name the session type.
3. **The NVIDIA / DMABUF window family.** Blank, flickering or transparent-asphalt windows on some drivers, with the workaround that breaks transparency. Budget support time and do not ship the workaround unconditionally.
4. **A deb cannot auto-update.** Tauri's Linux updater path is the AppImage only. Any release note that says otherwise is false.
5. **The build proof is CI only.** Smart App Control blocks local native builds on the owner's PC and there is no WSL, so an `ubuntu` job that builds the bundle and opens it under `xvfb` is the only automated evidence. Without it, every "it works on Linux" claim is unverified.
6. **Two silent leaks of Windows into Linux behaviour** found during the research, both cheap and both easy to miss: `scripts/stage-daemon.mjs` hard-codes `.exe` (no bundle at all until fixed), and the *global* scrollbar rule relies on `scrollbar-color`, which WebKit has never supported (default scrollbars on every dark surface).

---

## What the Director must decide or tell Ada now

- **Ada lane A**: take `scripts/stage-daemon.mjs` from lane C (a bundle cannot exist without it), and do not spend time on the companion under Wayland. Add the Linux `runtime_terminal` launcher and a real keep-awake backend; `power.rs` currently returns success without doing anything.
- **Ada lane B**: speech is not parity — Whistle has no Linux engine, so it moves to its own batch. In daemon terms, `agent_install` is a feature port (3-4 days), `owner_computer` should be gated off on Linux rather than ported, and `sandbox`/`free_bytes` are small real jobs, not flags.
- **Ada lane C**: the release must be honest that a deb does not self-update; add T3's `xvfb` launch check and the glibc floor; keep the `tauri.conf.json` Linux section out of the base file by using `tauri.linux.conf.json` with `--config`, so lane A and lane C never edit the same file.
- **The Director (frontend)**: the frontend batch in `02` §4 is required, not polish. Start it once lane A's window opens.
- **The owner**: one decision is genuinely his — the window frame. Either the Linux window goes frameless with a drawn title bar (looks like Windows, not like its own desktop) or it keeps the GTK frame (native, not 1:1). `02` §2.4.

---

## What this research did not do

Nothing was built or run on Linux; no `tauri build` was attempted; no repository outside the two named was read; no T3 claim was tested outside its own source and docs. Effort numbers are **[I]** estimates, not measurements.
