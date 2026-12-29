// Whether a script may move something (24 December 2026). Stylesheets have motionPrefs.css; a canvas loop, a spring, a
// Web Animation, a blinking cursor or a smooth scroll must ask here, because a media query cannot see Retinue's own
// choice in Settings > Appearance > Motion. reducedMotion.test.tsx refuses the system question anywhere else.
// It reads the choice from the root element, where motionPrefs.ts puts it, and imports nothing of Retinue's, so the
// kits, the artwork and the phone can use it.
import { useSyncExternalStore } from 'react'

const systemQuery = () => typeof window !== 'undefined' && typeof window.matchMedia === 'function' ? window.matchMedia('(prefers-reduced-motion: reduce)') : null

/** True when the system asks for less motion or the owner chose Reduced. Ask when the motion starts, not once at load. */
export function reducedMotion(): boolean {
  return (typeof document !== 'undefined' && document.documentElement.dataset.motion === 'reduced') || systemQuery()?.matches === true
}

/** Calls back when either may have changed, so a loop that is running stops and one that stopped starts again. */
export function onReducedMotionChange(listener: () => void): () => void {
  const query = systemQuery()
  query?.addEventListener?.('change', listener)
  const observer = typeof MutationObserver === 'undefined' ? null : new MutationObserver(listener)
  observer?.observe(document.documentElement, { attributes: true, attributeFilter: ['data-motion'] })
  return () => { query?.removeEventListener?.('change', listener); observer?.disconnect() }
}

export function useReducedMotion(): boolean { return useSyncExternalStore(onReducedMotionChange, reducedMotion, () => false) }

/** `behavior` for a scroll the owner caused: smooth, or at once. */
export const scrollMotion = (): ScrollBehavior => reducedMotion() ? 'auto' : 'smooth'
