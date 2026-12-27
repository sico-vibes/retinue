# Thinking loaders: Claude's animation, Amicro's licence, and two prototypes

Research and prototype note, 11 December 2026. Author: Grey (R2 lane, moved from Codex).

- Branch `ui/thinking-loaders`, based on `origin/ui/theme-packs` at `7590fa38`.
- Amicro read on 11 December 2026 from its public repository and registry.
- Sources are cited inline. Anything taken from a community teardown rather than Anthropic's own documentation is marked as such.

## 1. What the owner asked

1. How Claude animates its thinking indicator and changes it with what the agent is doing.
2. Read `https://amicro.dev/loaders` and decide whether its licence allows a public repository and redistribution; record it as `kits/designme/LICENSE.md` does.
3. Prototype two modes under an installed theme only: A, one loader per real turn state, crossfading; B, one of ten loaders per prompt, stable for the turn. An Appearance setting (Follows the agent / Random each prompt / Off), demo entries, and no second spinner under the activity row's mark.

## 2. How Claude animates thinking

Claude does not use one spinner. It uses a **line**: a small mark, a live word, and an elapsed count, with the mark and the word changing as the work changes. The accordion below the line holds the reasoning; it is separate from the indicator.

### 2.1 The indicator itself

Anthropic's own help centre describes the visible result: "A 'Thinking' indicator with a timer showing how long Claude has been processing" and "An expandable 'Thinking' section above Claude's response" (`https://support.claude.com/en/articles/8664678-change-the-model-effort-and-thinking-settings`).

The community teardown of the shipped macOS desktop build (`@ant/desktop v2.37337.1`, build 2026-10-13) quotes the production CSS (`https://openclaudeui.com/en/docs/v1/03`; marked there as an AST-level analysis, MIT, not Anthropic):

- The quiet mark is three 3px dots, gap 3.5px, clay `#d97757`, on a **1.9s** loop with `cubic-bezier(.4, 0, .2, 1)`, each dot delayed by `.15s`. The keyframes sink 2px, jump to -2.5px at full opacity, rest, then fade (`@keyframes timeline-quiet-dot`).
- The status line changes with a **rise and fall**, not a cut: enter `.24s cubic-bezier(.3, .7, .4, 1)` from `translateY(6px)`; exit `.18s ease-out` by `translateY(-4px)` while fading.
- The reasoning panel expands with CSS Grid `0fr` to `1fr` over `.2s cubic-bezier(.19, 1, .22, 1)`, so no height is measured in JavaScript.
- A running tool's card uses a **spinning ring** while it executes, and a warm border while it waits for approval.

The iOS build's thinking pill is reported as a 14pt asterisk-star pulsing scale 1.0 → 1.15 → 1.0 every 1200ms, in a soft pill (`https://github.com/Meliwat/awesome-ios-design-md`, `design-md/misc/claude/DESIGN.md`, a community design specification).

### 2.2 The terminal is a different animation

Claude Code's terminal has no CSS, so it cycles glyph frames `·✢✳✶✻✽✻✶✳✢` beside a word ("Percolating…") and an elapsed count, from a list of 184 words (`https://blog.alexbeals.com/posts/claude-codes-thinking-animation`, 2026-02-07). The AI CSS Animations guide adds the label behaviour that carries across surfaces: a single crossfade on a label swap, a tabular seconds counter in a reserved width, a shimmer of 1.5–2s, and a static label under reduced motion (`https://www.aicssanimations.com/guides/ai-thinking-animation-examples`, 2026-11-01).

### 2.3 What we take, and what we do not

Taken (the idea, never the artwork or the code):

- One line, one small mark, one live word, one timer.
- The mark changes with the state, and the change is a crossfade, not a cut.
- A quiet three-dot wave as the reference for "thinking": about 1.9s, an ease-in-out curve, staggered dots.
- Timer in tabular figures; the timer is not a live region.
- Reduced motion keeps the mark legible and drops the movement and the shimmer.

Not taken: the clay colour, the asterisk/star artwork, Anthropic's glyph frames, the accordion (out of scope for this lane), and any exact timing copied as-is. Our timings are Retinue's own.

