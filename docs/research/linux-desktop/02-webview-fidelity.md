# Webview fidelity, and the decision the owner must make

Research questions 2 and 3 of `00-summary.md`. Date 27 November 2026. Retinue at `63b6f0df`; T3 Code at `09418562d`. Research only: nothing built, nothing run on Linux.

Marks: **[V]** verified in code or docs, with a citation; **[I]** inferred, with the reason.

---

## 1. Why T3's GUI is 1:1, in one paragraph

**[V]** T3 ships Chromium. Everything the user sees is one web client rendered by Electron 44's Chromium on Windows, macOS and Linux (`apps/desktop/package.json:25`; window load of the `t3code://` scheme at `apps/desktop/src/electron/ElectronProtocol.ts:15-28`). The window is frameless on Windows and Linux with Electron's native `titleBarOverlay` for the buttons (`apps/desktop/src/window/DesktopWindow.ts:335-357`), so the frame is the same on those two as well.

**Retinue ships two engines.** WebView2 (Chromium) on Windows; on Linux Tauri renders with **WebKitGTK** (`tauri-runtime-wry` → `wry` → `webkit2gtk-4.1`). "1:1" therefore means "two engines that agree", and they do not agree by default.

---

## 2. What Retinue's UI actually uses, and how WebKitGTK handles it

Counts are `Select-String` over `apps/desktop/src` at `63b6f0df`.

