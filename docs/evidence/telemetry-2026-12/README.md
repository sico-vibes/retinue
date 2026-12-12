# Telemetry page, both looks (12 December 2026)

Four screenshots of Settings › Privacy & security › Telemetry, added with the owner's
conditions of 12 December 2026: the Experimental badge, the statement that telemetry is a
temporary development aid, and the rule that an update, import or backup restore cannot
turn it on.

| File | Look | Theme |
| --- | --- | --- |
| `telemetry-haze-dark.png` | Haze | dark |
| `telemetry-haze-light.png` | Haze | light |
| `telemetry-stone-dark.png` | Stone | dark |
| `telemetry-stone-light.png` | Stone | light |

Captured from the browser preview at 1440×900, device scale factor 2, from:

```
/?no-intro&clean&open=settings:Telemetry&preset=telemetry&style=<haze|stone>&theme=<dark|light>
```

`preset=telemetry` starts the page with a filled queue so the waiting events, the install
id and the Clear button are visible. **The real default is off**; a fresh install shows the
switch off and "Telemetry is off, so nothing is waiting." The same four states are demo
entries `telemetry-haze-dark`, `telemetry-haze-light`, `telemetry-stone-dark` and
`telemetry-stone-light` in `apps/desktop/src/preview/demoRegistry.ts`.

The page is in Haze and Stone with the existing `ExperimentalTag` from
`apps/desktop/src/ui/SettingsParts.tsx`, the same badge the theme packs use.
