// The ten thinking loaders (owner, 11 December 2026). Each is a small mark for one agent state,
// ported from Amicro's MIT loaders at their own sizes and timings (see LICENSE.md), then scaled to
// the 14px slot beside a status line and inside the 24px chip. Kept free of JSX so tests and the
// demo registry can list them without loading React or CSS.
export const THINKING_LOADER_IDS = ['pulse', 'wave', 'bounce', 'bars', 'lines', 'ring', 'grid', 'sweep', 'breathe', 'pulsate'] as const
export type ThinkingLoaderId = typeof THINKING_LOADER_IDS[number]

export const THINKING_LOADER_LABELS: Record<ThinkingLoaderId, string> = {
  pulse: 'Pulse dots',
  wave: 'Wave dots',
  bounce: 'Bounce dots',
  bars: 'Bar cascade',
  lines: 'Bouncing lines',
  ring: 'Dots ring',
  grid: 'Grid dots',
  sweep: 'Ring sweep',
  breathe: 'Breathe ring',
  pulsate: 'Pulsating dots',
}

export function isThinkingLoaderId(value: unknown): value is ThinkingLoaderId {
  return typeof value === 'string' && (THINKING_LOADER_IDS as readonly string[]).includes(value)
}
