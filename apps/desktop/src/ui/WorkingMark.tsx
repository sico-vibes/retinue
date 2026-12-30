// The one line that says what an agent is doing: a mark that moves, words that change with each step, and how long the
// turn has taken. Nothing else in the conversation moves while it is there (owner, 23 December 2026: "just by one
// loader … it keeps updating this line").
//
// Owner, 14 November 2026: React Bits' Lattice Loader with the arrow pattern; square cells in Haze, round in Stone.
// Owner, 14 December 2026: the thinking loader stands in its place in every look; the lattice is the still fallback
// when the setting is Off.
import { useEffect, useRef, useState } from 'react'
import LatticeLoader from './reactbits/LatticeLoader'
import './reactbits/LatticeLoader.css'
import { useThemeStyle } from '../blob/retinue'
import { formatElapsed } from './CompanionPanels'
import type { DoingKind } from './doingNow'
import { useThinkingLoaderPool, useThinkingLoaders } from './thinkingPrefs'
import { thinkingLoaderFor, useIndicatorClock, type TurnActivity } from './turnIndicators'
import type { LiveStep } from './TurnPlan'
import { ThinkingLoader } from './kits/amicro/thinking-loaders/ThinkingLoaders'
import './workingMark.css'

/** A step shows for at least this long, and stays a little into the pause before the next: many take a tenth of a second. */
const STEP_HOLD_MS = 600
const PAUSE_HOLD_MS = 1500
type Line = { kind: DoingKind | null; label: string }

/** The newest line, but never one that is gone before it can be read. */
function useSteadyLine(next: Line): Line {
  const [shown, setShown] = useState(next)
  const since = useRef(0)
  const same = shown.kind === next.kind && shown.label === next.label
  useEffect(() => {
    if (since.current === 0) since.current = Date.now()
    if (same) return
    const hold = shown.kind && !next.kind ? PAUSE_HOLD_MS : STEP_HOLD_MS
    const timer = window.setTimeout(() => { since.current = Date.now(); setShown({ kind: next.kind, label: next.label }) }, Math.max(0, hold - (Date.now() - since.current)))
    return () => window.clearTimeout(timer)
  }, [same, shown.kind, next.kind, next.label])
  return shown
}

function Elapsed({ since }: { since: string }) {
  const start = Date.parse(since)
  const now = useIndicatorClock(Number.isFinite(start))
  return Number.isFinite(start) ? <time className="working-time" dateTime={since} aria-label={`Working for ${formatElapsed(Math.max(0, now - start))}`}>{formatElapsed(Math.max(0, now - start))}</time> : null
}

/** `since` is when the turn started; without it there is no time to show. `who` puts a name in front, and `still` leaves
 *  the mark out: several people at work share one mark, the first one's. `step` is the task list's current step (owner,
 *  29 December 2026: one line, not two): it leads, what is running follows quieter, then the count. */
export function WorkingMark({ label, kind = null, since = null, turnId = null, activity = null, who = null, still = false, step = null }: { step?: LiveStep | null; label: string; kind?: DoingKind | null; since?: string | null; turnId?: string | null; activity?: TurnActivity | null; who?: string | null; still?: boolean }) {
  const style = useThemeStyle()
  const mode = useThinkingLoaders()
  useThinkingLoaderPool()
  const line = useSteadyLine({ kind, label })
  const loader = still ? null : thinkingLoaderFor(mode, line.kind ?? activity ?? 'working', turnId)
  // The verb leads and its target follows, quieter; the loader keeps the whole line for a screen reader.
  const cut = line.kind && line.kind !== 'tool' ? line.label.indexOf(' ') : -1
  // Beside a step, "Ada is working" and a repeat of the step's own words say nothing.
  const doing = step?.text && !(line.kind === null && line.label.endsWith(' is working')) && line.label.toLowerCase() !== step.text.toLowerCase() ? line.label : null
  const spoken = step?.text ? (doing ? `${step.text}: ${doing}` : step.text) : line.label
  return <span className={`working-step${line.kind ? ' is-doing' : ''}${loader ? ' has-loader' : ''}`} data-kind={line.kind ?? undefined}>
    {loader && <ThinkingLoader key={loader} id={loader} className="working-loader is-swapping" />}
    {!still && <LatticeLoader className="working-mark" label={who ? `${who} ${line.label}` : spoken} pattern="arrow" grid={3} shape={style === 'stone' ? 'round' : 'square'} cellSize={4} gap={1.5} fontSize={13} showTimer={false} elapsed={0} />}
    {who && <b className="working-who" aria-hidden={!still}>{who}</b>}
    {step?.text ? <>
      <span className="working-words working-plan-step" aria-hidden="true" title={step.text}><b>{step.text}</b></span>
      {doing && <span key={doing} className="working-words working-detail" aria-hidden="true" title={doing}>{doing}</span>}
    </> : <span key={line.label} className="working-words" aria-hidden={!still}>{who ? line.label : cut > 0 ? <><b>{line.label.slice(0, cut)}</b> {line.label.slice(cut + 1)}</> : <b>{line.label}</b>}</span>}
    {step && <span className="working-count" aria-label={`${step.done} of ${step.total} steps done`}>{step.done} of {step.total}</span>}
    {since && <Elapsed since={since} />}
  </span>
}
