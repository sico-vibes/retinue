// How far the owner has read each group, kept on this computer so a restart does not lose it (23 December 2026).
const KEY = 'retinue.groups.read'
type ReadAt = Record<string, string>

export function readMarkers(): ReadAt {
  try {
    const stored: unknown = JSON.parse(localStorage.getItem(KEY) ?? '{}')
    return stored && typeof stored === 'object' ? Object.fromEntries(Object.entries(stored).filter((entry): entry is [string, string] => typeof entry[1] === 'string')) : {}
  } catch { return {} }
}

/** Moves one group's marker forward, never back. */
export function markRead(groupId: string, at: string) {
  const markers = readMarkers()
  if ((markers[groupId] ?? '') >= at) return
  try { localStorage.setItem(KEY, JSON.stringify({ ...markers, [groupId]: at })) } catch { /* It lasts until the window closes. */ }
}
