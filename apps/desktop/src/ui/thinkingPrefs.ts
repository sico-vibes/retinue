// Thinking loaders under an installed theme (owner, 11 December 2026): Follows the agent, Random each
// prompt or Off. The setting is `appearance.thinkingLoaders`; localStorage paints the first frame
// right and the daemon is the source. Off keeps the plain status mark and runs no new loader.
import { useSyncExternalStore } from 'react'
import { rpc } from '../tauri'

export const THINKING_MODES = ['follow', 'random', 'off'] as const
export type ThinkingLoaderMode = typeof THINKING_MODES[number]
const KEY = 'retinue.thinkingLoaders'
const listeners = new Set<() => void>()

export function isThinkingLoaderMode(value: unknown): value is ThinkingLoaderMode {
  return typeof value === 'string' && (THINKING_MODES as readonly string[]).includes(value)
}

function readCache(): ThinkingLoaderMode {
  try { const value = localStorage.getItem(KEY); return isThinkingLoaderMode(value) ? value : 'follow' } catch { return 'follow' }
}
let current: ThinkingLoaderMode = readCache()

function set(value: ThinkingLoaderMode, persist: boolean) {
  current = value
  try { localStorage.setItem(KEY, value) } catch { /* the daemon keeps it */ }
  for (const listener of listeners) listener()
  if (persist) void rpc('settings.set', { key: 'appearance.thinkingLoaders', value }).catch(() => undefined)
}

export function setThinkingLoaders(value: ThinkingLoaderMode) { if (isThinkingLoaderMode(value)) set(value, true) }
export function hydrateThinkingLoaders(value: unknown) { if (isThinkingLoaderMode(value) && value !== current) set(value, false) }

export function useThinkingLoaders(): ThinkingLoaderMode {
  return useSyncExternalStore((listener) => { listeners.add(listener); return () => { listeners.delete(listener) } }, () => current, () => 'follow' as ThinkingLoaderMode)
}
