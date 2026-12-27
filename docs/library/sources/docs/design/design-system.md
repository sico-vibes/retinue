# Retinue Design System

> **What this is:** The visual design rules for Retinue: the scene, tokens, layout, controls, companion, and the FIX39 and FIX40 rules that still apply. Read it before changing the UI.
> **Status:** current
> **Last updated:** 2026-12-22

**Components:** which part to use and when is in [components.md](components.md).

## Scene and Register

Product UI for a developer moving between coding-agent sessions on a desktop. It should feel like a simple chat app: calm, monochrome chrome, very little repeated information. Profile photos supply the warmth; everything else stays quiet.

## Rules

- **Say each thing once.** An employee's name, state and model appear in one place per screen. The sidebar row shows the face and one line (what it is doing now, else its latest conversation). The header shows the name and the conversation. The details panel shows the full facts.
- **Faces are still photos.** Every employee is a round profile photo, or a blank silhouette until one is chosen (`BlobCanvas` in `apps/desktop/src/blob/BlobCanvas.tsx`).
- **Monochrome chrome.** Black, greys and white. Primary actions are white with black text; toggles are white when on. Color is reserved for employee colors and for status that needs attention (amber for working or approval, red for failure, green only for added lines). *FIX40: this is the Stone rule. Haze has its own colours; see [FIX40 looks and employee art](#fix40-looks-and-bot-art-19-october-2026).*
- **Status dots only when something is happening.** Idle and finished conversations have no dot.

## Tokens

All colors, type sizes and radii live in `apps/desktop/src/ui/theme.css`. Component stylesheets use only these tokens. *FIX40: Stone uses these tokens; Haze overrides them in its files under `apps/desktop/src/ui/themes/`.*

- Surfaces: app `#0e0e0e`, sidebar and panels `#151515`, raised cards `#1d1d1d`, menus `#202020`, selection `#262626` / `#303030`.
- Text: primary `#f4f4f4`, secondary `#a6a6a6`, tertiary `#959595`.
- Type scale: 11, 12, 13, 14, 15, 16, 20, 26 px. Body and row labels 13 to 14 px at weight 400 to 500; headings 600. No other weights. *Update 22 October 2026: the Pop and Dot faces were retired with those looks.*
- Radii: derived from one `--corner` token (14 px by default): about 8 (controls and pill), 12 (cards) and 14 (panels). In Haze and installed themes, Settings > Appearance > Corners changes it (`ui/corners.ts`).

## Layout

- Two window layouts. **Classic** (default) has the sidebar and a conversations column. **Desk** has one column with people on top as portraits and one list of conversations in order of attention, plus a Now bar above the composer for progress, requests and Stop (`ui/desk/`). The Professional interface does not use Desk.
- Sidebar (280 px): logo and New button, search, employee rows, profile button at the bottom.
- Employee row: avatar, name and time on the first line, one subtitle line and the expand chevron on the second. An expanded employee keeps one continuous highlight; its projects and conversations hang off a guide line under the avatar.
- Header: employee name (opens the editor) and a conversation dropdown on the left; model, approval mode (only when not Ask), new conversation, details toggle and more on the right.
- Details panel (320 px): a stack of collapsible cards (Changes, Context, Workspace and others, `ui/SessionRail.tsx`). It hides on the employee editor and Analytics.
- Settings: tabs in five groups (App, Work, Connections, Privacy & security, System), page title, grey group labels over rounded cards of rows. Accounts and providers are part of Coding agents. The tab list is `NAV` in `apps/desktop/src/ui/SettingsSheet.tsx`.
- Tasks: a Tasks button in the sidebar header opens the task board (Board and Timeline views). The board's design follows the rules above; see [docs/library/content/guides/tasks.md](../library/content/guides/tasks.md).
- Profile: initials and name; its menu holds name editing, Settings, Usage, Schedules and Quit, among others (`ui/ProfileMenu.tsx`). First run asks for a name without blocking the app.

## Controls

- Dropdowns use `Select` (`ui/Select.tsx`), never the native select: its popup cannot be styled on Windows.
- Menus share `.menu-surface` and `.menu-item`.
- Buttons: `.primary-button`, `.secondary-button`, `.ghost-button`, `.icon-button`; add `.small` in dense rows.

## Companion

Rounded rectangular bill whose corners follow the `--corner` token, an opaque surface and a clear drag affordance, inside a transparent native window. The outer shell must not use a pill radius.

Appearance may use system, dark or light surfaces. Light surfaces use the same semantic tokens with dark text. Type scale tokens may scale proportionally from a 13 px through 16 px body size.

For Stone, the companion keeps its fixed dark token palette (`:root.companion-surface` in `apps/desktop/src/ui/theme.css`) over transparency when the main window uses the light theme. Haze follows the user's resolved theme in the companion (`apps/desktop/src/ui/themes/haze.css`).

## FIX39 visual rules (18 October 2026)

These rules came from the owner's review and the audits (item numbers refer to [docs/history/fix-39/feedback.md](../history/fix-39/feedback.md)). Both looks and both themes follow them. *FIX40: "both looks" now means both supported looks.*

- **The CEO's badge (item 8).** A filled star in a small square before the CEO's name (`ui/TeamSidebar.tsx`). Do not use `Sparkles`, `Sparkle`, `Wand2`, `WandSparkles`, ✦, ✧ or ✨ for it.
- **Model line under an employee's name (item 12).** With the "Model and effort under the name" experiment on, the sidebar's second line shows the model and effort, for example "Sonnet 5.5 · High", or "Default model" when none is set. While an employee is working or waiting, the status takes that line. System notices are never the preview (item 15).
- **Lock badge (item 13).** A locked employee shows a circle with a lock on its avatar. Its editor opens read-only behind a banner, its controls are disabled, and its composer model, effort and permission controls show "This bot is locked. Unlock it to change its settings."
- **Working employees panel.** A collapsible section in the session rail. Each row shows the employee's face, name, the task's short title, its status (working, starting, waiting, waiting for approval, limited, done, failed, cancelled) and the elapsed time. Finished tasks collapse into "N finished", using the same chevron and type as Working employees. Status and elapsed time share the bot-name line, with the task title on a second line. It uses the same tokens in both looks and both themes. *FIX40: each look restyles it through its own tokens.*
- **Update badge (item 5 and the Director's browser check).** The badge never covers the conversation title. Below a window width of 1180 px it shows an icon with a short label ("Restart"), or the ring with the percentage while downloading; at 1180 px and wider it shows the full label. The title truncates first. The banner's View and Later buttons use `.primary-button.small` and `.ghost-button.small`.
- **Settings groups (item 9).** Each group after the first is separated from the one before by a divider, in both looks.

## FIX40 looks and employee art (19 October 2026)

The employee arts from this wave no longer show: every employee is a round profile photo.

Rules from the owner's FIX40 request, updated by the screenshot review of 20 October 2026. The record of the wave is [docs/history/fix-40/report.md](../history/fix-40/report.md). Where this section and an earlier rule differ, this section wins; the earlier rules carry a short note that points here.

### Looks and families

- Two looks only (owner, 27 October 2026): **Haze** (stored id `haze`, the primary look and the default for new installs) and **Stone** (stored id `stone`). Frost (`frost`) is retired with its wallpaper and glass settings, as Pop, Dot and Legacy were on 20 October 2026. Saved, cached and backed-up retired choices migrate to Haze (`AGENTS.md`, 27 October amendment).
- Settings shows one swatch per look with its name; first-run setup shows a small live window for each (`ui/LookPicker.tsx`).
- Stone selections are retained. Retired selections migrate to Haze without changing employee records or conversations.
- The retired `data-retinue="on"` marker is cleared. Legacy theme CSS and automatic pixel-font loading are removed.
- Stone uses the base tokens in `ui/theme.css`; Haze adds its own tokens and surfaces on top. `ui/themes/frost.css`, the wallpapers and the glass levels were deleted with Frost.

### Fonts

- 24 bundled fonts in four categories: sans, friendly and display, mono, and pixel. Latin subsets only, from `@fontsource` packages.
- A font loads only when it is chosen, or when the font list is on screen. Fonts never enter the main bundle for an unchosen font.
- Both looks default to the system font. The "Default for this look" option always returns to these.
- A pixel font may be the interface font. The smallest rendered size stays at 11 px.

### Settings > Appearance

- Order of sections: Colour (dark or light, accent), Look (look, window layout, interface), Themes, Text and spacing, Employee list (Stone only), More.

### Companion and dictation windows (FIX41)

These rules extend the looks above to the companion and dictation windows. The record is [docs/history/fix-41/companion-looks-report.md](../history/fix-41/companion-looks-report.md).

- Each look styles the overlay windows through its own layer.
- Haze follows the resolved theme there, light or dark, through `data-surface-theme` (`apps/desktop/src/ui/themes/haze.css`).
- Stone keeps the fixed dark palette in the overlay windows.
- No size, layout or animation changes in the overlay windows.

### Haze: frosted glass (27 October 2026)

Owner: Haze should be frosted glass, so the real desktop behind the window is actually blurred, not just shown through a transparent background. CSS `backdrop-filter` cannot blur the desktop (WebView2 composes only its own page), so Windows draws the blur and the page is a translucent tint over it.

- **Effect and fallback chain:** Windows 11 build 22523+ system acrylic (`DWMSBT_TRANSIENTWINDOW`); Windows 10 1809+ and older Windows 11 composition acrylic with a neutral tint; then plain blur; then none (the effect is Windows only; on Linux the fallback below applies). When none applies, Windows' transparency effects are off, the app runs in the browser preview, or the shell refuses, the opaque 80% backdrop below is used unchanged.
- **Scope:** the main window while the look is Haze. Switching to Stone removes the effect and restores the window theme; the companion and dictation windows never get it. Dark or light follows the app's resolved theme at runtime.
- **Tint, not cover:** with the blur drawn (`<html data-backdrop>` set by `ui/windowBackdrop.ts`), `.haze-backdrop` is a thin neutral veil (34% of the base colour) plus the large blended blobs at `opacity: .85` over the blur. Never an opaque layer, never a screenshot or imitation blur. The old 80% is a rough overall-density goal (system acrylic plus tint). Starting values, not measured or seen: tune by eye.
- **Not yet verified at runtime** (owner rule: no screenshots or tests in this pass). Code: `apps/desktop/src-tauri/src/backdrop.rs`, `apps/desktop/src/ui/windowBackdrop.ts`, `apps/desktop/src/ui/themes/haze.css`.

### Haze: backdrop opacity (26 October 2026; the fallback when no native blur is drawn)

Owner: first "90% transparent and gradient blobs more blended in and bigger", then corrected on 26 October 2026: the background is **about 80% opaque (20% transparent)**, with the larger blended blobs kept in dark and light. Applies to the background only.

- The main window stays natively transparent (`transparent: true` in `apps/desktop/src-tauri/tauri.conf.json`) so about 20% of the desktop shows through. Creation-time property: needs a rebuild and restart.
- `apps/desktop/src/ui/themes/haze.css`: the non-interactive `.haze-backdrop` paints an opaque composition (neutral dark or light `--haze-base` under four broad overlapping radial blobs with a four-stop falloff) and carries `opacity: .8` on that element only. html, body, the shell and the panes stay transparent; sidebar tint 8%.
- Text, controls, menus, dialogs, the settings sheet and the composer keep their own surfaces. No opacity on containers that hold content.
- Stone keeps an opaque surface, so it looks as before. Companion and dictation windows are unchanged.

### Rich content, terminal and review cards (T3 wave, 26 October 2026)

Interactive tables and charts, local media previews, the terminal dock, Needs you, the Workspace and Changes by turn rail cards, assignment Stop and Stop and send instead follow the same flat, hairline, token-only rules as every other surface. The detailed rules are in `.claude/skills/retinue-development/references/design-language.md` ("Rich blocks, media, terminal and review cards").
