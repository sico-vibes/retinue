// The shell's update phase, and the bar both update surfaces draw. The app update
// no longer has a control of its own: `UpdatePill` (CliUpdatesNotice.tsx) is the
// one control, and its `UpdateDialog` owns the restart confirmation (owner,
// 12 December 2026). This module only listens to the shell.
import { useEffect, useState } from 'react'
import { IDLE_UPDATE_PHASE, type UpdatePhaseState } from '../updatesContract'

type PhaseBridge = {
  updatesPhase?: () => Promise<UpdatePhaseState | null>
  listenForUpdateState?: (handler: (state: UpdatePhaseState) => void) => Promise<() => void>
}

/** What the shell's update marker said at this start (`retinue-updated` / `retinue-update-incomplete`). */
export type UpdateOutcome = { kind: 'updated' | 'incomplete'; from: string; to: string }

/** How long "Updated to …" stays in the top bar after a quiet update. */
export const UPDATED_NOTICE_MS = 12_000

/** The bridge is loaded lazily so partial test mocks and the preview cannot crash the control. */
async function bridge(): Promise<PhaseBridge> {
  try { return (await import('../tauri')) as PhaseBridge } catch { return {} }
}

export function useUpdatePhase(): UpdatePhaseState {
  const [state, setState] = useState<UpdatePhaseState>(IDLE_UPDATE_PHASE)

  useEffect(() => {
    let cancelled = false
    let unlisten: (() => void) | undefined
    void (async () => {
      const api = await bridge()
      if (cancelled) return
      try {
        const initial = await api.updatesPhase?.()
        if (!cancelled && initial) setState(initial)
      } catch { /* the shell stays usable when the updater bridge is absent */ }
      try {
        if (typeof api.listenForUpdateState === 'function') {
          unlisten = await api.listenForUpdateState((next) => { if (!cancelled) setState(next) })
        }
      } catch { /* tests and preview can omit the listener */ }
    })()
    return () => { cancelled = true; unlisten?.() }
  }, [])

  return state
}

/**
 * FIX39 P5 follow-up: below this width the header title and the update pill
 * compete for the same line, so the pill shrinks to its marks and count.
 * The title also truncates first (team.css), so the pill can never cover it.
 */
export const COMPACT_BADGE_QUERY = '(max-width: 1180px)'

export function useCompactUpdateBadge(): boolean {
  const [compact, setCompact] = useState(() => {
    try { return window.matchMedia(COMPACT_BADGE_QUERY).matches } catch { return false }
  })
  useEffect(() => {
    let media: MediaQueryList
    try { media = window.matchMedia(COMPACT_BADGE_QUERY) } catch { return }
    const onChange = () => setCompact(media.matches)
    onChange()
    media.addEventListener?.('change', onChange)
    return () => media.removeEventListener?.('change', onChange)
  }, [])
  return compact
}

/** A thin loading bar: filled to `percent`, or sliding while the size is unknown. */
export function UpdateBar({ percent, className = '' }: { percent: number | null; className?: string }) {
  const shown = percent == null ? null : Math.min(100, Math.max(0, percent))
  return <span className={`update-bar${shown == null ? ' is-indeterminate' : ''}${className ? ` ${className}` : ''}`} aria-hidden="true">
    <i style={shown == null ? undefined : { width: `${shown}%` }} />
  </span>
}
