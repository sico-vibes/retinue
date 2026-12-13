// A bot's task list for the turn (owner, 14 November 2026): what it plans to do,
// updated live as it works, like the list Claude Code keeps. The marks follow
// React Bits' Status Mark (MIT + Commons Clause, © David Haz), redrawn in CSS
// so Retinue needs no animation library: a dashed ring waits, an arc turns while
// the step runs, a tick draws itself and the text is struck through when done.
import { lazy, Suspense, useState } from 'react'
import { ChevronDown, ChevronUp } from 'lucide-react'
import { useThemePacks } from './themePacks'
import './turnPlan.css'
import './designmeScope.css'

// Under an installed theme, a live plan done in order is drawn with designme.dev's Step loader (MIT,
// ui/kits/designme/step-loader): one row naming the step now running, a track, and the full list on a click.
const StepLoader = lazy(() => import('./kits/designme/step-loader/StepLoader').then((module) => ({ default: module.StepLoader })))

export type PlanStatus = 'pending' | 'in_progress' | 'completed'
export type PlanItem = { text: string; status: PlanStatus }
export type TurnPlanData = { items: PlanItem[]; updatedAt?: string }

export function planOf(value: unknown): TurnPlanData | null {
  if (!value || typeof value !== 'object') return null
  const raw = (value as { items?: unknown }).items
  if (!Array.isArray(raw)) return null
  const items = raw.flatMap((item): PlanItem[] => {
    if (!item || typeof item !== 'object') return []
    const row = item as Record<string, unknown>
    const text = typeof row.text === 'string' ? row.text.trim() : typeof row.content === 'string' ? row.content.trim() : ''
    if (!text) return []
    const status = row.status === 'completed' || row.status === 'done' ? 'completed' : row.status === 'in_progress' || row.status === 'running' || row.status === 'inProgress' ? 'in_progress' : 'pending'
    return [{ text, status }]
  })
  return items.length ? { items, updatedAt: typeof (value as { updatedAt?: unknown }).updatedAt === 'string' ? (value as { updatedAt: string }).updatedAt : undefined } : null
}

export function StatusMark({ status }: { status: PlanStatus | 'failed' }) {
  return <svg className="plan-mark" data-status={status} viewBox="0 0 24 24" width="16" height="16" aria-hidden="true" focusable="false">
    <circle className="plan-mark-ring" cx="12" cy="12" r="9" pathLength="100" />
    {status === 'completed' && <path className="plan-mark-glyph" d="M7.5 12.25 10.5 15.25 16.75 8.75" pathLength="100" />}
    {status === 'failed' && <path className="plan-mark-glyph" d="M8.5 8.5 15.5 15.5M15.5 8.5 8.5 15.5" pathLength="100" />}
  </svg>
}

const SPOKEN: Record<PlanStatus, string> = { pending: 'to do', in_progress: 'in progress', completed: 'done' }

/**
 * Where a plan stands as the Step loader draws it: the index of the first open step, or the length once all are done.
 * Null when the loader would misstate it: a step done after an open one (it would draw as not done), or a turn that
 * stopped with steps still open (it would show one running).
 */
export function planCursor(plan: TurnPlanData, stopped: boolean): number | null {
  const first = plan.items.findIndex((item) => item.status !== 'completed')
  if (first < 0) return plan.items.length
  if (stopped) return null
  return plan.items.slice(first + 1).some((item) => item.status === 'completed') ? null : first
}

/** The list itself. `stopped` marks a turn that ended with steps still open: they stay as they were, not spinning. */
export function TurnPlan({ plan, stopped = false, earlier = false }: { plan: TurnPlanData; stopped?: boolean; earlier?: boolean }) {
  const { active: themed } = useThemePacks()
  const done = plan.items.filter((item) => item.status === 'completed').length
  const cursor = themed && !earlier ? planCursor(plan, stopped) : null
  if (cursor !== null) return <section className="turn-plan turn-plan-stepper dm-retinue" data-style="studio" aria-label={`Task list, ${done} of ${plan.items.length} done`}>
    <Suspense fallback={null}>
      <StepLoader steps={plan.items.map((item) => ({ label: item.text }))} current={cursor} loader="ring" doneLabel={plan.items.length === 1 ? 'The step is done' : `All ${plan.items.length} steps done`} />
    </Suspense>
  </section>
  return <section className={`turn-plan${earlier ? ' earlier' : ''}`} aria-label={`Task list${earlier ? ' from an earlier turn' : ''}, ${done} of ${plan.items.length} done`}>
    {earlier && <p className="turn-plan-earlier">From an earlier turn</p>}
    <ol>
      {plan.items.map((item, index) => {
        const status: PlanStatus = stopped && item.status === 'in_progress' ? 'pending' : item.status
        return <li key={`${index}-${item.text}`} data-status={status}>
          <StatusMark status={status} />
          <span className="turn-plan-text">{item.text}<span className="sr-only">, {SPOKEN[status]}</span></span>
        </li>
      })}
    </ol>
  </section>
}

/**
 * The running turn's plan, pinned above the composer (owner, 13 December 2026, after chatcn): one cell per
 * step, the done ones filled and the current one marked, with "Current step · 3 of 5". It opens to the full
 * list. When the turn ends it leaves, and the plan settles back into the thread.
 */
export function PinnedPlan({ plan }: { plan: TurnPlanData }) {
  const [open, setOpen] = useState(false)
  const total = plan.items.length
  const done = plan.items.filter((item) => item.status === 'completed').length
  const currentIndex = plan.items.findIndex((item) => item.status === 'in_progress')
  const nextIndex = currentIndex >= 0 ? currentIndex : plan.items.findIndex((item) => item.status !== 'completed')
  const current = nextIndex >= 0 ? plan.items[nextIndex]! : null
  const position = current ? nextIndex + 1 : total
  return <section className={`pinned-plan${open ? ' open' : ''}`} aria-label={`Task list, ${done} of ${total} done`}>
    <button type="button" className="pinned-plan-head" aria-expanded={open} onClick={() => setOpen((value) => !value)}>
      <span className="pinned-plan-cells" aria-hidden="true">{plan.items.map((item, index) => <span key={index} className="pinned-plan-cell" data-status={item.status} />)}</span>
      <span className="pinned-plan-copy">
        <span className="pinned-plan-label">{current ? (currentIndex >= 0 ? 'Current step' : 'Next step') : 'All steps done'}</span>
        <span className="pinned-plan-count"> · {position} of {total}</span>
        {current && <span className="pinned-plan-step" title={current.text}>{current.text}</span>}
      </span>
      {open ? <ChevronDown size={14} aria-hidden="true" /> : <ChevronUp size={14} aria-hidden="true" />}
    </button>
    {open && <div className="pinned-plan-list"><TurnPlan plan={plan} /></div>}
  </section>
}
