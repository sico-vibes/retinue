# Amicro loaders

The ten marks under `thinking-loaders/` are adapted from Amicro (amicro.dev), Syed Subhan Uddin's
open-source React micro-interaction registry, read on 11 December 2026:

- `https://github.com/Subhan-code/Amicro--Micro-transitions-` (`registry/ui/loading/*.tsx`)
- `https://amicro.dev/loaders`

Licence: **MIT** (below). MIT permits use, copy, modification and redistribution, including in a
public repository, provided the copyright notice and this permission notice travel with the copies.
Amicro ships React components that depend on `framer-motion` and Tailwind. Retinue does not take
that runtime: each pick was re-drawn as plain CSS on the Retinue tokens (`currentColor`), at our own
sizes (a 14px slot for a 24px chip), with a reduced-motion still pose. No Amicro artwork, fonts or
images are copied; the motion patterns are.

Picks: Pulse Dots, Wave Dots, Bounce Dots, Bar Cascade, Bouncing Lines, Dots Ring, Grid Dots, Ring
Sweep, Breathe Ring, Pulsating Dots. Upstream files, in the same order: `pulse-dots.tsx`,
`wave-dots.tsx`, `bounce-dots.tsx`, `bar-cascade.tsx`, `bouncing-lines.tsx`, `dots-ring.tsx`,
`grid-dots.tsx`, `ring-sweep.tsx`, `breathe-ring.tsx`, `pulsating-dots.tsx`.

Change: the marks are Retinue's own CSS (`thinking-loaders.css`), not Amicro's components; sizes,
timing, colour and the still pose are Retinue's. The runtime dependency is removed.

```
MIT License

Copyright (c) 2026 SYED  SUBHAN UDDIN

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
