// One corner size for the whole app (owner, 29 November 2026). Every radius reads `--corner`. Stone keeps the theme's own
// value; Haze takes it from Settings > Appearance > Corners: a preset or a custom radius, applied live like the accent.
// The daemon setting `appearance.corners` is the source of truth; localStorage only paints the first frame right.
import { useSyncExternalStore } from 'react'
import { rpc } from '../tauri'

export type CornerPreset = 'round' | 'soft' | 'sharp' | 'flat'
export type Corners = CornerPreset | number

export const CORNER_PRESETS: readonly { value: CornerPreset; label: string; px: number }[] = [
  { value: 'round', label: 'Round', px: 14 },
  { value: 'soft', label: 'Soft', px: 9 },
  { value: 'sharp', label: 'Sharp', px: 5 },
  { value: 'flat', label: 'Flat', px: 2 },
]
export const CORNER_MAX = 24
const KEY = 'retinue.corners'
const listeners = new Set<() => void>()

export function isCorners(value: unknown): value is Corners {
  return CORNER_PRESETS.some((preset) => preset.value === value) || (typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= CORNER_MAX)
}

export function cornerPx(value: Corners): number {
  return typeof value === 'number' ? value : CORNER_PRESETS.find((preset) => preset.value === value)?.px ?? 14
}

function readCache(): Corners {
  try { const raw = localStorage.getItem(KEY); const value = raw === null ? null : /^\d+$/.test(raw) ? Number(raw) : raw; return isCorners(value) ? value : 'round' } catch { return 'round' }
}

let current: Corners = readCache()

/** Haze and any installed theme use the chosen size; Stone on its own keeps its theme's corner. */
export function applyCorners(root: HTMLElement = document.documentElement) {
  if (root.dataset.style === 'haze' || root.dataset.pack) root.style.setProperty('--corner', `${cornerPx(current)}px`)
  else root.style.removeProperty('--corner')
}

function set(value: Corners, persist: boolean) {
  if (!isCorners(value)) return
  current = value
  try { localStorage.setItem(KEY, String(value)) } catch { /* the daemon keeps it */ }
  applyCorners()
  for (const listener of listeners) listener()
  if (persist) void rpc('settings.set', { key: 'appearance.corners', value }).catch(() => undefined)
}

export function setCorners(value: Corners) { set(value, true) }
/** A value the daemon sent; invalid values are ignored and never written back. */
export function hydrateCorners(value: unknown) { if (isCorners(value) && value !== current) set(value, false) }
export function useCorners(): Corners {
  return useSyncExternalStore((listener) => { listeners.add(listener); return () => { listeners.delete(listener) } }, () => current, () => 'round' as Corners)
}

// The look can change at any time (Settings, the pre-paint script, a backup import): follow it.
if (typeof document !== 'undefined') {
  applyCorners()
  new MutationObserver(() => applyCorners()).observe(document.documentElement, { attributes: true, attributeFilter: ['data-style', 'data-pack'] })
}
