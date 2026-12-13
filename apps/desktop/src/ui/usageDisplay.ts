// The owner's choice between "N% left" and "N% used" on every usage meter.
// It is a display choice, kept on this computer only, and shared by every row.
import { useSyncExternalStore } from 'react'

export const USAGE_DISPLAY_KEY = 'retinue.usage.showUsed'
/** A demo can force the first render: `?usage-display=left|used` (development only). */
export const USAGE_DISPLAY_PARAM = 'usage-display'

/** The URL's forced choice, or null to use the remembered one. Development only. */
export function forcedDisplay(search: string): boolean | null {
  if (!import.meta.env.DEV) return null
  try {
    const value = new URLSearchParams(search).get(USAGE_DISPLAY_PARAM)
    return value === 'used' ? true : value === 'left' ? false : null
  } catch {
    return null
  }
}

let cached: boolean | null = forcedDisplay(typeof location !== 'undefined' ? location.search : '')
const listeners = new Set<() => void>()

function read() {
  if (cached !== null) return cached
  try {
    cached = typeof localStorage !== 'undefined' && localStorage.getItem(USAGE_DISPLAY_KEY) === '1'
  } catch {
    cached = false
  }
  return cached
}

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => { listeners.delete(listener) }
}

export function useUsageDisplay() {
  const showUsed = useSyncExternalStore(subscribe, read, () => false)
  const setShowUsed = (next: boolean) => {
    cached = next
    try { localStorage.setItem(USAGE_DISPLAY_KEY, next ? '1' : '0') } catch { /* a display choice only */ }
    for (const listener of listeners) listener()
  }
  return [showUsed, setShowUsed] as const
}
