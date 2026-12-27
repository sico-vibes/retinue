import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { Agent, Runtime } from '../types'
import { type LaunchCheck } from './launchChecks'
import { ProviderLogo, providerBrand } from './providerBrand'
import { MetallicMark } from './MetallicMark'
import { useLegacyPixel } from '../blob/retinue'
import { scrollMotion, useReducedMotion } from './reducedMotion'

type Phase = 'scanning' | 'greeting' | 'ready'
/**
 * Once every check has settled, the launch screen stays this long before the app opens: long enough
 * for the mark to show it is ready, no longer. Owner, 21 November 2026 (performance plan): open as
 * soon as the checks finish; this replaces the 2-second hold of 15 November.
 */
export const LAUNCH_HOLD_MS = 300
/** Everything settled this soon after the window opened: the app crosses over at once, with nothing staged. */
export const FAST_START_MS = 400

/**
 * Startup checks. The mark breathes while Retinue looks for coding agents,
 * then settles once everything is ready; the checks scroll inside a fixed
 * window whose edges fade into the background.
 */
export function LaunchIntro({ checks, runtimes, agent: _agent = null, onComplete, onRetry, onContinueOffline, serviceDown, autoComplete = true }: {
  checks: LaunchCheck[]; runtimes: Runtime[]; agent?: Agent | null; onComplete: () => void; onRetry: () => void; onContinueOffline: () => void; serviceDown: boolean; autoComplete?: boolean
}) {
  const completed = useRef(false)
  const openedAt = useRef(performance.now())
  const onCompleteRef = useRef(onComplete)
  const completionTimer = useRef<number | null>(null)
  const finished = checks.length > 0 && checks.every((check) => check.state !== 'running')
  const still = useReducedMotion()
  const [phase, setPhase] = useState<Phase>('scanning')
  const retinue = useLegacyPixel()
  useEffect(() => { onCompleteRef.current = onComplete }, [onComplete])

  const complete = () => {
    if (completed.current) return
    completed.current = true
    onCompleteRef.current()
  }

  useEffect(() => {
    if (!finished || serviceDown) { setPhase('scanning'); return }
    if (!still) { setPhase((current) => current === 'scanning' ? 'greeting' : current); return }
    setPhase('ready')
  }, [finished, serviceDown, still])

  // Without the greeting (reduced motion), finish shortly after the last check settles.
  useEffect(() => {
    if (!autoComplete || phase !== 'ready' || !still || serviceDown || completed.current) return
    const timer = window.setTimeout(() => {
      completionTimer.current = null
      complete()
    }, LAUNCH_HOLD_MS)
    completionTimer.current = timer
    return () => {
      window.clearTimeout(timer)
      if (completionTimer.current === timer) completionTimer.current = null
    }
  }, [autoComplete, phase, still, serviceDown])

  const greetingDone = () => {
    setPhase('ready')
    if (autoComplete && !serviceDown) complete()
  }
  const continueOffline = () => {
    if (completionTimer.current !== null) window.clearTimeout(completionTimer.current)
    completionTimer.current = null
    completed.current = true
    onContinueOffline()
  }
  const retry = () => {
    if (completionTimer.current !== null) window.clearTimeout(completionTimer.current)
    completionTimer.current = null
    completed.current = false
    onRetry()
  }

  const names = new Map(runtimes.map((runtime) => [runtime.id, runtime.provider]))
  const running = checks.find((check) => check.state === 'running')
  const status = serviceDown ? 'Retinue could not connect to its service.' : finished ? 'Ready for your next conversation.' : running?.label ?? 'Getting Retinue ready…'
  return <main className={`launch-intro${still ? ' reduced-motion' : ''}`} data-phase={phase} aria-label="Retinue launch checks" onPointerDown={() => { if (phase === 'greeting' && autoComplete) complete() }}>
    <section className="launch-intro-content">
      <div className="launch-blob-stage">
        <LaunchLogo state={serviceDown ? 'error' : phase === 'greeting' ? 'greeting' : phase === 'ready' ? 'ready' : 'working'} fast={performance.now() - openedAt.current < FAST_START_MS} onGreeted={greetingDone} />
      </div>
      {retinue && !still && phase === 'scanning' && !serviceDown && <PixelScan />}
      <p className="launch-status" role="status" aria-live="polite">{status}</p>
      <LaunchChecklist checks={checks} names={names} />
      {serviceDown && <div className="launch-actions"><button className="primary-button" onClick={retry}>Retry</button><button className="secondary-button" onClick={continueOffline}>Continue offline</button></div>}
    </section>
  </main>
}

