/**
 * A repeating read that rests while the window is hidden (in the tray, minimised or behind another tab).
 *
 * T3 Code cut its idle load by stopping polls nobody can see (pingdotgg/t3code#49750, December 2026); this is the same rule.
 * A tick that falls while the window is hidden is skipped, and one read runs as soon as the window shows again, so what
 * the owner sees on return is fresh without the window having asked the daemon every few seconds while nobody looked.
 * Returns the cleanup for a `useEffect`.
 */
export function everyWhileVisible(read: () => void, everyMs: number, doc: Pick<Document, 'visibilityState' | 'addEventListener' | 'removeEventListener'> = document): () => void {
  let missed = false
  const hidden = () => doc.visibilityState === 'hidden'
  const timer = globalThis.setInterval(() => { if (hidden()) { missed = true; return } read() }, everyMs)
  const onVisibility = () => { if (!hidden() && missed) { missed = false; read() } }
  doc.addEventListener('visibilitychange', onVisibility)
  return () => { globalThis.clearInterval(timer); doc.removeEventListener('visibilitychange', onVisibility) }
}