## 3. Amicro's licence

**Finding: MIT. It allows a public repository and redistribution.** The repository is `https://github.com/Subhan-code/Amicro--Micro-transitions-`; `LICENSE` reads "MIT License, Copyright (c) 2026 SYED SUBHAN UDDIN". The registry is `https://amicro.dev/loaders` (also `@subhanhq/amicro` on npm, MIT).

The components ship as React source that depends on `framer-motion` and Tailwind. We did **not** take that runtime. Each pick was re-drawn as plain CSS on `currentColor`, at our own 14px size, with a reduced-motion still pose. The MIT notice and the upstream file names are recorded in `apps/desktop/src/ui/kits/amicro/thinking-loaders/LICENSE.md`, in the same form as `kits/designme/LICENSE.md`.

## 4. The ten picks

All ten fit a 14px slot (the status pill's mark slot, on the 24px chip's line), read in light and dark because they use `currentColor`, and need no third-party runtime.

| # | Loader (ours) | Amicro file | Why it fits | Agent state (mode A) |
|---|---|---|---|---|
| 1 | Pulse dots | `pulse-dots.tsx` | Three dots at 1.4s; the calmest "thinking" mark. | thinking |
| 2 | Wave dots | `wave-dots.tsx` | Five 2px dots, a low wave; reads at 14px. | web / opening a page |
| 3 | Bounce dots | `bounce-dots.tsx` | A quick hop (0.6s); energy for an edit. | edit (writing code) |
| 4 | Bar cascade | `bar-cascade.tsx` | Five thin bars; bars read as a command or a meter. | command |
| 5 | Bouncing lines | `bouncing-lines.tsx` | Three stacked lines stretching; lines read as text. | read |
| 6 | Dots ring | `dots-ring.tsx` | Eight dots round a ring, lighting in turn; scanning. | search |
| 7 | Grid dots | `grid-dots.tsx` | A 3x3 grid breathing from a corner; many steps. | tool |
| 8 | Ring sweep | `ring-sweep.tsx` | One ring, one lit arc; the calmest "still working". | working (no step yet) |
| 9 | Breathe ring | `breathe-ring.tsx` | A slow 3s swell; nothing is being computed. | waiting for you |
| 10 | Pulsating dots | `pulsating-dots.tsx` | A gentle warm-up, 1.2s. | starting |

## 5. The prototype

### 5.1 Where it draws

- **Composer status pill.** `PromptQueue.tsx` renders `StatusPill` with a `mark` (the chosen loader) and a `markKey`, so a new mark crossfades exactly as a new state does (`StatusPill` fades when its key changes).
- **Reasoning chip.** `ActivityDetails.tsx` renders the chip's text and seconds with `mark={null}`. The chip sits directly under the activity row's own working mark, so it draws **no** second spinner (the rule the owner set on 11 December 2026). `ThinkingStates` gained a `mark` prop for this: `null` draws none. (Superseded 23 December 2026: the kit was removed and the reasoning is a plain line.)
- **Gate.** Both surfaces are inside `useThemePacks().active` and `:root[data-pack]`, so Haze and Stone are unchanged.
- **Wrapper.** The loader is a `dm-retinue` designme-scope child (`data-dm`, `data-style="studio"`), inside the existing pill/chip wrappers.

### 5.2 Mode A: follows the agent

`turnIndicators.ts` reads the real daemon state: a streaming thought is `thinking`; a `waiting_permission` session is `waiting`; otherwise the running tool's `DoingKind` (`command`, `read`, `edit`, `search`, `web`, `tool`) comes from `doingNowStep`, and no step is `working`. `THINKING_LOADER_BY_ACTIVITY` maps each to one of the ten. A state change changes `markKey`, so the pill crossfades over the kit's 180ms fade.

### 5.3 Mode B: random each prompt

`thinkingLoaderForTurn(turnId)` hashes the real turn id with FNV-1a and picks `hash % 10`. It is stable for that turn across renders and resumes, and two prompts usually differ. The test asserts stability and spread.

### 5.4 The setting

