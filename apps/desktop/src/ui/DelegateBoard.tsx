// The delegate board: unassigned drafts on the left, one lane per bot on the right. Drag a draft onto a bot to start it or queue it;
// the Assign menu on each draft is the keyboard route to the same single dispatch action.
import { useRef, useState, type PointerEvent as ReactPointerEvent } from 'react'
import { CalendarClock, ChevronDown, GripVertical, ListTodo } from 'lucide-react'
import type { Agent, BoardTask, Project } from '../types'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentLook } from '../blob/look'
import { agentColorHex } from './agentColor'
import { Select } from './Select'
import { checkBackLabel, taskStateLabel, SCHEDULE_OUTCOME_LABEL, draftTasks, finishedTasks, laneAvailability, laneTasks, assignableAgents, scheduleSummary, scheduledTasks } from './taskModel'
import { describeNextRun } from './automationSchedule'
import { useEntityNoun } from './vocabulary'
import { EmptyState } from './EmptyState'
import { RuntimeMark } from './providerBrand'

export interface DelegateBoardProps {
  tasks: readonly BoardTask[]
  agents: readonly Agent[]
  projects: readonly Project[]
  nowMs: number
  connected: boolean
  /** Task ids with a request in flight. */
  busy: ReadonlySet<string>
  runtimeName: (agent: Agent) => string
  /** The coding agent's provider id, for its logo in the Assign menu. */
  runtimeProvider?: (agent: Agent) => string | undefined
  onAssign: (task: BoardTask, agent: Agent) => void
  /** Professional mode: tasks go to a coding agent through the orchestrator. */
  professional?: boolean
  providers?: readonly { provider: string; name: string }[]
  orchestratorId?: string | null
  onAssignVia?: (task: BoardTask, provider: string) => void
  onOpen: (task: BoardTask) => void
}

