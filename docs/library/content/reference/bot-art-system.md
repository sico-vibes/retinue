# Employee art system

> **What this is:** how an employee's face is chosen and drawn: the `BlobCanvas` dispatch and why the art switch is unreachable in this build, the three art styles and their retired ids, the look model, the painted bodies, the moods and how to add an art.
> **Status:** current for 0.3.1 and `main` on 24 December 2026. Checked against `apps/desktop/src/blob/BlobCanvas.tsx`, `blob/art/art.ts`, `blob/look/index.ts`, `blob/look/forms.ts` and `ui/companionStatus.ts` on this date. The character sheet and the picture of it are from an earlier build.
> **Last updated:** 2026-12-24

## Purpose

Every employee face in Retinue goes through one component, `BlobCanvas`. It takes the same props everywhere: colour, size, mood, label, look, and optionally an art. The sidebar, the conversation header, the companion and the character sheet all use it.

**The current behaviour matters more than the design intent.** `BlobCanvas` returns the profile-photo mark for every employee before it reaches the art switch (`apps/desktop/src/blob/BlobCanvas.tsx:355-357`). Each employee therefore shows its chosen profile photo, or a plain silhouette in its colour until one is chosen. The comment there records the owner's decision of 9 November 2026. Because of that return, the mascot styles below are not drawn on any production surface. They still render on the character sheet (`/preview.html`), and the switch is kept for that purpose. This is recorded as a code question for the owner in `output/upgrade-2026-12-24/docs-report.md`.

Art is not chrome. A look never draws a face; it only decides defaults.

## The dispatch

`BlobCanvas` first checks the photo path, then the Haze mark, then the art switch:

```tsx
export function BlobCanvas(props: BlobCanvasProps) {
  const documentStyle = useThemeStyle()
  const style = props.style ? String(props.style) : documentStyle
  return <ProfilePhotoMark {...props} url={profilePhotoUrl(props.look)} />   // line 357: returns for every employee
  if (style === 'haze' && !props.art) return <HazeMark {...props} />           // unreachable
  switch (props.art ?? resolveArt(props.look, style)) {                         // unreachable
    case 'robot': return <BitbotCanvas {...props} />
    case 'blob': return <ClassicBlobCanvas {...props} />
    default: return <PaintedBlob {...props} />
  }
}
```

The snippet is shortened; the source is the reference. `resolveArt` (`blob/art/art.ts`) decides the art when the switch is reached: an explicit art wins, retired robot ids become `robot`, and otherwise `defaultArtForStyle` returns `blob` in both looks.

A `style` prop overrides the document look for previews. An `art` prop overrides the art for the character sheet.

## The three arts

The offered list is `BOT_ARTS` (`blob/art/art.ts:10`):

| Id | Label (`ART_LABELS`) | Renderer | Notes |
| --- | --- | --- | --- |
| `robot` | 3D robot | `BitbotCanvas`, a canvas drawing | The heavy shaded robot. Eyes change with the mood. |
| `blob` | Glossy | `ClassicBlobCanvas`, the canvas blob engine | Eight shapes (below). |
| `painted` | Hand-painted | `PaintedBlob`, inline SVG and CSS | Twelve bodies (below). |

The retired ids `robot-pop`, `robot-flat` and `robot-dot` are listed in `RETIRED_ROBOT_ARTS`. They are not offered, and a stored value of any of them resolves to `robot` (`blob/look/index.ts`, `blob/art/art.ts:110`). The 2D and Flat renderers no longer exist in the source. The Dot renderer is also gone.

The art picker has been removed from the employee editor. `ui/LookEditor.tsx` now has two sections: **Profile photo** and **Colour**. The hire wizard uses the same editor, so it offers no art choice either.

The 3D robot and the Glossy blob are drawn on a canvas (`BitbotCanvas.tsx` and `ClassicBlobCanvas` in `BlobCanvas.tsx`). The Hand-painted art is inline SVG and CSS. The per-mood details of the 3D robot's eyes were not re-checked in this pass.

## The look model

A stored look is deliberately small (`blob/look/index.ts`):

