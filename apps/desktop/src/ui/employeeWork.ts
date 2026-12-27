// What one employee is doing, from everything the daemon reports: open cards, live conversations and board tasks. The
// Team page, the task board and the phone all read this, so they never disagree (22 December 2026).
import type { BoardTask, PermissionRequest, Session } from '../types'
import { employeeStatus, type EmployeeStatus } from './parts/status'
import { elapsedLabel, remainingMinutes, waitsForLimit } from './taskModel'
import { formatClock } from './clock'
import { sessionIsBusy, sessionIsLimited } from './teamSelectors'

export interface EmployeeWork {
  status: EmployeeStatus
  /** What follows the status word: "Refactor auth module · 18 min left". Null when there is nothing honest to add. */
  detail: string | null
  /** The conversation the line is about, so a click can open it. */
  sessionId: string | null
  kind: 'question' | 'approval' | 'review' | 'task' | 'conversation' | 'limit' | 'queue' | null
  queued: number
}

export interface WorkFacts { sessions: readonly Session[]; permissions?: readonly PermissionRequest[]; tasks?: readonly BoardTask[]; nowMs: number }

const latest = (a: Session, b: Session) => String(b.updatedAt ?? '').localeCompare(String(a.updatedAt ?? ''))
const named = (session: Session | undefined) => { const title = session?.title?.trim(); return title && !/^new conversation$/i.test(title) ? title : null }

export function employeeWork(agentId: string, { sessions, permissions = [], tasks = [], nowMs }: WorkFacts): EmployeeWork {
  const own = sessions.filter((session) => session.agentId === agentId && !session.archived).sort(latest)
  const ids = new Set(own.map((session) => session.id))
  const cards = permissions.filter((card) => card.sessionId && ids.has(card.sessionId))
  const mine = tasks.filter((task) => task.assigneeAgentId === agentId)
  const question = cards.find((card) => card.kind === 'question')
  const card = question ?? cards[0]
  const asking = own.find((session) => String(session.state ?? '').toLowerCase() === 'waiting_permission')
  const attention = mine.filter((task) => (task.state === 'needs_you' && !waitsForLimit(task)) || task.state === 'awaiting_review')
  const live = own.find((session) => sessionIsBusy(session) && session !== asking)
  const running = mine.find((task) => task.state === 'running' || task.pendingDispatch)
  const limited = own.find((session) => sessionIsLimited(session))
  const queued = mine.filter((task) => task.state === 'queued').length
  const status = employeeStatus({ needsYou: !!card || !!asking || attention.length > 0, working: !!running || !!live, limited: !!limited, queued: queued > 0 })
  const base = { status, queued, sessionId: null, kind: null, detail: null } satisfies EmployeeWork
  if (status === 'needs-you') {
    if (question) return { ...base, kind: 'question', sessionId: question.sessionId ?? null, detail: 'Asked you something' }
    if (card || asking) return { ...base, kind: 'approval', sessionId: card?.sessionId ?? asking?.id ?? null, detail: 'Asks permission' }
    const first = attention[0]
    return { ...base, kind: 'review', detail: attention.length > 1 ? `${attention.length} tasks to look at` : first.state === 'awaiting_review' ? `${first.title}, ready for review` : first.title }
  }
  if (status === 'working') {
    const left = running ? remainingMinutes(running, nowMs) : null
    if (running) return { ...base, kind: 'task', sessionId: live?.id ?? null, detail: left ? `${running.title} · ${left} min left` : running.title }
    const turn = live!.turns?.filter((item) => !item.completedAt).at(-1)?.startedAt
    // A list row carries no turns; its last message is when the work was asked for.
    const since = typeof turn === 'string' ? turn : live!.turns?.length ? null : live!.lastMessageAt
    const time = typeof since === 'string' ? elapsedLabel(since, null, nowMs) : null
    return { ...base, kind: 'conversation', sessionId: live!.id, detail: [named(live) ?? 'In a conversation', time].filter(Boolean).join(' · ') }
  }
  if (status === 'limited') return { ...base, kind: 'limit', sessionId: limited!.id, detail: limited!.limitedUntil && Number.isFinite(Date.parse(limited!.limitedUntil)) ? `Resets ${formatClock(limited!.limitedUntil, nowMs)}` : null }
  if (status === 'queued') return { ...base, kind: 'queue', detail: queued === 1 ? mine.find((task) => task.state === 'queued')!.title : `${queued} tasks` }
  return base
}
