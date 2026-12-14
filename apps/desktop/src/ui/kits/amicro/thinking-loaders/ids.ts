// The fourteen thinking loaders (owner, 14 December 2026: "these loaders that you selected are pretty bad", then a list
// of picks from amicro.dev/loaders). Thirteen are ported from Amicro's MIT loaders at their own sizes and timings (see
// LICENSE.md); Popping Dots is not on the site, so it is Retinue's own. Each is scaled to its slot as one piece. Kept free
// of JSX so tests and the demo registry can list them without loading React or CSS.
export const THINKING_LOADER_IDS = ['liquid', 'popping', 'grid', 'triple', 'morph-ring', 'diamond-grid', 'bouncing-square', 'floating-diamonds', 'flip-square', 'morphing-shape', 'spinning-squares', 'square-grid', 'diamond-spin', 'shape-shift'] as const
export type ThinkingLoaderId = typeof THINKING_LOADER_IDS[number]

export const THINKING_LOADER_LABELS: Record<ThinkingLoaderId, string> = {
  liquid: 'Liquid dots',
  popping: 'Popping dots',
  grid: 'Grid dots',
  triple: 'Triple dots',
  'morph-ring': 'Morph ring',
  'diamond-grid': 'Diamond grid',
  'bouncing-square': 'Bouncing square',
  'floating-diamonds': 'Floating diamonds',
  'flip-square': 'Flip square',
  'morphing-shape': 'Morphing shape',
  'spinning-squares': 'Spinning squares',
  'square-grid': 'Square grid',
  'diamond-spin': 'Diamond spin',
  'shape-shift': 'Shape shift',
}

/** How many pieces each mark draws. */
export const THINKING_LOADER_PIECES: Record<ThinkingLoaderId, number> = {
  liquid: 3, popping: 3, grid: 9, triple: 3, 'morph-ring': 4, 'diamond-grid': 4, 'bouncing-square': 2, 'floating-diamonds': 3,
  'flip-square': 1, 'morphing-shape': 2, 'spinning-squares': 2, 'square-grid': 4, 'diamond-spin': 1, 'shape-shift': 8,
}

export function isThinkingLoaderId(value: unknown): value is ThinkingLoaderId {
  return typeof value === 'string' && (THINKING_LOADER_IDS as readonly string[]).includes(value)
}
