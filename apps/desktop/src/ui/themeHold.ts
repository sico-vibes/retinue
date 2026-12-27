// Holding Shift while Retinue opens leaves the theme off for that run (25 December 2026). A theme installed from a file may
// carry CSS that hides the very button that turns it off, and the choice is remembered, so there has to be a way in without it.
import { turnThemeOff } from './beforeTheme'
import { toast } from './parts/toast'
import { skipThemeThisRun } from './themePacks'

const WATCH_MS = 5000

/** Leaves the theme off and says so. False when no theme is on. */
export function openWithoutTheme(): boolean {
  const pack = skipThemeThisRun()
  if (!pack) return false
  toast(`Opened without ${pack.name}, because Shift was held. It is back at the next start.`, { action: { label: 'Turn it off', run: () => void turnThemeOff().catch(() => toast('Could not turn the theme off. Try again.', { tone: 'danger' })) } })
  return true
}

/**
 * Watches the first seconds for a held Shift: the key repeating, or the pointer moving with it down (Linux does not repeat
 * Shift). A click or any other key means the window is in use, so it stops there. Returns the way to stop early.
 */
export function watchShiftAtStart(target: Window = window): () => void {
  const stop = () => {
    clearTimeout(timer)
    target.removeEventListener('keydown', onKey, true)
    target.removeEventListener('pointermove', onMove, true)
    target.removeEventListener('pointerdown', stop, true)
  }
  const held = () => { stop(); openWithoutTheme() }
  const onKey = (event: KeyboardEvent) => { if (event.key !== 'Shift') stop(); else if (event.repeat) held() }
  const onMove = (event: PointerEvent) => { if (event.shiftKey) held() }
  const timer = setTimeout(stop, WATCH_MS)
  target.addEventListener('keydown', onKey, true)
  target.addEventListener('pointermove', onMove, true)
  target.addEventListener('pointerdown', stop, true)
  return stop
}
