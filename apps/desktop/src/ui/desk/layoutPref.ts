// Which main window the owner works in (22 December 2026): `classic` is the window as it was, `desk` the one with a
// single navigation column, the Now bar and reading-first messages. The daemon setting `appearance.layout` is the
// source of truth; localStorage only paints the first frame right.
import { useSyncExternalStore } from 'react'
import { rpc } from '../../tauri'

export type WindowLayout = 'classic' | 'desk'
export const WINDOW_LAYOUTS: readonly { value: WindowLayout; label: string; hint: string }[] = [
  { value: 'classic', label: 'Classic', hint: 'Employees and conversations in two columns.' },
  { value: 'desk', label: 'Desk', hint: 'One column, and a bar that shows who needs you.' },
]
const KEY = 'retinue.layout'
const listeners = new Set<() => void>()
export function isWindowLayout(value: unknown): value is WindowLayout { return value === 'classic' || value === 'desk' }
function readCache(): WindowLayout { try { const value = localStorage.getItem(KEY); return isWindowLayout(value) ? value : 'classic' } catch { return 'classic' } }
let current: WindowLayout = readCache()

function apply(value: WindowLayout) {
  current = value
  try { localStorage.setItem(KEY, value) } catch { /* the daemon keeps it */ }
  if (typeof document !== 'undefined') document.documentElement.dataset.layout = value
  for (const listener of listeners) listener()
}
/** Applies at once; the promise rejects when the daemon could not keep it, after putting the window back. */
export async function setWindowLayout(value: WindowLayout): Promise<void> {
  const before = current
  apply(value)
  try { await rpc('settings.set', { key: 'appearance.layout', value }) } catch (error) { apply(before); throw error }
}
/** A value the daemon sent; anything unknown is ignored and never written back. */
export function hydrateWindowLayout(value: unknown) { if (isWindowLayout(value) && value !== current) apply(value) }
export function useWindowLayout(): WindowLayout {
  return useSyncExternalStore((listener) => { listeners.add(listener); return () => { listeners.delete(listener) } }, () => current, () => 'classic' as WindowLayout)
}
if (typeof document !== 'undefined') document.documentElement.dataset.layout = current
