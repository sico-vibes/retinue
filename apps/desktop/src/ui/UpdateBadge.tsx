import { useCallback, useEffect, useRef, useState } from 'react'
import { Check, RotateCw } from 'lucide-react'
import {
  BADGE_DOWNLOADING_LABEL, BADGE_FAILED_LABEL, BADGE_RESTART_LABEL, BADGE_RESTART_SHORT_LABEL, BADGE_RESTARTING_LABEL, IDLE_UPDATE_PHASE,
  UPDATE_INCOMPLETE_MESSAGE, describeUpdatePhase, updatedToMessage, type UpdatePhaseState,
} from '../updatesContract'
import { UpdateDialog } from './UpdateDialog'

type BadgeBridge = {
  updatesPhase?: () => Promise<UpdatePhaseState | null>
  listenForUpdateState?: (handler: (state: UpdatePhaseState) => void) => Promise<() => void>
  updatesInstall?: () => Promise<void>
  updatesCheck?: () => Promise<unknown>
  listenForUpdateOutcome?: (handler: (outcome: UpdateOutcome) => void) => Promise<() => void>
}

/** What the shell's update marker said at this start (`retinue-updated` / `retinue-update-incomplete`). */
export type UpdateOutcome = { kind: 'updated' | 'incomplete'; from: string; to: string }

/** How long "Updated to …" stays in the top bar after a quiet update. */
export const UPDATED_NOTICE_MS = 12_000

/** The bridge is loaded lazily so partial test mocks and the preview cannot crash the badge. */
async function bridge(): Promise<BadgeBridge> {
  try { return (await import('../tauri')) as BadgeBridge } catch { return {} }
}

/** The companion window never shows the update badge. */
function isCompanionWindow() {
  try { return new URLSearchParams(window.location.search).has('companion') } catch { return false }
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
 * FIX39 P5 follow-up: below this width the header title and the update badge
 * compete for the same line, so the badge shrinks to an icon and a short label.
 * The title also truncates first (team.css), so the badge can never cover it.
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

/**
 * The top-bar update control (owner, 3 December 2026, after Antigravity): while an
 * update downloads, a quiet box with a real loading bar and its percentage; when it
 * is ready, "Restart to update" with a restart icon; while it installs, "Restarting…".
 * It replaced the sidebar badge and the profile row's round arrow.
 */
export function UpdateBadge({ affected = 0, onOpenUpdates }: { affected?: number; onOpenUpdates?: () => void } = {}) {
  const state = useUpdatePhase()
  const compact = useCompactUpdateBadge()
  const [busy, setBusy] = useState(false)
  const [asking, setAsking] = useState(false)
  const [outcome, setOutcome] = useState<UpdateOutcome | null>(null)
  const busyRef = useRef(false)

  // A quiet update reopens Retinue with no installer window; say once that it worked, or that it did not.
  useEffect(() => {
    let live = true
    let stop: (() => void) | undefined
    void bridge().then(async (api) => {
      try { const unlisten = await api.listenForUpdateOutcome?.((next) => { if (live) setOutcome(next) }); if (live) stop = unlisten; else unlisten?.() } catch { /* no marker events in tests or the preview */ }
    })
    return () => { live = false; stop?.() }
  }, [])
  useEffect(() => {
    if (outcome?.kind !== 'updated') return
    const timer = window.setTimeout(() => setOutcome(null), UPDATED_NOTICE_MS)
    return () => window.clearTimeout(timer)
  }, [outcome])

  // The dialog owns the click from here: on Windows the install never returns, the process exits.
  const install = useCallback(async () => {
    busyRef.current = true
    setBusy(true)
    try {
      const api = await bridge()
      await api.updatesInstall?.()
    } catch (reason) {
      busyRef.current = false
      setBusy(false)
      throw reason
    }
  }, [])
  const restart = useCallback(async () => { if (!busyRef.current) setAsking(true) }, [])

  const retry = useCallback(() => {
    void (async () => {
      const api = await bridge()
      try { await api.updatesCheck?.() } catch { /* stay in the error phase */ }
    })()
  }, [])

  if (isCompanionWindow()) return null

  const { label, percent } = describeUpdatePhase(state)
  const tooltip = state.version ? `Retinue ${state.version}` : 'Retinue update'
  const dialog = asking && <UpdateDialog version={state.version} affected={affected} start={install} onClose={() => setAsking(false)} />

  if (outcome && state.phase !== 'ready' && state.phase !== 'downloading' && !asking) {
    return outcome.kind === 'updated'
      ? <span className="update-badge is-updated" data-update-badge="updated" role="status"><Check size={13} aria-hidden="true" /><span className="update-badge-label">{updatedToMessage(outcome.to)}</span></span>
      : <button type="button" className="update-badge-button quiet" data-update-badge="incomplete" title={UPDATE_INCOMPLETE_MESSAGE} onClick={() => { setOutcome(null); onOpenUpdates?.() }}>{compact ? 'Update did not finish' : UPDATE_INCOMPLETE_MESSAGE}</button>
  }

  if (state.phase === 'downloading') {
    return <span className={`update-badge is-downloading${compact ? ' is-compact' : ''}`} data-update-badge="downloading" role="status" aria-label={label} title={tooltip}>
      {!compact && <span className="update-badge-label">{BADGE_DOWNLOADING_LABEL}</span>}
      <UpdateBar percent={percent} />
      {percent != null && <span className="update-badge-percent">{percent}%</span>}
    </span>
  }

  if (state.phase === 'installing' || (state.phase === 'ready' && busy)) {
    return <><span className={`update-badge is-installing${compact ? ' is-compact' : ''}`} data-update-badge="installing" role="status" aria-label={BADGE_RESTARTING_LABEL} title={tooltip}>
      <RotateCw size={13} className="update-badge-spin" aria-hidden="true" />
      <span className="update-badge-label">{BADGE_RESTARTING_LABEL}</span>
    </span>{dialog}</>
  }

  if (state.phase === 'ready') {
    return <>
      <button type="button" className={`update-badge-button primary-button small${compact ? ' is-compact' : ''}`} data-update-badge="ready" title={compact ? `${BADGE_RESTART_LABEL} — ${tooltip}` : tooltip} aria-label={BADGE_RESTART_LABEL} aria-haspopup="dialog" onClick={() => void restart()}>
        <RotateCw size={13} aria-hidden="true" /><span>{compact ? BADGE_RESTART_SHORT_LABEL : BADGE_RESTART_LABEL}</span>
      </button>
      {dialog}
    </>
  }

  if (state.phase === 'error') {
    return <button type="button" className="update-badge-button quiet" data-update-badge="error" title={`${tooltip}. Try again.`} onClick={retry}>{BADGE_FAILED_LABEL}</button>
  }

  return null
}

/** A thin loading bar: filled to `percent`, or sliding while the size is unknown. */
export function UpdateBar({ percent, className = '' }: { percent: number | null; className?: string }) {
  const shown = percent == null ? null : Math.min(100, Math.max(0, percent))
  return <span className={`update-bar${shown == null ? ' is-indeterminate' : ''}${className ? ` ${className}` : ''}`} aria-hidden="true">
    <i style={shown == null ? undefined : { width: `${shown}%` }} />
  </span>
}
