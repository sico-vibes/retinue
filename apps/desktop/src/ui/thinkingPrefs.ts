// Thinking loaders under an installed theme (owner, 11 December 2026): Follows the agent, Random each
// prompt or Off. The setting is `appearance.thinkingLoaders`; localStorage paints the first frame
// right and the daemon is the source. Off keeps the plain status mark and runs no new loader.
import { useSyncExternalStore } from 'react'
import { rpc } from '../tauri'
import { THINKING_LOADER_IDS, isThinkingLoaderId, type ThinkingLoaderId } from './kits/amicro/thinking-loaders/ids'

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

// Which loaders "Random each prompt" picks from (owner, 13 December 2026: "choose which loaders the randomizer
// cycles through"). `appearance.thinkingLoaderPool` holds the chosen ids; an empty or unreadable value means all ten,
// and the last one in the pool can never be taken out, so the randomizer always has one to show.
const POOL_KEY = 'retinue.thinkingLoaderPool'
const poolListeners = new Set<() => void>()

export function cleanThinkingLoaderPool(value: unknown): ThinkingLoaderId[] {
  const ids = Array.isArray(value) ? THINKING_LOADER_IDS.filter((id) => value.some((entry) => entry === id && isThinkingLoaderId(entry))) : []
  return ids.length ? ids : [...THINKING_LOADER_IDS]
}

function readPool(): ThinkingLoaderId[] {
  try { return cleanThinkingLoaderPool(JSON.parse(localStorage.getItem(POOL_KEY) ?? 'null')) } catch { return [...THINKING_LOADER_IDS] }
}
let pool: ThinkingLoaderId[] = readPool()

function setPool(value: ThinkingLoaderId[], persist: boolean) {
  pool = cleanThinkingLoaderPool(value)
  try { localStorage.setItem(POOL_KEY, JSON.stringify(pool)) } catch { /* the daemon keeps it */ }
  for (const listener of poolListeners) listener()
  if (persist) void rpc('settings.set', { key: 'appearance.thinkingLoaderPool', value: pool }).catch(() => undefined)
}

export function thinkingLoaderPool(): readonly ThinkingLoaderId[] { return pool }
export function setThinkingLoaderPool(value: readonly ThinkingLoaderId[]) { setPool([...value], true) }
export function hydrateThinkingLoaderPool(value: unknown) {
  const next = cleanThinkingLoaderPool(value)
  if (next.join() !== pool.join()) setPool(next, false)
}
/** Adds or removes one loader; the last one stays. */
export function toggleThinkingLoaderInPool(id: ThinkingLoaderId) {
  const next = pool.includes(id) ? pool.filter((entry) => entry !== id) : THINKING_LOADER_IDS.filter((entry) => entry === id || pool.includes(entry))
  if (next.length) setThinkingLoaderPool(next)
}
export function useThinkingLoaderPool(): readonly ThinkingLoaderId[] {
  return useSyncExternalStore((listener) => { poolListeners.add(listener); return () => { poolListeners.delete(listener) } }, () => pool, () => pool)
}