/** Checks scroll inside a fixed window; the one in progress stays in view. */
function LaunchChecklist({ checks, names }: { checks: LaunchCheck[]; names: Map<string, string> }) {
  const windowRef = useRef<HTMLDivElement>(null)
  const focusIndex = Math.max(0, checks.findIndex((check) => check.state === 'running'))
  const focus = checks.some((check) => check.state === 'running') ? focusIndex : checks.length - 1
  useLayoutEffect(() => {
    const box = windowRef.current
    const row = box?.querySelectorAll<HTMLElement>('li')[focus]
    if (!box || !row) return
    const target = Math.max(0, row.offsetTop - (box.clientHeight - row.offsetHeight) / 2)
    if (typeof box.scrollTo === 'function') box.scrollTo({ top: target, behavior: scrollMotion() })
    else box.scrollTop = target
  }, [focus, checks.length])
  return <div className="launch-checklist-window" ref={windowRef}>
    <ol className="launch-checklist" aria-label="Startup checks">{checks.map((check) => {
      const provider = check.id.startsWith('auth:') ? check.id.slice(5) : check.id.startsWith('models:') ? check.id.slice(7) : ''
      const providerId = names.get(provider)
      const stateMark = <StateGlyph state={check.state} />
      const detail = check.detail.startsWith('runtime:') ? (names.get(check.detail.slice(8)) ?? 'Coding agent') + ' found' : check.detail.startsWith('models:') ? (names.get(check.detail.slice(7)) ?? 'Coding agent') + ' models unavailable' : check.detail
      // A finished row stops saying "Loading": it names what arrived.
      const loaded = check.id.startsWith('models:') && check.state === 'ok' ? /^Loaded (\d+) models?$/.exec(check.detail) : null
      const label = loaded && providerId ? `${providerBrand(providerId).name}, ${loaded[1]} ${loaded[1] === '1' ? 'model' : 'models'}` : check.state === 'ok' ? check.label.replace(/^Loading (\S)/, (_, first: string) => first.toUpperCase()) : check.label
      return <li key={check.id} data-state={check.state}>
        <span className={`launch-check-icon ${providerId ? 'has-provider' : ''}`} aria-hidden="true">
          {providerId ? <><ProviderLogo provider={providerId} size={16} /><span className="launch-state-indicator">{check.state === 'running' ? <i className="launch-spinner" /> : stateMark}</span></> : check.state === 'running' ? <i className="launch-spinner" /> : <span className="launch-state-mark">{stateMark}</span>}
        </span>
        <span className="launch-check-copy"><strong>{label}</strong>{!loaded && <small>{detail}</small>}</span>
      </li>
    })}</ol>
  </div>
}

/**
 * Check, bang and cross drawn on a square grid so they sit at the exact centre
 * of their circle or box, which a text glyph's font metrics never guarantee.
 */
function StateGlyph({ state }: { state: LaunchCheck['state'] }) {
  return <svg className="launch-state-glyph" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
    {state === 'ok' ? <path d="M2.2 5.2 4.2 7.2 7.9 2.8" /> : state === 'warning' ? <path d="M5 2v3.5M5 8v.01" /> : <path d="M2.8 2.8l4.4 4.4M7.2 2.8 2.8 7.2" />}
  </svg>
}

/** Retinue scan: a row of pixels lights in a short run while Retinue looks for coding agents. */
function PixelScan() {
  return <div className="launch-pixel-scan" aria-hidden="true">{Array.from({ length: 14 }, (_, index) => <i key={index} style={{ ['--i' as string]: index }} />)}</div>
}

/** The app's mark on the loading screen: drawn from the first frame, it breathes
 *  while the checks run and rests when ready. White on dark, ink on light. */
function LaunchLogo({ state, fast, onGreeted }: { state: 'greeting' | 'working' | 'ready' | 'error'; fast: boolean; onGreeted: () => void }) {
  const done = useRef(onGreeted)
  done.current = onGreeted
  useEffect(() => {
    if (state !== 'greeting') return
    const timer = window.setTimeout(() => done.current(), fast ? 0 : LAUNCH_HOLD_MS)
    return () => window.clearTimeout(timer)
    // Decided once, when the greeting starts.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state])
  return <span className={`launch-logo is-${state}`} role="img" aria-label="Retinue">
    <MetallicMark size={96} playing={state !== 'error'} intro light={document.documentElement.dataset.theme === 'light'} />
  </span>
}

/** The background's colours: the owner's accent over the look's greys. */
