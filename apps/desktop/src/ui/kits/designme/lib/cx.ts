// every component imports this, so the tap areas for touch screens (./hits) start with the first one
// designme's touch tap-area fitter (hits.ts) is left out: it would reach every control in Retinue.
/** Joins class names, skipping empty ones */
export const cx = (...names: Array<string | false | null | undefined | 0>) => names.filter(Boolean).join(' ');
