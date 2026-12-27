// What the Desk layout shows and in which order (22 December 2026). Plain functions over what the daemon already sent:
// nothing here asks for anything, and a state the daemon did not report is never guessed.
import type { Agent, BoardTask, PermissionRequest, Session } from '../../types'
import { doingNowFor } from '../doingNow'
import { employeeStatus, type EmployeeStatus } from '../parts/status'
import { needsYouItems, type NeedsYouItem } from '../NeedsYou'
import { activityAt, conversationPreview, isEmptyConversation, isManager, isSideSession, sessionIsBusy, sessionIsLimited, sideTitle } from '../teamSelectors'
import { workingSince } from '../workTimer'

export type DeskSectionId = 'needs-you' | 'working' | 'results' | 'earlier'
export const DESK_SECTIONS: readonly { id: DeskSectionId; label: string }[] = [
  { id: 'needs-you', label: 'Needs you' }, { id: 'working', label: 'Working' }, { id: 'results', label: 'New results' }, { id: 'earlier', label: 'Earlier' },
]
export type DeskRow = { session: Session; agent: Agent | undefined; section: DeskSectionId; status: EmployeeStatus; title: string; line: string; since: string | null; unread: boolean; failed: boolean }
export type DeskFacts = { agents: readonly Agent[]; sessions: readonly Session[]; permissions: readonly PermissionRequest[]; unread: ReadonlySet<string>; now: number; tasks?: readonly BoardTask[] }

const ASK: Record<NeedsYouItem['kind'], string> = { approval: 'Approve', question: 'Asks', proposal: 'Proposes', failure: 'Stopped with an error', interrupted: 'Cut off by a restart', task: 'Needs you' }
function askLine(item: NeedsYouItem): string {
  if (item.kind === 'failure' || item.kind === 'interrupted') return ASK[item.kind]
  if (item.kind === 'task') return `${item.note ?? ASK.task}: ${item.summary}`
  return item.summary ? `${ASK[item.kind]}: ${item.summary}` : item.kind === 'question' ? 'Asks a question' : item.kind === 'proposal' ? 'Has a proposal' : 'Waits for your approval'
}

/** The rows of the one list: who needs you first (longest waiting on top), then who is working, then what came back, then the rest. */
export function deskRows(facts: DeskFacts, filterAgentId: string | null = null): DeskRow[] {
  const { agents, sessions, permissions, unread, now, tasks } = facts
  const waiting = new Map<string, NeedsYouItem>()
  for (const item of needsYouItems(permissions, sessions, agents, now, unread, tasks)) if (!waiting.has(item.sessionId)) waiting.set(item.sessionId, item)
  const rows: DeskRow[] = []
  for (const session of sessions) {
    if (session.archived || (filterAgentId && session.agentId !== filterAgentId)) continue
    const item = waiting.get(session.id), busy = sessionIsBusy(session), limited = sessionIsLimited(session)
    const needsYou = !!item || String(session.state ?? '').toLowerCase() === 'waiting_permission'
    // A conversation between two employees earns a row only while it asks for the owner; it stays reachable from its own conversation.
    if (isSideSession(session) && !needsYou) continue
    if (!needsYou && !busy && !limited && isEmptyConversation(session) && !session.partial) continue
    const isUnread = unread.has(session.id)
    const section: DeskSectionId = needsYou ? 'needs-you' : busy || limited ? 'working' : isUnread ? 'results' : 'earlier'
    const working = busy && !needsYou
    rows.push({
      session, agent: agents.find((agent) => agent.id === session.agentId), section, unread: isUnread, failed: item?.kind === 'failure',
      status: employeeStatus({ needsYou, working, limited }),
      title: isSideSession(session) ? sideTitle(session, agents) : String(session.title ?? '').trim() || 'New conversation',
      line: item ? askLine(item) : needsYou ? 'Waits for you' : working ? doingNowFor(session) ?? 'Working' : limited ? 'Waiting for the usage limit to reset' : conversationPreview(session) ?? session.workspaceLabel ?? '',
      since: item ? (item.since === null ? null : new Date(item.since).toISOString()) : working ? workingSince(session) : activityAt(session) || null,
    })
  }
  const rank = (row: DeskRow) => DESK_SECTIONS.findIndex((section) => section.id === row.section)
  const time = (row: DeskRow) => { const value = Date.parse(row.since ?? ''); return Number.isFinite(value) ? value : 0 }
  return rows.sort((a, b) => rank(a) - rank(b) || (a.section === 'needs-you' ? (time(a) || Infinity) - (time(b) || Infinity) : time(b) - time(a)) || a.session.id.localeCompare(b.session.id))
}

/** One word per person for the portraits: the most urgent thing among everything they run. */
export function deskPeople(facts: DeskFacts, pinnedIds: readonly string[] = [], showHidden = false): { agent: Agent; status: EmployeeStatus }[] {
  const waiting = new Set(needsYouItems(facts.permissions, facts.sessions, facts.agents, facts.now, facts.unread, facts.tasks).map((item) => item.sessionId))
  const place = (agent: Agent) => (isManager(agent) ? 0 : pinnedIds.includes(agent.id) ? 1 : 2)
  return facts.agents.filter((agent) => !agent.archived && (showHidden || !agent.hidden) && !agent.parentAgentId).map((agent, index) => {
    const own = facts.sessions.filter((session) => session.agentId === agent.id && !session.archived)
    const needsYou = own.some((session) => waiting.has(session.id) || String(session.state ?? '').toLowerCase() === 'waiting_permission')
    return { agent, index, status: employeeStatus({ needsYou, working: own.some(sessionIsBusy), limited: own.some(sessionIsLimited) }) }
  }).sort((a, b) => place(a.agent) - place(b.agent) || a.index - b.index).map(({ agent, status }) => ({ agent, status }))
}

/** Where a plan stands, as "3 of 5"; null without a plan for the running turn. */
export function planStep(session: Session | null | undefined): { at: number; of: number; text: string } | null {
  const plan = session?.plan, items = plan?.items ?? []
  if (!plan || !items.length) return null
  const turn = session?.turns?.at(-1)?.id
  if (turn !== undefined && plan.turnId !== turn) return null
  const done = (item: { status: string }) => ['completed', 'done'].includes(item.status)
  const current = items.findIndex((item) => ['in_progress', 'active'].includes(item.status))
  const at = current >= 0 ? current : items.findIndex((item) => !done(item))
  return at < 0 ? { at: items.length, of: items.length, text: items.at(-1)!.text } : { at: at + 1, of: items.length, text: items[at]!.text }
}
