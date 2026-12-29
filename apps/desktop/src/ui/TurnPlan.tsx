// A bot's task list for the turn (owner, 14 November 2026): what it plans to do,
// updated live as it works, like the list Claude Code keeps. The marks follow
// React Bits' Status Mark (MIT + Commons Clause, © David Haz), redrawn in CSS
// so Retinue needs no animation library: a dashed ring waits, an arc turns while
// the step runs, a tick draws itself and the text is struck through when done.
import { useId, useState } from 'react'
import { ChevronRight } from 'lucide-react'
import './turnPlan.css'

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
 * The task list as one quiet line of the conversation (owner, 29 December 2026: "more subtle in the chat line so I can
 * expand if needed instead of sticking out"): how far it is and the step it is on, in the same shape as the line that
 * counts commands and edits. A click opens the full list. `stopped` marks a turn that ended with steps still open: they
 * stay as they were, not spinning.
 */
export function TurnPlan({ plan, stopped = false, earlier = false }: { plan: TurnPlanData; stopped?: boolean; earlier?: boolean }) {
  const [open, setOpen] = useState(false)
  const listId = useId()
  const total = plan.items.length
  const done = plan.items.filter((item) => item.status === 'completed').length
  const shown = plan.items.map((item) => ({ ...item, status: (stopped && item.status === 'in_progress' ? 'pending' : item.status) as PlanStatus }))
  const current = shown.find((item) => item.status === 'in_progress') ?? shown.find((item) => item.status !== 'completed') ?? null
  const count = done === total ? (total === 1 ? '1 step done' : `${total} steps done`) : `${done} of ${total} steps`
  return <section className={`turn-plan${open ? ' open' : ''}`} aria-label={`Task list${earlier ? ' from an earlier turn' : ''}, ${done} of ${total} done`}>
    <button type="button" className="turn-plan-toggle" aria-expanded={open} aria-controls={open ? listId : undefined} onClick={() => setOpen((value) => !value)}>
      <StatusMark status={done === total ? 'completed' : current?.status ?? 'pending'} />
      <span className="turn-plan-count">{count}</span>
      {earlier && <span className="turn-plan-earlier">from an earlier turn</span>}
      {current && !open && <span className="turn-plan-now" title={current.text}>{current.text}</span>}
      <ChevronRight size={13} className="turn-plan-chevron" aria-hidden="true" />
    </button>
    {open && <ol id={listId}>
      {shown.map((item, index) => <li key={`${index}-${item.text}`} data-status={item.status}>
        <StatusMark status={item.status} />
        <span className="turn-plan-text">{item.text}<span className="sr-only">, {SPOKEN[item.status]}</span></span>
      </li>)}
    </ol>}
  </section>
}
