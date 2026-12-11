# designme.dev components

`banner/`, `lib/` (cx, hooks, icons, motion) and `designme.css` are designme.dev's React components, copied from its shadcn registry (`https://designme.dev/r/shadcn/banner.json` and `core.json`) on 10 December 2026, under the MIT licence below. One change: `lib/cx.ts` no longer imports `hits.ts`, designme's touch tap-area fitter, which would reach every control in Retinue.

`decision-prompt/` and `lib/popover.tsx` were copied the same way on 10 December 2026 (`decision-prompt.json`, `core.json`). Retinue's changes to `DecisionPrompt.tsx`: an option may carry a `description` line, a question may take an answer in the person's own words (`allowOther`, an answer may be a string), and the head may hold a close button (`onDismiss`) and the card a name (`label`). Their styles are Retinue's own, in `ui/questionStepper.css`.

`step-loader/` was copied the same way on 10 December 2026 (`step-loader.json`), unchanged; Retinue widens its track and list to the chat's width in `ui/turnPlan.css`.

`status-pill/` and `thinking-states/` were copied from `https://designme.dev/r/shadcn/status-pill.json` and `https://designme.dev/r/shadcn/thinking-states.json` on 10 December 2026. The CSS is unchanged. In Status pill, only the label is a live region and the track requires explicit progress in bar mode. Thinking states adds an inline mode for the existing reasoning line. 11 December 2026: Status pill takes a `mark` (and `markKey` so a new mark crossfades) instead of its built-in glyph, and Thinking states takes `mark` (`null` draws none, because the activity row above already carries the working mark).

```
MIT License

Copyright (c) designme.dev
Copyright (c) 2026 DesignMe

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
