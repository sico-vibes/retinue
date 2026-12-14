// Motion speed for the whole window (owner, 10 December 2026): Reduced, Slow, Default or Fast. The setting is
// `appearance.motion`. Reduced stops movement (and the system's reduced-motion choice still applies under any
// choice). Slow and Fast change the playback rate of every CSS animation and transition as it starts, so no
// stylesheet needs a second set of durations. localStorage paints the first frame right; the daemon is the source.
import { useSyncExternalStore } from 'react'
import { rpc } from '../tauri'
import { MOTION_CHOICES, type MotionChoice } from './themePacks'
import './motionPrefs.css'

export const MOTION_RATE: Record<MotionChoice, number> = { reduced: 1, slow: 0.6, default: 1, fast: 1.6 }
const KEY = 'retinue.motion'
const listeners = new Set<() => void>()
export function isMotionChoice(value: unknown): value is MotionChoice { return (MOTION_CHOICES as readonly unknown[]).includes(value) }
function readCache(): MotionChoice { try { const value = localStorage.getItem(KEY); return isMotionChoice(value) ? value : 'default' } catch { return 'default' } }
let current: MotionChoice = readCache()

/** Speed up or slow down the animations an element just started. Exported for the test. */
export function retime(target: EventTarget | null, rate = MOTION_RATE[current]) {
  if (rate === 1 || !(target instanceof Element) || typeof target.getAnimations !== 'function') return
  for (const animation of target.getAnimations()) if (animation.playbackRate !== rate) animation.playbackRate = rate
}
const onStart = (event: Event) => retime(event.target)

export function applyMotion(root: HTMLElement = document.documentElement) {
  root.dataset.motion = current
  const rate = MOTION_RATE[current]
  document.removeEventListener('animationstart', onStart, true)
  document.removeEventListener('transitionrun', onStart, true)
  if (rate !== 1) {
    document.addEventListener('animationstart', onStart, true)
    document.addEventListener('transitionrun', onStart, true)
  }
}

function set(value: MotionChoice, persist: boolean) {
  current = value
  try { localStorage.setItem(KEY, value) } catch { /* the daemon keeps it */ }
  applyMotion()
  for (const listener of listeners) listener()
  if (persist) void rpc('settings.set', { key: 'appearance.motion', value }).catch(() => undefined)
}
export function setMotion(value: MotionChoice) { if (isMotionChoice(value)) set(value, true) }
export function hydrateMotion(value: unknown) { if (isMotionChoice(value) && value !== current) set(value, false) }
export function useMotion(): MotionChoice {
  return useSyncExternalStore((listener) => { listeners.add(listener); return () => { listeners.delete(listener) } }, () => current, () => 'default' as MotionChoice)
}

if (typeof document !== 'undefined') applyMotion()

// While the window is hidden (minimised, or behind the tray), every animation holds still: an animation no one can
// see still costs paint and the GPU (owner, 14 December 2026: "animations feel jittery"). It resumes where it was.
export function watchWindowHidden(root: HTMLElement = document.documentElement): () => void {
  const sync = () => { if (document.visibilityState === 'hidden') root.dataset.windowHidden = 'true'; else delete root.dataset.windowHidden }
  sync()
  document.addEventListener('visibilitychange', sync)
  return () => { document.removeEventListener('visibilitychange', sync); delete root.dataset.windowHidden }
}
if (typeof document !== 'undefined') watchWindowHidden()