`appearance.thinkingLoaders` with `follow` (default), `random`, `off`. It is saved through `settings.set`, hydrated by `App.tsx`, paints the first frame from `localStorage`, and appears in Settings → Appearance → Thinking indicator as a three-way SegmentedControl. `off` keeps the plain status mark and draws no new loader.

### 5.5 Reduced motion and tokens

`thinking-loaders.css` stops every animation under `prefers-reduced-motion: reduce` and under `:root[data-motion="reduced"]`, leaving every dot lit and the rings as full outlines. Ink is `currentColor`; the designme scope sets `--dm-fg` from the pack's `--text-1`. No pixel border radii were added (circles are `50%`), so the corner ratchet is unchanged.

### 5.6 A fix on the way

`doingNowKind`'s word-boundary regexes contained two literal backspace characters (U+0008) instead of `\b`, so a `commandExecution` tool never classified as a command. Fixed, and `doingNowLabel` now prefixes a shell call's own command ("Running npm test") as its docstring always said. This is what lets mode A see `command` from the daemon's real tool record.

## 6. Screenshots

Saved under `.claude/screens/r2/`, all under the Library theme, dark and light:

- `loader-<id>-dark.png` and `loader-<id>-light.png` for each of `pulse`, `wave`, `bounce`, `bars`, `lines`, `ring`, `grid`, `sweep`, `breathe`, `pulsate` (20 files, the status pill at the composer).
- `thinking-mode-follow-dark.png`, `thinking-mode-follow-light.png` — a running command shows the bar cascade.
- `thinking-mode-random-dark.png`, `thinking-mode-random-light.png` — the seeded pick for the scene turn.
- `thinking-mode-off-dark.png`, `thinking-mode-off-light.png` — the plain status mark, no new loader.
- `thinking-reasoning-dark.png`, `thinking-reasoning-light.png` — the reasoning chip has text and seconds but no mark, under the activity row's own mark.
- `appearance-thinking-dark.png`, `appearance-thinking-light.png` — Settings → Appearance → Thinking indicator, with Follows the agent selected.

The captures were taken against the preview on `127.0.0.1:5187` (headless Chrome at 1280x900; the Appearance page was scrolled to the setting before capture).

## 7. Demo entries

In `demoRegistry.ts`: one entry per pick (`thinking-loader-<id>`) and one per mode (`thinking-mode-follow`, `thinking-mode-random`, `thinking-mode-off`), all on `?theme-pack=library&demo-live-status&scene=working&loader=<id>` or `&thinking-mode=<mode>`. The fixture bridge reads `loader` (a forced pick) and `thinking-mode` (the setting), so each is reachable from the browser preview without a daemon.

## 8. Gates

Run on 11 December 2026 from this worktree:

- `npm run typecheck` — pass (`tsc -b`, no output).
- `vitest run src/ui/turnIndicators.test.ts src/ui/kits/amicro/thinking-loaders/ThinkingLoaders.test.tsx src/preview/demoCoverage.test.ts` — 28 tests, 3 files, pass.
- `npm run check:format` — pass (1,748 files).
- `npm run check:corners` — pass (203 legacy pixel radii, none new).
- `npm run build` in `apps/desktop` — pass; the thinking-loaders chunk is split like the other kits.
- Preview on `127.0.0.1:5187`, not 5174; the screenshots in §6 come from it.

## 9. Skill updates

Proposed (applied in this branch):

- `references/design-language.md`: a thinking mark is a 14px `currentColor` mark in the status pill; the reasoning chip draws none under the activity row's own mark; ten picks, Follows/Random/Off under an installed theme.
- `references/lessons/ui.md`: the U+0008-in-regex bug and its symptom (`commandExecution` read as `tool`), dated 2026-12-11.
- `references/codebase-map.md`: `ui/thinkingPrefs.ts`, `ui/kits/amicro/thinking-loaders/`, `appearance.thinkingLoaders`.

## 10. Open questions

- The owner has not yet chosen between mode A (Follows the agent) and mode B (Random each prompt). Both are built; the setting defaults to A.
- Claude's accordion (the expanding thought panel) was not part of this lane; the chip stays the one-line form.
- The ten marks are tuned by eye in the preview at 14px; if the owner wants any mark larger or calmer, the CSS is one file.
