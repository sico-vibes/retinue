// The bell: every approval, question and proposal that is waiting for the owner, across all bots, in one place,
// and every conversation that stopped with an error the owner hasn't opened since (owner, 17 November 2026).
// Also tasks only the owner can move on, and work a restart cut off (25 December 2026).
// A row only navigates to the conversation that asked. The decision itself stays on the original request there,
// with the authority and choices that request carried; nothing here can approve, answer or decline for anyone.
import { useMemo, useRef, useState } from 'react'
import { AlertCircle, ArrowUpRight, Bell } from 'lucide-react'
import { usePopoverDismiss } from './ComposerControls'
import type { Agent, BoardTask, PermissionRequest, Session } from '../types'
import { isPendingPermissionLive } from './permissionSelection'
import { attentionTasks, nextStep } from './taskModel'
import { activityAt, sessionFailed } from './teamSelectors'
import './needsYou.css'

/** What an approval is about, in one line: the command, or the tool and what it would touch, rather than "Allow Claude to use Bash?". */
const asked = ({ command, tool, detail, title }: PermissionRequest) => command || (tool && typeof detail === 'string' && detail ? `${tool}: ${detail}` : title || tool || '')

export type NeedsYouItem = { id: string; permission: PermissionRequest | null; sessionId: string; agent: Agent | undefined; kind: 'question' | 'proposal' | 'approval' | 'failure' | 'interrupted' | 'task'; summary: string; since: number | null; taskId?: string; /** Why a task waits, in the board's words. */ note?: string }

const clip = (text: string, max: number) => (text.length > max ? `${text.slice(0, max - 1)}…` : text)

/**
 * What is waiting, oldest first. A request whose conversation is gone, archived or already answered is not listed.
 * `unread` holds the conversations the owner hasn't opened since they last changed; a failed one among them is listed
 * until it is opened, and so is one a restart cut off. A task whose conversation is already listed is not said twice.
 */
export function needsYouItems(permissions: readonly PermissionRequest[], sessions: readonly Session[], agents: readonly Agent[], now: number, unread: ReadonlySet<string> = new Set(), tasks: readonly BoardTask[] = []): NeedsYouItem[] {
  const items: NeedsYouItem[] = []
  for (const permission of permissions) {
    if (typeof permission.sessionId !== 'string' || !isPendingPermissionLive(permission, now)) continue
    const session = sessions.find((item) => item.id === permission.sessionId)
    if (!session || session.archived) continue
    const kind = permission.kind === 'question' ? 'question' : permission.kind === 'proposal' ? 'proposal' : 'approval'
    const firstQuestion = permission.questions?.[0]
    const raw = kind === 'question' ? (firstQuestion?.question ?? firstQuestion?.header ?? permission.title ?? '') : kind === 'approval' ? asked(permission) : (permission.title ?? '')
    const stamp = typeof permission.createdAt === 'string' ? Date.parse(permission.createdAt) : NaN
    items.push({ id: `permission:${permission.id}`, permission, sessionId: session.id, agent: agents.find((agent) => agent.id === session.agentId), kind, summary: clip(String(raw).replace(/\s+/g, ' ').trim(), 90), since: Number.isFinite(stamp) ? stamp : null })
  }
  for (const session of sessions) {
    const failed = sessionFailed(session)
    if (session.archived || !(failed || session.interrupted === true) || !unread.has(session.id)) continue
    const stamp = Date.parse(String(session.updatedAt ?? activityAt(session)))
    const title = String(session.title ?? '').replace(/\s+/g, ' ').trim()
    items.push({ id: `${failed ? 'failure' : 'interrupted'}:${session.id}`, permission: null, sessionId: session.id, agent: agents.find((agent) => agent.id === session.agentId), kind: failed ? 'failure' : 'interrupted', summary: clip(title || 'A conversation', 90), since: Number.isFinite(stamp) ? stamp : null })
  }
  const listed = new Set(items.map((item) => item.sessionId))
  for (const task of attentionTasks(tasks, now)) {
    const sessionId = task.latestRun?.sessionId ?? ''
    if (sessionId && listed.has(sessionId)) continue
    const stamp = Date.parse(task.updatedAt)
    items.push({ id: `task:${task.id}`, permission: null, sessionId, agent: agents.find((agent) => agent.id === task.assigneeAgentId), kind: 'task', summary: clip(task.title.replace(/\s+/g, ' ').trim(), 90), since: Number.isFinite(stamp) ? stamp : null, taskId: task.id, note: nextStep(task).reason })
  }
  return items.sort((a, b) => (a.since ?? Infinity) - (b.since ?? Infinity))
}

