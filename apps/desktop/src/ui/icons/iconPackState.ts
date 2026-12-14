import { useSyncExternalStore } from 'react'
import { ICON_PACK_KEY, isIconColor, isIconPack, type IconColor, type IconPack, type IconPackKey } from './iconPackIds'

const CACHE_KEY = 'retinue.iconPacks'
const defaults = { content: 'lucide', nav: '', color: 'accent' } as const
type Preferences = { content: IconPack; nav: IconPack | ''; color: IconColor }

function readCache(): Preferences {
  try {
    const saved = JSON.parse(localStorage.getItem(CACHE_KEY) ?? '{}')
    return { content: isIconPack(saved.content) ? saved.content : 'lucide', nav: isIconPack(saved.nav) ? saved.nav : '', color: isIconColor(saved.color) ? saved.color : 'accent' }
  } catch { return defaults }
}

let preferences = readCache()
const listeners = new Set<() => void>()

export function subscribeIconPreferences(listener: () => void) {
  listeners.add(listener)
  return () => { listeners.delete(listener) }
}

export function hydrateIconPack(key: IconPackKey, value: unknown) {
  const next: Preferences = key === ICON_PACK_KEY
    ? { ...preferences, content: isIconPack(value) ? value : 'lucide' }
    : { ...preferences, nav: isIconPack(value) ? value : '' }
  commit(next)
}

/** The Kubai colour setting (`appearance.iconColor`). */
export function hydrateIconColor(value: unknown) {
  commit({ ...preferences, color: isIconColor(value) ? value : 'accent' })
}

function commit(next: Preferences) {
  if (next.content === preferences.content && next.nav === preferences.nav && next.color === preferences.color) return
  preferences = next
  try { localStorage.setItem(CACHE_KEY, JSON.stringify(next)) } catch { /* The daemon keeps the setting. */ }
  for (const listener of listeners) listener()
}

export function currentIconPreferences() { return preferences }
export function useIconPreferences() {
  return useSyncExternalStore(subscribeIconPreferences, currentIconPreferences, () => defaults)
}
