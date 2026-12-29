# Theme system

> **What this is:** the two supported app looks, their tokens, saved preferences and loading rules.
> **Status:** current; checked against the code on 22 December 2026
> **Last updated:** 2026-12-22

## Supported looks

Haze (`haze`, the default) and Stone (`stone`) are the only looks. Both support dark and light. Employee art is separate from the look, and every employee currently shows a round profile photo.

The base tokens are in `apps/desktop/src/ui/theme.css`, which Stone uses as it is. `main.tsx` statically imports Haze's layers: `ui/themes/haze.css`, `haze-zephium.css` and `haze-polish.css`. Stored and backed-up `frost`, `pop`, `dot` and `legacy` selections become `haze`. New settings writes accept only `haze` or `stone`. Installed themes (`appearance.themePack`) sit on top of a look.

## Haze: native frosted glass (27 October 2026, not verified at runtime)

On Windows, Haze blurs the desktop behind the main window when the system allows it; otherwise, and on Linux, the opaque backdrop applies. The effect chain, scope and tint are in [design-system.md](../../../design/design-system.md#haze-frosted-glass-27-october-2026).

## Attributes and settings

`appearance.style` supplies `data-style`. `appearance.theme` selects system, dark or light; `data-theme` is the resolved theme. `appearance.layout` supplies `data-layout` (`classic` or `desk`; the Desk styles are in `ui/desk/desk.css`). An inline script in `apps/desktop/index.html` applies the cached look, theme, text size and density before first paint; the daemon remains the source of truth.

## Type, colour and shape

Both looks default to the system font (`FONT_DEFAULTS` in `apps/desktop/src/ui/fonts.ts`). The bundled font catalogue remains available for explicit choices; `ui/fonts.ts` lazily loads only chosen fonts. A user accent overrides the look default through shared tokens.

Radii derive from one `--corner` token. Haze and installed themes take it from Settings > Appearance > Corners (`ui/corners.ts`). Readable foregrounds apply to every selected-row descendant, inline/fenced code, mentions and links. User-bubble links inherit the bubble's foreground.

## Overlay windows

Companion and dictation load the same bundle with a surface class. They keep `data-theme=dark` and use `data-surface-theme` for Haze's dark/light overlays. Stone keeps its existing dark overlay palette. Main-window Haze rules exclude those surfaces explicitly. Reduced motion stops optional animation.

## Verification

Run typecheck, frontend tests and both production builds. Inspect Haze and Stone in dark/light, including selected rows, settings, code, links and overlays. Wait for colour transitions to finish before sampling contrast. A Vite dev render is not proof that a production CSS chunk loads; retain the static-import build guard. See [development and testing](development-and-testing.md).