function waited(since: number | null, now: number) {
  if (since === null) return null
  const seconds = Math.max(0, Math.round((now - since) / 1000))
  if (seconds < 60) return 'just now'
  const minutes = Math.round(seconds / 60)
  return minutes < 60 ? `${minutes} min` : `${Math.round(minutes / 60)} h`
}

/** A bell beside the sidebar's buttons. Its count says something is waiting; opening it lists what, oldest first. */
export function NeedsYouBell({ permissions, sessions, agents, now, unread, tasks, onOpen, onOpenTask }: { permissions: readonly PermissionRequest[]; sessions: readonly Session[]; agents: readonly Agent[]; now: number; unread?: ReadonlySet<string>; tasks?: readonly BoardTask[]; onOpenTask?: (taskId: string) => void; onOpen: (sessionId: string) => void }) {
  const items = useMemo(() => needsYouItems(permissions, sessions, agents, now, unread, tasks), [permissions, sessions, agents, now, unread, tasks])
  const [open, setOpen] = useState(false)
  const rootRef = useRef<HTMLDivElement>(null)
  const triggerRef = useRef<HTMLButtonElement>(null)
  const close = (restoreFocus: boolean) => { setOpen(false); if (restoreFocus) requestAnimationFrame(() => triggerRef.current?.focus()) }
  usePopoverDismiss(open, rootRef, close)
  const count = (kind: NeedsYouItem['kind'][], one: string, many: string) => { const total = items.filter((item) => kind.includes(item.kind)).length; return total === 0 ? null : total === 1 ? `1 ${one}` : `${total} ${many}` }
  const label = items.length === 0 ? 'Nothing needs you' : [
    count(['question', 'proposal', 'approval'], 'request is waiting for you', 'requests are waiting for you'),
    count(['task'], 'task needs you', 'tasks need you'),
    count(['failure'], 'conversation stopped with an error', 'conversations stopped with an error'),
    count(['interrupted'], 'conversation was cut off by a restart', 'conversations were cut off by a restart'),
  ].filter(Boolean).join(', ')
  return <div ref={rootRef} className="needs-bell">
    <button ref={triggerRef} type="button" className={`icon-button${open ? ' active' : ''}`} aria-label={label} title={label} aria-haspopup="dialog" aria-expanded={open} onClick={() => setOpen((value) => !value)}>
      <Bell size={16} aria-hidden="true" />
      {items.length > 0 && <b className={`needs-bell-count${items.every((item) => item.kind === 'failure') ? ' failed' : ''}`} aria-hidden="true">{items.length > 9 ? '9+' : items.length}</b>}
    </button>
    {open && <section className="menu-surface needs-bell-panel" role="dialog" aria-label={label}>
      {items.length === 0 ? <p className="needs-bell-empty">Nothing needs you.</p> : <ul>{items.map((item) => {
        const name = item.agent?.name ?? 'An employee'
        const kind = item.kind === 'question' ? 'Question' : item.kind === 'proposal' ? 'Proposal' : item.kind === 'failure' ? 'Stopped with an error' : item.kind === 'interrupted' ? 'Cut off by a restart' : item.kind === 'task' ? item.note ?? 'Needs you' : 'Approval'
        const age = waited(item.since, now)
        return <li key={item.id}>
          <button type="button" className={`needs-bell-row${item.kind === 'failure' ? ' failure' : ''}`} onClick={() => { close(false); if (item.taskId && onOpenTask) onOpenTask(item.taskId); else onOpen(item.sessionId) }} aria-label={`${name}: ${kind.toLowerCase()}, ${item.summary || 'open to read it'}. Open the ${item.kind === 'task' ? 'task' : item.permission ? 'request' : 'conversation'}.`}>
            {item.kind === 'failure' && <AlertCircle size={14} className="needs-bell-failure-icon" aria-hidden="true" />}
            <span className="needs-bell-copy"><strong title={item.summary}>{item.summary || 'Open request'}</strong><span>{name} · {kind}</span></span>
            {age && <time>{age}</time>}
            <ArrowUpRight size={12} aria-hidden="true" />
          </button>
        </li>
      })}</ul>}
    </section>}
  </div>
}
