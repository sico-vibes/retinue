/** "just now", "5 min ago", "3 h ago", or the date. */
export function usedAgo(at: string | null, now = Date.now()): string | null {
  if (!at) return null
  const time = new Date(at).getTime()
  if (Number.isNaN(time)) return null
  const minutes = Math.floor((now - time) / 60_000)
  if (minutes < 1) return 'just now'
  if (minutes < 60) return `${minutes} min ago`
  if (minutes < 24 * 60) return `${Math.floor(minutes / 60)} h ago`
  return new Date(time).toLocaleDateString()
}