export function DelegateBoard({ tasks, agents, projects, nowMs, connected, busy, runtimeName, runtimeProvider, onAssign, onOpen, professional = false, providers = [], orchestratorId = null, onAssignVia }: DelegateBoardProps) {
  const noun = useEntityNoun()
  const [dragId, setDragId] = useState<string | null>(null)
  const [overId, setOverId] = useState<string | null>(null)
  const [showFinished, setShowFinished] = useState(false)
  /** The card under the pointer: where it is, and whether it's following, flying home or landing. */
  const [card, setCard] = useState<{ x: number; y: number; width: number; phase: 'follow' | 'home' | 'land' } | null>(null)
  const gesture = useRef<{ taskId: string; pointerId: number; x: number; y: number; dragging: boolean; offsetX: number; offsetY: number; left: number; top: number; width: number } | null>(null)
  const settle = useRef<number | null>(null)
  const suppressClick = useRef(false)
  const everyone = assignableAgents(agents).slice().sort((a, b) => a.sortOrder - b.sortOrder)
  // Professional mode shows one lane, the orchestrator's, and never names an employee.
  const bots = professional ? agents.filter((agent) => agent.id === orchestratorId) : everyone
  const drafts = draftTasks(tasks)
  const scheduled = scheduledTasks(tasks)
  const finished = finishedTasks(tasks)
  const projectName = (id: string | null) => projects.find((project) => project.id === id)?.name ?? null
  const dragging = dragId ? tasks.find((task) => task.id === dragId && task.state === 'unassigned') ?? null : null
  // Each choice carries its coding agent's logo, as the model menus do (owner, 29 November 2026).
  const assignOptions = professional
    ? providers.map((item) => ({ value: item.provider, label: item.name, provider: item.provider }))
    : bots.map((agent) => ({ value: agent.id, label: agent.name, provider: runtimeProvider?.(agent) }))

  const botAt = (x: number, y: number) => document.elementFromPoint(x, y)?.closest<HTMLElement>('.delegate-lane[data-agent-id]')?.dataset.agentId ?? null
  const stopSettle = () => { if (settle.current !== null) window.clearTimeout(settle.current); settle.current = null }
  const clearDrag = () => { stopSettle(); gesture.current = null; setDragId(null); setOverId(null); setCard(null) }
  const beginDrag = (event: ReactPointerEvent<HTMLButtonElement>, task: BoardTask) => {
    if (event.button !== 0 || !connected || busy.has(task.id) || professional) return
    suppressClick.current = false
    stopSettle()
    setDragId(null)
    setCard(null)
    const rect = event.currentTarget.closest('.delegate-draft')?.getBoundingClientRect() ?? event.currentTarget.getBoundingClientRect()
    gesture.current = { taskId: task.id, pointerId: event.pointerId, x: event.clientX, y: event.clientY, dragging: false, offsetX: event.clientX - rect.left, offsetY: event.clientY - rect.top, left: rect.left, top: rect.top, width: rect.width }
    event.currentTarget.setPointerCapture(event.pointerId)
  }
  const moveDrag = (event: ReactPointerEvent<HTMLButtonElement>) => {
    const current = gesture.current
    if (!current || current.pointerId !== event.pointerId) return
    if (!current.dragging && Math.hypot(event.clientX - current.x, event.clientY - current.y) < 6) return
    current.dragging = true
    suppressClick.current = true
    event.preventDefault()
    setDragId(current.taskId)
    setCard({ x: event.clientX - current.offsetX, y: event.clientY - current.offsetY, width: current.width, phase: 'follow' })
    setOverId(botAt(event.clientX, event.clientY))
  }
  const finishDrag = (event: ReactPointerEvent<HTMLButtonElement>) => {
    const current = gesture.current
    if (!current || current.pointerId !== event.pointerId) return
    const agentId = current.dragging ? botAt(event.clientX, event.clientY) : null
    const task = tasks.find((item) => item.id === current.taskId && item.state === 'unassigned')
    const agent = bots.find((item) => item.id === agentId)
    suppressClick.current = current.dragging
    const dropping = !!(current.dragging && connected && task && agent && !busy.has(task.id))
    gesture.current = null
    setOverId(null)
    // A card that lands shrinks away over its bot; one dropped anywhere else flies back to its place.
    if (current.dragging) {
      setCard((value) => value && (dropping ? { ...value, phase: 'land' } : { ...value, x: current.left, y: current.top, phase: 'home' }))
      settle.current = window.setTimeout(() => { settle.current = null; setDragId(null); setCard(null) }, dropping ? 140 : 200)
    } else clearDrag()
    if (event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId)
    if (current.dragging) {
      event.preventDefault()
      window.setTimeout(() => { suppressClick.current = false }, 0)
      if (dropping && task && agent) onAssign(task, agent)
    }
  }

  const meta = (task: BoardTask) => [projectName(task.projectId), task.estimateMinutes ? `about ${task.estimateMinutes} min` : null, task.images?.length ? `${task.images.length} image${task.images.length === 1 ? '' : 's'}` : null, task.scheduleState === 'missed' ? 'Missed its time' : null, checkBackLabel(task, nowMs, describeNextRun)].filter(Boolean).join(' · ')

  return <div className="delegate-board">
    {dragging && card && <div className={`delegate-draft delegate-drag-card ${card.phase}`} style={{ width: card.width, transform: `translate3d(${card.x}px, ${card.y}px, 0)` }} aria-hidden="true">
      <span className="delegate-draft-main"><GripVertical size={14} className="delegate-grip" aria-hidden="true" /><span className="delegate-draft-text"><strong>{dragging.title}</strong>{meta(dragging) && <small>{meta(dragging)}</small>}</span></span>
      <span className="delegate-drag-assign">Assign<ChevronDown size={13} aria-hidden="true" /></span>
    </div>}
    <section className="delegate-backlog" aria-labelledby="delegate-backlog-title">
      <header className="delegate-head"><h2 id="delegate-backlog-title">Unassigned</h2><span className="delegate-count">{drafts.length}</span></header>
      {drafts.length === 0
        ? <EmptyState icon={ListTodo}>No drafts. Ask your CEO to plan some work, or add a task.</EmptyState>
        : <ul className="delegate-list">{drafts.map((task) => <li key={task.id}>
          <article className={`delegate-draft${dragId === task.id ? ' dragging' : ''}${busy.has(task.id) ? ' busy' : ''}`} draggable={false}
            onDragStart={(event) => { setDragId(task.id); event.dataTransfer.effectAllowed = 'move'; event.dataTransfer.setData('text/plain', task.id) }}
            onDragEnd={() => { setDragId(null); setOverId(null) }}>
            <button type="button" className="delegate-draft-main"
              onPointerDown={(event) => beginDrag(event, task)} onPointerMove={moveDrag} onPointerUp={finishDrag}
              onPointerCancel={clearDrag} onLostPointerCapture={() => { if (gesture.current) clearDrag() }}
              onClick={() => { if (suppressClick.current) { suppressClick.current = false; return }; onOpen(task) }}>
              <GripVertical size={14} className="delegate-grip" aria-hidden="true" />
              <span className="delegate-draft-text"><strong>{task.title}</strong>{meta(task) && <small>{meta(task)}</small>}</span>
            </button>
            <Select className="delegate-assign" ariaLabel={`Assign ${task.title}`} variant="muted" value="" placeholder="Assign to…" triggerLabel="Assign" disabled={!connected || busy.has(task.id) || bots.length === 0} options={assignOptions}
              onChange={(value) => { if (professional) { onAssignVia?.(task, value); return } const agent = bots.find((item) => item.id === value); if (agent) onAssign(task, agent) }} />
          </article>
        </li>)}</ul>}
      {scheduled.length > 0 && <div className="delegate-scheduled">
        <header className="delegate-head"><h2>Scheduled</h2><span className="delegate-count">{scheduled.length}</span></header>
        <ul className="delegate-list">{scheduled.map((task) => <li key={task.id}>
          <button type="button" className="delegate-scheduled-card" onClick={() => onOpen(task)}>
            <CalendarClock size={14} className="delegate-grip" aria-hidden="true" />
            <span className="delegate-draft-text"><strong>{task.title}</strong><small>{scheduleSummary(task, agents)}</small><small>{task.scheduleNextAt ? `Next run ${describeNextRun(task.scheduleNextAt, nowMs)}` : ''}{task.scheduleLastOutcome ? `${task.scheduleNextAt ? ' · ' : ''}Last: ${SCHEDULE_OUTCOME_LABEL[task.scheduleLastOutcome] ?? task.scheduleLastOutcome}` : ''}</small></span>
          </button>
        </li>)}</ul>
      </div>}
      {finished.length > 0 && <div className="delegate-finished">
        <button type="button" className="delegate-finished-toggle" aria-expanded={showFinished} onClick={() => setShowFinished((open) => !open)}><ChevronDown size={14} aria-hidden="true" className={showFinished ? 'open' : ''} />Finished<span className="delegate-count">{finished.length}</span></button>
        {showFinished && <ul className="delegate-list compact">{finished.map((task) => <li key={task.id}><button type="button" className={`delegate-done tone-${task.state}`} onClick={() => onOpen(task)}><span className="delegate-dot" aria-hidden="true" /><span className="delegate-done-title">{task.title}</span><small>{taskStateLabel(task)}</small></button></li>)}</ul>}
      </div>}
    </section>

    <section className="delegate-bots" aria-labelledby="delegate-bots-title">
      <header className="delegate-head"><h2 id="delegate-bots-title">{professional ? 'Orchestrator' : 'Employees'}</h2><span className="delegate-hint">{professional ? 'Pick a coding agent on a task. The orchestrator runs it as a subagent and reports back.' : dragging ? `Drop on an ${noun} to start the task or queue it` : `Drag a task onto an ${noun}`}</span></header>
      {bots.length === 0 ? <p className="delegate-empty">Create an {noun} first, then give it work here.</p> : <ul className="delegate-lanes">{bots.map((agent) => {
        const lane = laneTasks(tasks, agent.id)
        const availability = laneAvailability(lane, nowMs)
        const over = overId === agent.id
        return <li key={agent.id}>
          <section className={`delegate-lane${over ? ' over' : ''}`} data-agent-id={agent.id} aria-label={`${agent.name}, ${availability.label}`}
            onDragOver={(event) => { if (!dragging) return; event.preventDefault(); event.dataTransfer.dropEffect = 'move'; if (overId !== agent.id) setOverId(agent.id) }}
            onDragLeave={(event) => { if (!event.currentTarget.contains(event.relatedTarget as Node | null) && overId === agent.id) setOverId(null) }}
            onDrop={(event) => { event.preventDefault(); const id = event.dataTransfer.getData('text/plain') || dragId; setDragId(null); setOverId(null); const task = tasks.find((item) => item.id === id && item.state === 'unassigned'); if (task) onAssign(task, agent) }}>
            <header className="delegate-lane-head">
              {professional ? <span className="delegate-face" aria-hidden="true"><RuntimeMark provider={runtimeProvider?.(agent)} size={22} /></span> : <span className="delegate-face" aria-hidden="true"><BlobCanvas decorative color={agentColorHex(agent.color)} size={28} mood={lane.some((task) => task.state === 'running') ? 'working' : 'idle'} look={agentLook(agent)} label={agent.name} /></span>}
              <span className="delegate-lane-name"><strong>{professional ? 'Orchestrator' : agent.name}</strong>{professional ? <small>{runtimeName(agent)}</small> : runtimeName(agent).toLowerCase() !== agent.name.trim().toLowerCase() && <small>{runtimeName(agent)}</small>}</span>
              <span className="delegate-badges"><span className={`delegate-availability tone-${availability.tone}`}>{availability.label}</span>{availability.queued > 0 && <span className="delegate-availability">{availability.queued} queued</span>}</span>
            </header>
            {lane.length > 0 && <ul className="delegate-chips">{lane.map((task) => <li key={task.id}><button type="button" className={`delegate-chip tone-${task.state}`} onClick={() => onOpen(task)}><span className="delegate-dot" aria-hidden="true" /><span className="delegate-chip-title">{task.title}</span><small>{task.state === 'queued' && task.queuePosition != null ? `Queued ${task.queuePosition + 1}` : checkBackLabel(task, nowMs, describeNextRun) ?? taskStateLabel(task)}</small></button></li>)}</ul>}
          </section>
        </li>
      })}</ul>}
    </section>
  </div>
}
