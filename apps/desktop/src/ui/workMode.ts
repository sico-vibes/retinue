// Professional mode (owner, 24 November 2026): the same conversations and projects without the employee layer, as a flat,
// T3 Code / Synara style list with provider logos. It is a view over the same data: nothing is moved, renamed or turned
// off, so switching back loses nothing. In the installed app since 25 November 2026 (owner): Settings > Appearance toggles it,
// Employees by default. `?mode=professional` forces it in the preview only.
import { useSyncExternalStore } from 'react'
import { previewMode } from '../tauri'

export type WorkMode = 'employees' | 'professional'
const KEY = 'retinue.workMode'
const listeners = new Set<() => void>()

/** Only the browser preview takes the mode from the URL (a test double of the shell may not define the flag at all). */
const inPreview = () => { try { return (previewMode as boolean) === true } catch { return false } }

export function currentWorkMode(): WorkMode {
  try {
    const forced = inPreview() ? new URLSearchParams(window.location.search).get('mode') : null
    if (forced === 'professional' || forced === 'employees') return forced
    return window.localStorage.getItem(KEY) === 'professional' ? 'professional' : 'employees'
  } catch { return 'employees' }
}
/**
 * Local | Remote sidebar (owner, 26 November 2026; in the installed app since 28 November 2026): Employees mode drops the
 * Projects view. Under the CEO a Local | Remote switch shows this computer's team or the linked devices; projects live in
 * the Conversations column, whose settled chats dock in one shelf as in Professional mode.
 * `?sidebar=classic` shows the old Projects | Team layout in the preview; `?sidebar=remote` opens on Remote.
 */
export function localRemoteSidebar(): boolean {
  try { return !inPreview() || new URLSearchParams(window.location.search).get('sidebar') !== 'classic' } catch { return true }
}
export function previewSidebarPlace(): 'local' | 'remote' | null {
  try { const value = inPreview() ? new URLSearchParams(window.location.search).get('sidebar') : null; return value === 'remote' || value === 'local' ? value : null } catch { return null }
}
/**
 * Professional polish (owner, 28 November 2026; in the installed app since the same day): message actions start at the
 * reply's left edge, each chat row carries a status ribbon with the logo beside the title, and closing the last tab shows
 * an empty page to start a chat or a project. `:root[data-preview-polish]` scopes the CSS (name kept from the preview).
 */
export function previewPolish(): boolean { return true }
export function applyWorkMode(root: HTMLElement = document.documentElement) {
  root.dataset.mode = currentWorkMode()
  if (previewPolish()) root.dataset.previewPolish = ''
}
export function setWorkMode(mode: WorkMode) {
  try { window.localStorage.setItem(KEY, mode) } catch { /* the choice lasts until the window closes */ }
  applyWorkMode()
  for (const listener of listeners) listener()
}
export function useWorkMode(): WorkMode {
  return useSyncExternalStore((listener) => { listeners.add(listener); return () => { listeners.delete(listener) } }, currentWorkMode, () => 'employees')
}
