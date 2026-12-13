import { useEffect, useMemo, useState } from 'react'
import { SquareTerminal } from 'lucide-react'
import type { Agent, Session } from '../types'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentLook } from '../blob/look'
import { agentColorHex } from './agentColor'
import { doingNowLabel } from './doingNow'
import type { LiveToolTarget } from './LiveToolView'
import { workingSince } from './workTimer'

/** A tool the daemon reports as in flight; the same states the status line treats as running. */
const RUNNING = ['running', 'pending', 'started']
/** States that mean a turn is actually moving. `waiting_permission` is not one: it is waiting on the owner. */
const MOVING = ['starting', 'working', 'cancelling']

type ToolRecord = Record<string, unknown> & { detail?: Record<string, unknown> | null }

export type RunningRow = {
  key: string
  sessionId: string
  toolId: string | null
  agentId: string | null
  title: string
  label: string
  /** Other steps of the same turn running at the same time. */
  more: number
  startedAt: number | null
}

const text = (value: unknown) => (typeof value === 'string' ? value.trim() : '')

/**
 * One row per conversation whose turn is live (issue #17). A tool step belongs to
 * its turn: a step still marked running in a conversation that is no longer
 * moving lost its end event, so it is not work and gets no row and no Stop.
 * A live turn shows its newest running step, how many more are running, and
 * the time since that step (or, before the first step, the turn) started.
 */
export function runningRows(sessions: readonly Session[]): RunningRow[] {
  const rows: RunningRow[] = []
  for (const session of sessions) {
    if (session.archived) continue
    const state = String(session.state ?? '').toLowerCase()
    const tools = (session.tools ?? []) as ToolRecord[]
    const running = tools.filter((tool) => RUNNING.includes(String(tool.state ?? '').toLowerCase()))
    // Waiting on the owner is still a live turn while one of its steps runs.
    const live = MOVING.includes(state) || (state === 'waiting_permission' && running.length > 0)
    if (!live) continue
    const title = session.title?.trim() || session.link?.topic?.trim() || 'Conversation'
    const stampOf = (tool: ToolRecord) => Date.parse(String(tool.startedAt ?? tool.createdAt ?? ''))
    const newest = running.reduce<ToolRecord | null>((best, tool) => (!best || (stampOf(tool) || 0) >= (stampOf(best) || 0) ? tool : best), null)
    // The shown step's own age; before the first step, the turn's start.
    const stepStart = newest ? stampOf(newest) : NaN
    const since = workingSince(session)
    const turnStart = since ? Date.parse(since) : NaN
    const sessionStart = Date.parse(String(session.updatedAt ?? session.createdAt ?? ''))
    const startedAt = Number.isFinite(stepStart) ? stepStart : Number.isFinite(turnStart) ? turnStart : Number.isFinite(sessionStart) ? sessionStart : null
    const more = running.length - 1
    rows.push({
      key: session.id,
      sessionId: session.id,
      toolId: newest ? text(newest.id) || null : null,
      agentId: session.agentId ?? null,
      title,
      // A turn can start before its first tool appears; say so rather than nothing.
      label: newest ? doingNowLabel(newest) : state === 'starting' ? 'Starting' : 'Working',
      more: Math.max(0, more),
      startedAt
    })
  }
  return rows.sort((a, b) => (a.startedAt ?? 0) - (b.startedAt ?? 0) || a.title.localeCompare(b.title))
}

function elapsed(from: number | null, now: number): string {
  if (from === null) return '—'
  const seconds = Math.max(0, Math.floor((now - from) / 1000))
  if (seconds < 60) return `${seconds}s`
  if (seconds < 3600) return `${Math.floor(seconds / 60)}m ${seconds % 60}s`
  return `${Math.floor(seconds / 3600)}h ${Math.floor((seconds % 3600) / 60)}m`
}

/**
 * The running work of every conversation: the command or step, how long it has
 * been going, and a Stop that cancels that conversation's turn (the same
 * `session.cancel` the Stop button uses).
 */
export function RunningNow({ sessions, agents, selectedId, onOpenSession, onStop, onWatchTool }: {
  sessions: readonly Session[]
  agents: readonly Agent[]
  selectedId: string | null
  onOpenSession?: (sessionId: string) => void
  onStop?: (sessionId: string) => void
  onWatchTool?: (target: LiveToolTarget) => void
}) {
  const [now, setNow] = useState(Date.now)
  const rows = useMemo(() => runningRows(sessions), [sessions])
  useEffect(() => {
    if (!rows.length) return
    const timer = window.setInterval(() => setNow(Date.now()), 1000)
    return () => window.clearInterval(timer)
  }, [rows.length])
  if (!rows.length) return null
  return <section className="running-now" aria-label="Running now">
    <div className="running-now-heading"><strong>Running now</strong><span>{rows.length}</span></div>
    <ul>{rows.map((row) => {
      const agent = agents.find((item) => item.id === row.agentId)
      const name = agent?.name ?? 'Teammate'
      const selected = selectedId === row.sessionId
      return <li key={row.key}>
        <div className={`running-now-row${selected ? ' active' : ''}`}>
          <button type="button" className="running-now-open" onClick={() => onOpenSession?.(row.sessionId)} title={`${name}: ${row.label}${row.more > 0 ? ` and ${row.more} more` : ''} — ${row.title}`} aria-label={`Open ${name}'s conversation, ${row.title}`}>
            {agent && <BlobCanvas decorative color={agentColorHex(agent.color)} size={22} mini mood="working" look={agentLook(agent)} label={name} />}
            <span className="running-now-copy">
              <span className="running-now-line"><strong>{row.label}</strong>{row.more > 0 && <span className="running-now-more"> · {row.more} more</span>}</span>
              <span className="running-now-sub"><span>{name} · {row.title}</span><time aria-label="Running for">{elapsed(row.startedAt, now)}</time></span>
            </span>
          </button>
          {onWatchTool && row.toolId && <button type="button" className="running-now-watch" aria-label={`Watch ${row.label} live in ${name}'s conversation`} title="Watch live in the terminal dock (read-only)" onClick={() => onWatchTool({ sessionId: row.sessionId, toolId: row.toolId!, label: row.label, agentName: name })}><SquareTerminal size={12} aria-hidden="true" /></button>}
          {onStop && <button type="button" className="running-now-stop" aria-label={`Stop ${row.label} in ${name}'s conversation`} title="Stop this turn" onClick={() => onStop(row.sessionId)}>Stop</button>}
        </div>
      </li>
    })}</ul>
  </section>
}
