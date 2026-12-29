# Looks and appearance

> **What this is:** the two looks, the two window layouts, and how themes, fonts, accent and text size work.
> **Status:** current; checked against the code on 22 December 2026, after Frost and the retired robot arts were removed. Not verified in a native window.
> **Last updated:** 2026-12-22

## Before you start

Open **Settings › Appearance**. The page is ordered Colour, Look, Themes, Text and spacing, More. Stone also has an Employee list group. Retinue saves your choice on this device and applies it straight away.

A **look** styles the app. Each employee's face is a round profile photo, or a blank silhouette until one is chosen.

## The two looks

Frost, Pop, Dot and Legacy are retired. If you had one of them selected, Retinue now shows Haze.

### Haze

The default. On Windows it asks the system to blur the desktop behind the main window; without that effect, and on Linux, the background stays a soft opaque tint. The interface font is the system font unless you choose another.

### Stone

The quiet, monochrome alternative. Panels are opaque and the chrome is black, grey and white; colour is reserved for status that needs attention. It uses the base styles in `apps/desktop/src/ui/theme.css`, and its companion keeps a fixed dark palette.

## Window layout: Classic or Desk

**Look > Window layout** chooses how the main window is arranged, in either look.

- **Classic** (default): employees and conversations in two columns.
- **Desk:** one column, with people on top as portraits and one list of conversations in order of attention. A bar above the composer shows what is running and holds any request that waits for you. The column folds to a strip of portraits. The Professional interface keeps its own layout.

## Themes and Haze options

**Themes** installs a theme on top of your look: colours, corners, fonts and motion. Turning it off gives back what you had.

**Onyx** is the first theme that changes how the window is built. The conversation and the details panel lie as two raised sheets on a near-black (or pale) ground. The details panel opens with the employee's ID card: their picture and role, whether they need you, what they run on, what they may do and which project they are in. Below it, seven bars show how long they worked on each of the last seven days; point at a bar for the time, the number of runs and any that failed. The Professional interface keeps its own heading instead of the card.

**Portrait** puts the person first. The details panel opens with a large portrait of the employee you are talking to, with a ring in amber when they need you and in green while they work. Under it, **New chat** starts another conversation with them, **Give a task** opens Tasks with a new task already set to them, and **Edit** opens their page. The same facts and seven-day bars follow. The window takes its colour from the background of their photo, or from their chosen colour if they have no photo, so it changes as you move between people. Pages about the whole team, such as Tasks and Usage, stay neutral. An accent you choose yourself always wins. The Professional interface keeps its own heading here too.

In Haze, **More** also holds Corners, the Haze background (opacity, strength, shade and colour) and Chat background.

## Colour: theme and accent

**Dark or light** is System, Dark or Light. System follows the operating system.

**Accent** is an optional colour, entered as a hex value such as `#e17a56`. It replaces the look's default accent for primary buttons, selection and focus. Retinue chooses black or white text on the accent so the label stays readable. In Haze it also colours the background. Leave it unset to use the look's own accent.

## Text: fonts, size and density

There are 24 bundled fonts in four categories:

| Category | Fonts |
| --- | --- |
| Sans | Inter, Geist, DM Sans, Manrope, Plus Jakarta Sans, IBM Plex Sans, Figtree, Sora |
| Friendly / display | Outfit, Nunito, Space Grotesk, Bricolage Grotesque |
| Mono | JetBrains Mono, Geist Mono, Fira Code, IBM Plex Mono, DM Mono, Space Mono |
| Pixel | Doto, Silkscreen, Pixelify Sans, VT323, Press Start 2P, Jersey 10 |

Both looks default to the system font. **Default for this look** returns to it. There is also a heading font and a code font.

A font is loaded only when you choose it, so it does not slow down the rest of the app. A pixel font is allowed as the interface font; the smallest text stays readable at 11 px. **Text size** has four steps (Small, Default, Large, Larger) and **Density** three (Compact, Default, Roomy); both change spacing and type size, not the window zoom.

## Choosing a look

Settings shows each look as a material swatch with its name. First-run setup shows a small live window for each.

## Check the result

- The whole window changes at once, including menus and dialogs; no area keeps the previous look.
- In Haze, changing the background opacity changes how much shows through behind the window.
- A chosen font appears in headings and body text, and the code font appears in code blocks and diffs.
- The companion follows the resolved theme in Haze. Stone keeps its dark companion in both themes.

## If something fails

**Text is clipped after choosing a pixel font.** Retinue keeps an 11 px floor, but some pixel faces are wider. Choose a smaller text size or a different font; this is a property of the font, not a layout fault.

**The companion did not follow the theme.** The dictation window takes its theme only when it is created; close and reopen it. The companion follows a theme change immediately.

**A look looks wrong after an update.** Use **Default for this look** for fonts, then reselect the look. If the problem remains, export diagnostics and name the look and theme in the report.

How it works: [theme system](../reference/theme-system.md).
