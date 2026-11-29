# Old design studies, kept as reference

These pages are earlier design directions for Retinue. They are not part of the app and are not in the production build. They are kept so later design work can look back at what was tried.

| Page (dev server) | Source | What it is |
|---|---|---|
| `/reference/preview1.html`, `preview2.html`, `preview3.html` | `src/preview/reference/mini/` | "Retinue Mini", one compact skin in three variants (Haze, Vision, Aurora), picked by `body[data-variant]` |
| `/reference/redesign-preview.html` | `src/preview/reference/redesignPreview.tsx`, `redesign.css`, `paintedBots.tsx` | Three candidate directions for the primary look, from fixtures |

Run them with the desktop dev server (`npm run dev` in `apps/desktop`) and open the page path. They import nothing from the app's state and are not kept in step with it. Don't copy code from them into the app without checking it against `docs/design/design-system.md`.

The page that previews the live components (`/polish-preview.html`) is not a study and stays in `apps/desktop/`.