| Feature | Uses in `src` | WebKitGTK situation | Effect on Linux if unfixed | Verdict |
|---|---|---|---|---|
| `color-mix()` | 238 | Safari 16.2 → WebKitGTK 2.40 or newer [V: caniuse `css-color-mix`; Tauri 2's floor is WebKitGTK 4.1 = 2.36] | Older distros drop the declaration: a colour goes transparent or inherits | Fine on Ubuntu 24.04+ / Debian 13; **set a minimum** |
| `:has()` | 52 | Safari 15.4 → WebKitGTK 2.36+ [I] | A dropped `:has()` rule silently loses layout, e.g. `.conversation-frame:has(> .conversation-outline)` | Fine |
| `backdrop-filter` | 35 (16 with `-webkit-`) | Supported, but the expensive path; worst on a transparent window with DMABUF off | Frosted sheets blur the wrong layer or cost frames | **Degrade on purpose** |
| `scrollbar-width` | 30 | Safari 18.2 → WebKitGTK ~2.48+ [V: caniuse `scrollbar-width`] | Default scrollbars | **Fix with `::-webkit-scrollbar`** |
| `scrollbar-color` | 19 | **Never supported in WebKit** [V: caniuse `scrollbar-color`, "3.1–26.1: Not supported"] | Default light scrollbars on every dark surface | **Fix with `::-webkit-scrollbar`** |
| `@container` | 4 | Safari 16 → WebKitGTK ~2.38 [I] | Composer pills keep their labels and overflow | Fine |
| `@property` | 5 | Safari 16.4 → WebKitGTK ~2.40 [V: Safari 16.4 release notes] | The effort meter's colour transition jumps instead of animating | Minor |
| `text-wrap: pretty` | 4 | Chromium-only; WebKit has `balance` (Safari 17.5), not `pretty` [I] | Paragraph line breaks differ by a word | Cosmetic |
| WebGL (`three` 0.180, `ui/reactbits/Lanyard.tsx:8`) | 1 component | Works, but Tauri's own docs warn WebGL2 "succeeds even when the result is backed by a software rasterizer" and WebKitGTK masks the renderer string [V: `v2.tauri.app/develop/debug/linux-graphics`] | The employee badge lanyard may crawl | Accept, or drop it on Linux |
| Canvas 2D (`blob/BlobCanvas.tsx:172`, `blob/photos.ts:59`, pdf.js) | core bot art, PDF viewer | Fine | — | Fine |
| `::backdrop`, native `<dialog>`, `popover` attribute, `field-sizing`, `view-transition`, OffscreenCanvas, Web Speech | **0 uses** | — | Nothing to fix | Good: the UI was written to avoid the risky APIs |
| `-webkit-mask` / `mask-image` | 20 / 17 | Fine | — | Fine |
| `@supports` fallbacks | **1 use in the whole UI** | — | There is almost no feature-detection safety net to lean on | **Add them where it matters** |

**Two features are not CSS at all, and they are the expensive ones:**

1. **The scrollbar rule is global.** `ui/polish.css:38` is `:root * { scrollbar-width: thin; scrollbar-color: var(--scroll-thumb) transparent; }`, and only 7 places in the whole UI use `::-webkit-scrollbar`. On WebKitGTK every scroll area — the sidebar, the message list, settings, the companion — gets default scrollbars. This is the single most visible Linux-only difference in the app, and it is a one-file fix.
2. **The default font is the system font.** Haze and Stone both default `--font-ui` to nothing (`ui/fonts.ts:22-24`), and the fallback chain starts with `"Segoe UI Variable Text", "Segoe UI"` (`ui/theme.css:102`, `ui/themes/haze.css:33`). On Linux that resolves to Cantarell (GNOME) or Ubuntu, at different metrics and hinting. Every screen's line lengths and vertical rhythm shift a little. The fix is to make a bundled font (Inter is already a dependency, `ui/fonts.ts:7`) the Linux default.

### 2.1 Transparent, frameless, always-on-top windows: the real break

Retinue has two floating windows beyond the main one:

- companion: `.decorations(false).transparent(true).always_on_top(true).skip_taskbar(true).shadow(false)`, positioned and resized by the shell (`apps/desktop/src-tauri/src/lib.rs:3332-3349`)
- dictation bubble: the same set (`lib.rs:3447-3464`)

On X11 these behave as on Windows. On **Wayland** they do not, and no amount of CSS fixes it:

| Behaviour | Wayland result | Evidence |
|---|---|---|
| Always on top | No-op: "Wayland doesn't have an api for setting alwaysOnTop" | [V] tauri#3117, closed as upstream, https://github.com/tauri-apps/tauri/issues/3117 |
| Absolute window position | No global coordinate system; `set_position` no-ops | [V] tauri#14913 (position and always-on-top silently fail on the Wayland backend), https://github.com/tauri-apps/tauri/issues/14913 ; [V] tao docs, "Linux(Wayland): Has no effect, since Wayland doesn't support a global coordinate system" |
| Global shortcut (Ctrl+Alt+B companion, Ctrl+E dictation) | Disabled on Wayland by design: the global shortcut manager is X11-specific | [V] tao commit `27ab6f4` "fix(linux/globalShortcut): disable on wayland"; tauri#3578 |
| Transparency with the NVIDIA workaround | `WEBKIT_DISABLE_DMABUF_RENDERER=1` makes transparency fail completely: "Rounded corners become solid black squares" | [V] tauri#14924, https://github.com/tauri-apps/tauri/issues/14924 |
| Transparent window repaint | With WebKitGTK 2.54, disabling the DMABUF renderer on a transparent window repaints only damaged regions | [V] CapSoftware/Cap#2624, https://github.com/CapSoftware/Cap/issues/2624 |

**This is the fact that decides the whole comparison:** the companion and the dictation island cannot be "1:1 on Windows and Linux" on a Wayland session with *either* Tauri or Electron, because Wayland has no always-on-top and no absolute placement. Electron says so in its own API docs: `alwaysOnTop` — "Not supported on Wayland (Linux)" ([V] https://electronjs.org/docs/latest/api/structures/base-window-options ; electron#50403).

T3 does not have this problem because **T3 has no floating windows**: one main window, and its SnapShot capture is a separate feature that opts into whatever the desktop allows.

So the honest target is:

- **Main window: 1:1 achievable** on both X11 and Wayland, with the CSS and font work above.
- **Companion and dictation: 1:1 on an X11 session (including XWayland); on native Wayland, partial** — the window opens, but cannot be pinned above other windows, cannot be placed where the owner last left it, and its hotkey needs a desktop-portal shortcut like T3's (`apps/desktop/src/snapShot/PortalCaptureShortcut.ts:19-24`) or does not work.

### 2.2 Haze's frosted glass

**[V]** The desktop blur behind the main window comes from Windows DWM through `window-vibrancy`: acrylic, then blur (`apps/desktop/src-tauri/src/backdrop.rs:209-222`). It is Windows-only by construction, and the code already returns `Effect::None` elsewhere (`backdrop.rs:224-227`).

**[V]** The UI is written to degrade honestly: `data-backdrop` is set only when the OS really draws a blur, and the CSS "only turns the page into a translucent tint while `data-backdrop` is set, so a refused or unavailable effect leaves the opaque Haze backdrop in place" (`apps/desktop/src/ui/windowBackdrop.ts:16-25`).

**Consequence:** Haze on Linux is the opaque Haze look, not the frosted one. That is a designed fallback, not a bug, and it is the one visual difference that no amount of CSS can close on WebKitGTK. GNOME offers no cross-app backdrop blur API; KDE does (KWin blur behind a window), and a future enhancement could apply it through a KWin script the way some apps do. **[I]** Not worth it for the first release.

One more Linux detail worth deciding now: the main window is created `"transparent": true` in `tauri.conf.json:28` because Windows draws the blur behind it. On Linux there is no blur to show, so the window should be **not transparent** there — a transparent window costs a compositing path for no benefit and is exactly the configuration the known Wayland/NVIDIA bugs hit.

### 2.3 Performance

**[V]** Tauri's own documentation calls out that a blank, flickering or crashing Linux window usually comes from the WebKitGTK DMABUF renderer and the graphics driver, with three escalating workarounds (`WEBKIT_DISABLE_DMABUF_RENDERER`, `WEBKIT_DISABLE_COMPOSITING_MODE`, `__NV_DISABLE_EXPLICIT_SYNC`) and the warning that shipping one unconditionally "disables a faster path for everyone" (`https://v2.tauri.app/develop/debug/linux-graphics`).

**[I]** Retinue's message list is not animation-heavy, but it is long and re-renders on streaming deltas; WebKitGTK's layout and paint are generally slower than Chromium's, so the delta-streaming feel will be measurably worse on the same hardware. Measure before optimising: the existing render budget (`npm run perf:render`) runs on Windows only today.

### 2.4 The window frame

**[V]** Retinue's main window uses the OS frame: `"titleBarStyle": "Visible"` (`tauri.conf.json:27`), and no custom title bar exists in the UI (no `titlebar`/`app-region` rules outside look previews). On Windows that is the Windows 11 frame. On Linux GTK draws its own client-side decorations: different buttons, different height, different shadow, and a headerbar on GNOME.

To be 1:1 there, Linux must go frameless and draw its own bar (and then handle drag, double-click maximise, and the window menu). **[I]** That is a 1-2 day job in the shell plus a header component, and it makes the Linux window *look* like Windows rather than like its own desktop — a trade the owner should make consciously. T3 made the opposite trade and looks native-ish on both by using the OS overlay buttons.

---

## 3. The three options, fairly

### (a) Keep Tauri on Linux (WebKitGTK) and close the differences

**What it is.** One codebase, one shell, two webview engines. Ship AppImage + deb.

**Fidelity to Windows.** Main window: high after the CSS/font work in §2 and §4 — the layout, the components, the bot art and the motion are all the same code. Known residue: font metrics (small), scrollbar styling (fixable), `text-wrap: pretty` (cosmetic), WebGL lanyard speed (maybe), Haze desktop blur (**not achievable**), window frame (achievable only by going frameless). Companion and dictation: full on X11; partial on Wayland by protocol, not by our code.

**Effort.** [I] 3 to 4 weeks of one backend lane plus the Director's frontend batch, to a deb + AppImage the owner can install and use daily on the VPS desktop. Much of the groundwork already exists: the crate already has non-Windows arms for the backdrop, keep-awake, pty, distribution, sandbox, free-space and secrets (`03-windows-only-inventory.md` §1).

**What of `src-tauri` must be rewritten.** Nothing wholesale. Per file: `backdrop.rs` (Linux no-op already), `power.rs` (needs a real Linux backend: D-Bus `org.freedesktop.ScreenSaver.Inhibit` or `systemd-inhibit`), `pty.rs` (the Unix shell arm exists, `pty.rs:247-250`, but the shell picker is PowerShell-first), `speech.rs` (ALSA/sherpa build), `distribution.rs` (Linux is always "direct": already `false` at `distribution.rs:34-36`), `harness_updates.rs` (fine), `clipboard.rs` (`arboard`, fine on X11/Wayland), `lib.rs` (the big one: tray, hotkeys, companion positioning, `runtime_terminal`'s `wt`/`powershell` launcher at `lib.rs:2042-2268`).

**Size.** Tauri bundles are small (a few MB plus the daemon); the AppImage adds WebKitGTK's dependency set, which the host provides.

**Update path.** `tauri-plugin-updater` produces an AppImage updater artefact only on Linux ([V] `v2.tauri.app/plugin/updater`: on Linux "Tauri will create the normal AppImage … It will be re-used by the updater"). A `.deb` install does **not** self-update; the app must say so honestly and offer the download (T3 does the same for its deb, by a different mechanism).

**Risk.** Medium and mostly *known*: the Wayland gaps are documented upstream and cannot be closed by us; the NVIDIA/DMABUF family of bugs will generate support load; WebKitGTK version differences across distros need a stated minimum.

### (b) Tauri with a Chromium webview on Linux

**What it is.** Replace the webview runtime on Linux only.

**What exists today.** **[V]** Tauri's CEF runtime is **Tauri 3.0 alpha only**: "The CEF runtime is new in the Tauri 3.0 alpha and is not available in Tauri 2.0. Its APIs may still change before the stable release." (`https://v3.tauri.app/develop/cef`). The published `tauri-runtime-cef` crate depends on `tauri ^3.0.0-alpha.6` ([V] lib.rs crate page, versions 3.0.0-alpha.4 to alpha.7, ~5,000 downloads a month). A community fork exists for published Tauri 2 crates (`SableClient/tauri-runtime-cef`) — **[I]** unverified, single maintainer, no release history to trust for a product.

**Fidelity.** Rendering becomes identical to Windows, which is exactly the T3 property.

**Effort.** Migrate the whole shell from Tauri 2 to the 3.0 alpha **and** adopt CEF: a 1 GB CEF distribution downloaded per platform at build time, C++ wrapper compilation, a `cef_entry_point` main, bundled `libcef`, and a deb/RPM with a setuid `chrome-sandbox` helper that an AppImage cannot carry (so AppImage sandboxing degrades on Ubuntu 23.10+). **[V]** all from the same page.

**What must be rewritten.** More than (a): every `tauri-plugin-*` and every `cfg` assumption, on an alpha API that "may still change". Plus a CEF security-update cadence in our own release train.

**Size.** Hundreds of megabytes larger ([V], same page).

**Update path.** Same updater, but now the bundle includes libcef; a CEF CVE is a Retinue release.

**Risk.** High, for a rendering gain only: **it does not fix the companion or the dictation island on Wayland** (§2.1), which is the larger fidelity gap. It also puts the Windows build on an alpha framework, or forces two Tauri majors in the tree.

**Verdict.** Not now. Revisit if Tauri 3 ships stable with CEF and the main window's WebKitGTK rendering is judged unacceptable after (a) is done.

### (c) An Electron shell for Linux only, same React UI, same `retinued` sidecar

**What it is.** `apps/desktop-electron`: an Electron main process that starts `retinued` as a child, serves `apps/desktop/dist` over a custom scheme, and implements the native command surface the UI expects. Exactly T3's shape.

**Fidelity.** Rendering: identical to Windows by construction. Window frame: identical if we use `titleBarOverlay` (T3 does). Companion and dictation: **same Wayland limits as Tauri** (§2.1); Electron documents `alwaysOnTop` as unsupported on Wayland.

**Effort.** **[I]** 4 to 6 weeks for the shell plus a second release pipeline, because the surface is bigger than it looks:

- **81 native commands** are registered in `invoke_handler` (`apps/desktop/src-tauri/src/lib.rs:3863-3930`), and each needs an IPC handler. Most are thin (dialogs, clipboard, window ops); a few are not: the daemon supervisor and watcher (`lib.rs:858-1160`), the companion's resize and placement maths (~600 lines, `lib.rs:2280-3330`), `runtime_terminal`'s Windows Terminal/PowerShell launcher (`lib.rs:2042-2268`), the pty service (`pty.rs`, 681 lines), on-device dictation (`speech.rs`, 911 lines; sherpa-onnx and cpal as N-API bindings), the updater (`updates.rs`, 1,161 lines), the tray and its session menu (`lib.rs:3632-3690`), single instance, global shortcuts, autostart, deep links and the authored file-picker token flow.
- A third implementation of `tauri.ts` (90 exports, 30 `invoke` calls) — architecturally supported, since the UI already goes through `transport/nativeBridge.ts` and the remote client ships refusing stubs (`apps/desktop/src/remote/remoteTauri.ts`, 112 exports).
- A second build system (electron-builder), a second release workflow, a second updater feed, and two shells to keep in step for every future window or command.

**Size.** Electron-sized: ~150 MB installed plus `retinued` **[I]**.

**Update path.** Proven (`electron-updater`: AppImage in place, deb by dpkg) — T3's path, and the code to copy.

**Risk.** Medium-high, and mostly *maintenance*: two shells forever, two feature-parity queues, and the Windows build stays on Tauri (so the new shell is Linux-only and cannot be exercised on the owner's Windows machine, where Smart App Control blocks local native builds).

### Recommendation

**Take (a). Keep Tauri on Linux, and be explicit with the owner about the two things that cannot be 1:1.**

Why:

1. **The expensive part of "1:1" is already shared.** The React UI, the design language, the bot art, the daemon and every RPC are one codebase today. The Linux work is CSS, one font default, platform flags and a handful of shell functions — not a second app.
2. **Chromium does not buy the thing that is actually broken.** The companion and the dictation bubble cannot be pinned or placed on Wayland with Electron either. Paying 4-6 weeks for a second shell would leave that gap exactly where it is, and add a permanent second window/command surface.
3. **The owner's own environment is the one that works.** The VPS desktop in Harbor is driven through `/exec` with `xdotool`, and a Linux desktop there is an X11-shaped session; the companion behaves fully on X11. The main window is 1:1 on both sessions once the CSS work lands.
4. **(b) is not a Tauri 2 option at all**, and (c) can still be started later from a clean place: the transport seam already exists, and T3's own repository is the working reference for it.

**What we should tell the owner honestly, in this order:** the main window will look the same; Haze will be opaque rather than frosted; the floating companion will be fully itself on X11 sessions and a normal window (or pinned by the window manager) on Wayland; the app's default font will be Inter rather than Segoe UI.

If the owner says "no, the frosted glass and the floating blob matter more than the maintenance cost", the answer changes to **(c)**, and the plan in `04-plan.md` batch 6 records which parts of it carry over.

---

## 4. The concrete "close the gap" list (for option (a))

Ordered by visible payoff per hour.

1. `ui/polish.css:38` plus the 7 `::-webkit-scrollbar` rules → one global `::-webkit-scrollbar` block using the same variables, so every Linux scrollbar is thin and themed. **[I]** ~1 hour.
2. Linux default UI and mono fonts: point `--font-ui`/`--font-mono` at bundled Inter/Geist Mono when the platform is Linux (`ui/fonts.ts:22-24`, `ui/theme.css:102`, `ui/themes/haze.css:33`). ~2 hours including the test.
3. `transparent: false` on the main window on Linux, and keep `data-backdrop` unset, so Haze paints its opaque backdrop (already handled by `ui/windowBackdrop.ts:16-25`). ~1 hour.
4. Platform capability flags: `platform.tray = false` on Linux and rename the two Settings rows ("Start with Windows" → "Start at sign-in", hide "Close to tray" or make it "Keep running in the background"); `SettingsSheet.tsx:625-630` already gates on the flags, so this is a data change plus copy. ~half a day with tests and the preview fixtures (`AGENTS.md`, "everything is demoable").
5. Copy: "Windows Credential Manager" → "the system keychain" where the daemon's own `console.status` reports `secret-service` (`ui/ConnectorsPage.tsx:63-65`, `ui/PiPage.tsx:2,56`, `ui/SecretsPage.tsx:1`); "Not found on this Windows device" → "Not found on this device" (`ui/FirstRunOnboarding.tsx:150`); "Windows reserves that name" (`ui/NewProjectDialog.tsx:28`) and "Windows did not report a file path" (`ui/App.tsx:4138`) become platform words. ~1 day.
6. Save-file dialogs and path display: `Windows Firewall` copy in `ui/NativeRemote.tsx:134-181` is Windows-only Remote; hide that page on Linux for the first release. ~2 hours.
7. Feature-detection belts: wrap the two or three places that genuinely need `:has()` for layout in `@supports selector(:has(*))` and give them a fallback, so a pre-2.36 WebKitGTK still lays out. ~half a day.
8. `text-wrap: pretty` → keep, it degrades to normal wrapping. No work.
9. Window frame decision (§2.4): frameless plus drawn bar, or accept the GTK frame. Owner's call; 1-2 days if framed.

Everything above is the Director's batch, except (3) which is one line in `tauri.conf.json` per platform and belongs with the shell work.