```ts
interface BlobLook {
  shape: BlobShape            // one of eight
  seed?: string | null        // fills every trait not pinned; defaults to the employee id
  traits?: TraitOverrides     // at most MAX_LOOK_TRAITS (48) pinned positions
  employee?: BotStyle              // the robot outline and colours, read only in Retinue mode
  art?: BotArt                // explicit art; omitted, the employee follows the app look
  paint?: PaintedShape        // hand-painted body; omitted, derived from the shape
}
```

- **shape** is one of eight: `circle`, `pebble`, `squircle`, `capsule`, `triangle`, `hexagon`, `cloud`, `droplet` (`blob/look/forms.ts:13`). Older names migrate: `round` and `sun` become circle, `organic` and `cat` become pebble, `boxy` becomes squircle.
- **traits** are clamped to 0 to 0.999999 on import (`blob/look/index.ts:153`).
- `normalizeLook` returns null for a malformed look. It ignores unknown fields rather than throwing.

An employee with no look uses its id as the seed, so its face is the same across sessions.

## Hand-painted bodies

There are twelve painted shapes (`PAINTED_SHAPES`, `blob/art/art.ts`):

Classic, Cube, Star, Flower, Pear, Peanut, Ghost, Bunny, Kitty, UFO, Box employee and Tile.

When `look.paint` is absent, the body follows the blob shape (`PAINT_FOR_SHAPE`):

| Blob shape | Painted body |
| --- | --- |
| Circle | Classic |
| Squircle | Cube |
| Droplet | Pear |
| Cloud | Flower |
| Pebble | Ghost |
| Capsule | Peanut |
| Triangle | Star |
| Hexagon | Tile |

Painted bodies do not move. Their eyes blink, large avatars follow the pointer through `useEyeTracking` (`blob/art/useEyeTracking.ts`), and state appears in a corner badge. Mini avatars show a plain dot. The pointer listener is added once, bounded and removed on unmount. Mini avatars add none.

## Moods

The art renderers share eight moods (`ART_MOODS`): `idle`, `thinking`, `typing`, `waiting`, `happy`, `error`, `sleeping` and `offline`. The desktop's own mood names map onto them (`ART_MOOD_FOR`):

- `working`, `file_activity`, `file_preparing` and `file_sending` become `typing`.
- `tool_activity` and `listening` become `thinking`.
- `permission` and `rate_limited` become `waiting`.
- `success`, `file_drop` and `file_ready` become `happy`.
- `file_error` and `error` become `error`.
- `online` and `idle` become `idle`.

The desktop mood comes from `ui/companionStatus.ts`. A finished turn shows happy for six seconds (`SUCCESS_HOLD_MS`), an employee reads online for two minutes after activity (`ONLINE_HOLD_MS`), then idle, and sleeps after ten minutes (`SLEEP_AFTER_MS`). Working, approval, failure and offline states do not time out.

Every mood and art can be inspected on `/preview.html`. `?art=<id>` narrows the sheet to one art, and `?theme=light` switches it to light.

## Adding an art

1. Add the id to `BotArt`, `BOT_ARTS`, `ART_LABELS` and the grouping in `blob/art/art.ts`.
2. Add the mood mapping if the art does not use the shared one.
3. Add the art to `defaultArtForStyle` only if a look should default to it.
4. Implement the renderer with the shared props. Use inline SVG and CSS keyframes unless a canvas is needed for a measured reason.
5. Stop every animation under reduced motion, and leave a still pose.
6. Add the art to the character sheet. Adding it to the editor needs a new control, because the picker no longer exists.
7. Decide first whether `BlobCanvas` should draw it on production surfaces. In this build it does not, so a new art needs the early return at line 357 removed or narrowed.
8. Add tests for the dispatch, the default per look, the mood mapping and reduced motion.

## Gotchas

- **The switch is unreachable on production surfaces.** A new art will not appear in the sidebar until line 357 is changed. Check the character sheet first.
- **Art is per employee; the look is per app.** An explicit art survives a look change.
- **`paint` is derived, not copied.** Changing the blob shape changes the painted body unless `paint` is pinned.
- **A missing look is normal.** The seed comes from the employee id, so the same employee keeps the same face.
- **Reduced motion is a requirement.** Every art needs a still pose.
- **The status badge is not a second face.** For painted bodies it is a corner badge, not a mood change of the body.
