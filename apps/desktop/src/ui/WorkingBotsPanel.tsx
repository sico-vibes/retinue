import { useEffect, useState } from 'react'
import { ChevronRight } from 'lucide-react'
import type { Agent, BackgroundWork, Session } from '../types'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentLook } from '../blob/look'
import { agentColorHex } from './agentColor'
import { presentedSessionState } from './sessionOutcome'
import { isSideSession, isWaitingDelegation, sessionIsBusy } from './teamSelectors'
import { Collapse } from './Collapse'
import { usePeerIdentity } from './peerIdentity'
import { useWorkMode } from './workMode'
import { RunningNow } from './RunningNow'
import type { LiveToolTarget } from './LiveToolView'
import './workingBotsPanel.css'

/** Queued delivery notices are authoritative until a new message/turn arrives. */
export function taskStatus(session: Session): string {
  if (session.state === 'limited' || session.state === 'rate_limited') return 'Limited'
  if (session.state === 'waiting_permission') return 'Waiting for you'
  if (session.state === 'starting') return 'Starting'
  if (sessionIsBusy(session)) return 'Working'
  if (isWaitingDelegation(session.messages) || session.state === 'queued' || session.state === 'waiting') return 'Waiting'
  const last = session.turns?.at(-1)
  // A list row carries no turns or messages, so its outcome is not recorded yet.
  // Only the live states above are trustworthy from the row itself: everything
  // else waits for hydration instead of being shown as an active task.
  if (session.turns === undefined && session.messages === undefined) return 'Loading'
  if (session.state === 'cancelled' || last?.state === 'cancelled') return 'Cancelled'
  // Any finished turn that did not complete is a failure, whatever the provider called it.
  const settled = presentedSessionState(session)
  if (settled === 'error' || (last && last.state !== 'completed' && last.state !== 'working')) return 'Failed'
  if (last?.state === 'completed' || settled === 'completed' || session.messages?.some(m => m.role === 'assistant' && m.status !== 'streaming')) return 'Done'
  // A hydrated session with no recorded outcome is still in flight.
  return 'Waiting'
}

export function taskElapsed(session: Session, status: string, now: number): string {
  const start = Date.parse(String(session.createdAt ?? session.turns?.[0]?.createdAt ?? ''))
  const finished = ['Done', 'Failed', 'Cancelled'].includes(status)
  // Freeze on the turn's own completion time. A later rename or reaction must
  // not change how long a finished task took, so show a dash without it.
  const end = finished ? Date.parse(String(session.turns?.at(-1)?.completedAt ?? '')) : now
  if (!Number.isFinite(start) || !Number.isFinite(end)) return '—'
  const seconds = Math.max(0, Math.floor((end - start) / 1000))
  if (seconds < 60) return `${seconds}s`
  if (seconds < 3600) return `${Math.floor(seconds / 60)}m ${seconds % 60}s`
  return `${Math.floor(seconds / 3600)}h ${Math.floor(seconds % 3600 / 60)}m`
}

/** Global assigned tasks stay visible while the owner moves between bots. */
export function WorkingBotsPanel({ sessions, agents, selectedId, onOpen, selectedSessionId = null, onOpenSession, onStop, onWatchTool, background, onStopBackground }: { background?: Record<string, BackgroundWork[]>; onStopBackground?: (sessionId: string, id: string) => Promise<void>; sessions: readonly Session[]; agents: readonly Agent[]; selectedId: string | null; onOpen: (id: string) => void; selectedSessionId?: string | null; onOpenSession?: (id: string) => void; onStop?: (id: string) => void; onWatchTool?: (target: LiveToolTarget) => void }) {
  const [expanded, setExpanded] = useState(true)
  const [showFinished, setShowFinished] = useState(false)
  const [now, setNow] = useState(Date.now)
  const professional = useWorkMode() === 'professional'
  const tasks = sessions.filter(s => isSideSession(s) && !s.archived).map(session => ({ session, status: taskStatus(session) })).filter(t => t.status !== 'Loading')
  const active = tasks.filter(t => !['Done', 'Failed', 'Cancelled'].includes(t.status))
  const finished = tasks.filter(t => ['Done', 'Failed', 'Cancelled'].includes(t.status))
  useEffect(() => {
    if (!expanded || active.length === 0) return
    const timer = window.setInterval(() => setNow(Date.now()), 1000)
    return () => window.clearInterval(timer)
  }, [expanded, active.length])
  const running = <RunningNow sessions={sessions} agents={agents} selectedId={selectedSessionId} onOpenSession={onOpenSession} onStop={onStop} onWatchTool={onWatchTool} background={background} onStopBackground={onStopBackground} />
  if (!tasks.length) return running
  const row = ({ session, status }: typeof tasks[number]) => <TaskRow key={session.id} session={session} status={status} agent={agents.find(a => a.id === session.agentId)} selected={selectedId === session.id} now={now} onOpen={onOpen} />
  return <>{running}<section className="working-bots" aria-label="Working employees">
    {active.length > 0 && <button type="button" className="working-bots-heading" aria-expanded={expanded} onClick={() => setExpanded(v => !v)}><ChevronRight size={12} className={expanded ? 'open' : ''} aria-hidden="true" /><strong>{professional ? 'Subagents' : 'Working employees'}</strong><span>{active.length}</span></button>}
    {(expanded || !active.length) && <>{active.length > 0 && <ul>{active.map(row)}</ul>}{finished.length > 0 && <div className="working-bots-finished"><button type="button" className="working-bots-finished-toggle" aria-expanded={showFinished} onClick={() => setShowFinished((value) => !value)}><ChevronRight size={12} aria-hidden="true" className={`fold-chevron${showFinished ? ' open' : ''}`} /><span>{finished.length} finished</span>{professional && <span className="working-bots-finished-hint">{finished.length === 1 ? 'subagent' : 'subagents'}</span>}</button><Collapse open={showFinished}><ul>{finished.map(row)}</ul></Collapse></div>}</>}
  </section></>
}

/** One assigned task. In Professional mode a teammate reads as its provider, with its logo, never a name or cartoon. */
function TaskRow({ session, status, agent, selected, now, onOpen }: { session: Session; status: string; agent: Agent | undefined; selected: boolean; now: number; onOpen: (id: string) => void }) {
  const peer = usePeerIdentity(agent, agent?.name ?? 'Teammate')
  const title = session.link?.topic?.trim() || session.title?.trim() || 'Assigned task'
  return <li><button type="button" data-task-id={session.id} className={`working-bot-row${selected ? ' active' : ''}`} aria-current={selected ? 'page' : undefined} onClick={() => onOpen(session.id)} title={`${peer.name}: ${title}`}>
    {peer.professional ? peer.logo(22) : agent && <BlobCanvas decorative color={agentColorHex(agent.color)} size={22} mini mood="idle" look={agentLook(agent)} label={peer.name} />}
    <span className="working-bot-copy"><span className="working-bot-line"><strong>{peer.professional ? title : peer.name}</strong><span className="working-bot-status">{status}<span aria-hidden="true"> · </span><time aria-label="Elapsed time">{taskElapsed(session, status, now)}</time></span></span><span className="working-bot-title">{peer.professional ? peer.name : title}</span></span>
  </button></li>
}
