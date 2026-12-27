// Tasks: durable work you hand to a bot. The daemon owns every state; this page shows the board and sends the owner's actions.
import { useEffect, useMemo, useRef, useState } from 'react'
import { providerBrand } from './providerBrand'
import { Plus, X } from 'lucide-react'
import type { Agent, BoardTask, BoardTaskRun, PermissionRequest, Project, Runtime, Session } from '../types'
import { TaskTimeline } from './TaskTimeline'
import { rpcFailure } from '../executionContract'
import { DelegateBoard } from './DelegateBoard'
import { useDialogAccessibility, useDialogEntered } from './dialogFocus'
import { Select } from './Select'
import { SafeMarkdown } from './SafeMarkdown'
import { FlairBanner } from './FlairBanner'
import { openSafeLink } from './openSafeLink'
import { TaskForm } from './TaskForm'
import { employeeWork } from './employeeWork'
import { formatDayTime } from './clock'
import { Button, LoadError, Page, Segments, StatusWord } from './parts'
import { usePageFrame } from './pageFrame'
import { LoadingBlock } from './Skeleton'
import { rpc } from '../tauri'
import { TaskImageStrip } from './TaskImageStrip'
import { SCHEDULE_OUTCOME_LABEL, taskStateLabel, assignableAgents, dispatchMessage, elapsedLabel, heldNote, linePlace, newIdempotencyKey, nextStep, runReason, scheduleSummary, taskLimits, waitsForLimit, type TaskLimits } from './taskModel'
import { useTasks, type TaskInput } from './useTasks'
import './tasks.css'
import { useWorkMode } from './workMode'
import { runtimeUsable } from './rosterSelectors'

export interface TasksViewProps {
  agents: readonly Agent[]
  projects: readonly Project[]
  runtimes: readonly Runtime[]
  /** The window's own conversations and open requests; null until they are read. */
  sessions: readonly Session[] | null
  permissions: readonly PermissionRequest[]
  connected: boolean
  onBack: () => void
  onOpenSession: (sessionId: string) => void
  /** Opens with a new task already written to this employee. */
  newTaskFor?: string | null
  /** The task to show, when something else opened the page for it. */
  openTask?: { id: string } | null
  /** Opens a conversation with its changes already on screen. */
  onReviewChanges?: (sessionId: string) => void
}

export function TasksView({ agents, projects, runtimes, sessions, permissions, connected, onBack, onOpenSession, newTaskFor = null, openTask: asked = null, onReviewChanges }: TasksViewProps) {
  const board = useTasks(true, connected)
  const [nowMs, setNowMs] = useState(() => Date.now())
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set())
  const [notice, setNotice] = useState<{ tone: 'ok' | 'bad'; text: string } | null>(null)
  const [creating, setCreating] = useState<{ agentId?: string } | null>(() => newTaskFor ? { agentId: newTaskFor } : null)
  const [openId, setOpenId] = useState<string | null>(asked?.id ?? null)
  useEffect(() => { if (asked) setOpenId(asked.id) }, [asked])
  const [view, setView] = useState<'board' | 'timeline'>('board')
  const [runsByTask, setRunsByTask] = useState<Record<string, BoardTaskRun[]>>({})
  const runsKey = board.tasks.filter((task) => task.assigneeAgentId).map((task) => `${task.id}:${task.version}`).join(',')
  useEffect(() => {
    if (view !== 'timeline') return
    let live = true
    void Promise.all(board.tasks.filter((task) => task.assigneeAgentId).map(async (task) => [task.id, await board.runs(task.id).catch(() => [] as BoardTaskRun[])] as const)).then((entries) => { if (live) setRunsByTask(Object.fromEntries(entries)) })
    return () => { live = false }
  }, [view, runsKey]) // eslint-disable-line react-hooks/exhaustive-deps
  // What everyone is doing comes from the live conversations and open cards as well as from the board.
  const work = (agentId: string) => { const now = employeeWork(agentId, { sessions: sessions ?? [], permissions, tasks: board.tasks, nowMs }); return now.status === 'free' && !sessions ? null : now }
  const frame = usePageFrame(onBack)
  useEffect(() => { const timer = window.setInterval(() => setNowMs(Date.now()), 30_000); return () => window.clearInterval(timer) }, [])
  const mark = (id: string, on: boolean) => setBusy((current) => { const next = new Set(current); if (on) next.add(id); else next.delete(id); return next })
  const runtimeName = (agent: Agent) => { const runtime = runtimes.find((item) => item.id === agent.runtimeId); return [runtime?.displayName ?? (runtime?.provider ? providerBrand(runtime.provider).name : agent.runtimeId), agent.model].filter(Boolean).join(' · ') }

  const assign = async (task: BoardTask, agent: Agent) => {
    mark(task.id, true)
    setNotice(null)
    // The card shows "Starting" on the bot's lane at once; the daemon's own row
    // arrives with the reply and replaces it, and a refusal reloads the board and
    // shows the reason.
    board.optimisticDispatch(task, agent.id)
    try {
      const result = await board.dispatch(task, agent.id, newIdempotencyKey(task.id))
      setNotice({ tone: 'ok', text: dispatchMessage(result.disposition, agent.name, result.queuePosition, result.reason) })
    } catch (reason) {
      setNotice({ tone: 'bad', text: rpcFailure(reason).message })
      void board.reload()
    } finally { mark(task.id, false) }
  }

  // Professional mode (owner, 29 November 2026): a task goes to a coding agent through the orchestrator, which runs it as a
  // subagent in its own conversation. Employees mode keeps giving it straight to an employee.
  const professional = useWorkMode() === 'professional'
  const orchestrator = agents.find((agent) => agent.systemRole === 'manager' && !agent.archived) ?? null
  const providers = [...new Map(runtimes.filter((runtime) => runtimeUsable(runtime)).map((runtime) => [runtime.provider, { provider: runtime.provider, name: runtime.displayName ?? providerBrand(runtime.provider).name }])).values()]
  const assignVia = async (task: BoardTask, provider: string) => {
    if (!orchestrator) { setNotice({ tone: 'bad', text: 'Set up the orchestrator first: tasks in Professional mode go through it.' }); return }
    const name = providerBrand(provider).name
    mark(task.id, true)
    setNotice(null)
    board.optimisticDispatch(task, orchestrator.id)
    try {
      const result = await board.dispatch(task, orchestrator.id, newIdempotencyKey(task.id), provider)
      setNotice({ tone: 'ok', text: result.disposition === 'queued' ? `Queued for the orchestrator, to run on ${name}.` : `Sent to the orchestrator, which runs it on ${name}.` })
    } catch (reason) {
      setNotice({ tone: 'bad', text: rpcFailure(reason).message })
      void board.reload()
    } finally { mark(task.id, false) }
  }

  // Read again each time a form opens, so it never promises a start the daemon will queue. Unread, it promises nothing.
  const [limits, setLimits] = useState<TaskLimits | null>(null)
  const formOpen = !!creating || !!openId
  useEffect(() => {
    if (!formOpen || !connected) return
    let live = true
    rpc<Record<string, unknown>>('settings.get').then((settings) => { if (live) setLimits(taskLimits(settings ?? {})) }, () => { if (live) setLimits(null) })
    return () => { live = false }
  }, [formOpen, connected])
  const running = board.tasks.filter((task) => task.state === 'running').length
  const startsNote = (agent: Agent) => {
    const doing = work(agent.id)
    if (limits?.paused) return 'Tasks are paused. This waits until you resume them.'
    if (doing && (doing.status === 'working' || doing.queued > 0)) return `${agent.name} is busy. This waits in line${doing.queued ? ` behind ${doing.queued} other${doing.queued === 1 ? '' : 's'}` : ' and starts when it is free'}.`
    if (limits && running >= limits.atOnce) return `The task limit is reached, with ${running} running. This waits for a free slot.`
    if (limits && (!doing || doing.status === 'free')) return `${agent.name} is free and starts at once.`
    return null
  }
  const openTask = board.tasks.find((task) => task.id === openId) ?? null

  return <div {...frame} className="tasks-page">
    <div className="tasks-scroll"><Page title="Tasks" className="tasks-column" actions={<>
      <Segments label="View" value={view} onChange={setView} options={[{ value: 'board', label: 'Board' }, { value: 'timeline', label: 'Timeline' }]} />
      <Button tone="primary" className="tasks-new" icon={<Plus size={14} aria-hidden="true" />} disabled={!connected} onClick={() => setCreating({})}>New task</Button>
    </>}>
      <FlairBanner id="tasks-board" drawing="board" tone="green" eyebrow="Tasks" title="Hand work out, watch it land" description="Drag a task onto an employee. Each one opens its own conversation and comes back for your review." />
      {board.error && <LoadError title="The tasks could not be read" detail={board.error} onRetry={() => void board.reload()} />}
      <div className="tasks-notice" role="status" aria-live="polite">{notice && <span className={`tasks-notice-text ${notice.tone}`}>{notice.text}</span>}</div>
      {!connected && !board.loaded ? <p className="tasks-loading" role="status">Connect to the local runtime to load tasks.</p> : !board.loaded && !board.error ? <LoadingBlock label="Loading tasks" lines={4} /> : view === 'timeline' ? <TaskTimeline tasks={board.tasks} runsByTask={runsByTask} agents={agents} nowMs={nowMs} onOpen={(task) => setOpenId(task.id)} /> : <DelegateBoard tasks={board.tasks} agents={agents} projects={projects} nowMs={nowMs} connected={connected} busy={busy} work={work} runtimeName={runtimeName} runtimeProvider={(agent) => runtimes.find((item) => item.id === agent.runtimeId)?.provider} professional={professional} providers={providers} orchestratorId={orchestrator?.id ?? null} onOpenSession={onOpenSession} limitedUntil={(sessionId) => sessions?.find((session) => session.id === sessionId)?.limitedUntil ?? null} onAssignVia={(task, provider) => void assignVia(task, provider)} onAssign={(task, agent) => void assign(task, agent)} onOpen={(task) => setOpenId(task.id)} />}
    </Page></div>
    {creating && <TaskFormDialog startsNote={startsNote} task={null} agentId={creating.agentId} agents={agents} projects={projects} connected={connected} loadImage={board.image} onClose={() => setCreating(null)} onSave={async (input, start) => { const created = await board.create(input); setCreating(null); if (start) await assign(created, start) }} />}
    {openTask && <TaskDialog startsNote={startsNote} task={openTask} agents={agents} projects={projects} connected={connected} nowMs={nowMs} onClose={() => setOpenId(null)} board={board} onOpenSession={onOpenSession} onReviewChanges={onReviewChanges} onAssign={assign} />}
  </div>
}

/** The create and edit dialog around the shared form. `save` returns once the task is stored (and started, when asked). */
function TaskFormDialog({ task, agentId, agents, projects, connected, loadImage, onClose, onSave, onDiscard, startsNote }: {
  startsNote?: (agent: Agent) => string | null
  task: BoardTask | null; agentId?: string; agents: readonly Agent[]; projects: readonly Project[]; connected: boolean
  loadImage: (taskId: string, imageId: string) => Promise<string>
  onClose: () => void; onSave: (input: TaskInput, start: Agent | null) => Promise<void>; onDiscard?: () => Promise<void>
}) {
  const entered = useDialogEntered()
  const { ref, close } = useDialogAccessibility(onClose)
  const headingId = task ? 'task-edit-title' : 'task-new-title'
  return <div className={`sheet-backdrop blob-dialog-backdrop ${entered ? 'is-entered' : ''}`} onPointerDown={(event) => { if (event.target === event.currentTarget) close() }}>
    <section ref={ref} className="blob-dialog task-dialog task-form-dialog" role="dialog" aria-modal="true" aria-labelledby={headingId} tabIndex={-1}>
      <TaskForm task={task} agentId={agentId} agents={agents} projects={projects} connected={connected} heading={task ? 'Edit task' : 'New task'} headingId={headingId} submitLabel={task ? 'Save' : 'Add task'} startLabel={task ? 'Save and start' : 'Add and start'}
        loadImage={loadImage} onCancel={close} onSubmit={onSave} onDiscard={onDiscard} startsNote={startsNote} />
    </section>
  </div>
}

type TaskDialogProps = {
  startsNote?: (agent: Agent) => string | null
  task: BoardTask; agents: readonly Agent[]; projects: readonly Project[]; connected: boolean; nowMs: number
  board: ReturnType<typeof useTasks>; onClose: () => void; onOpenSession: (sessionId: string) => void; onReviewChanges?: (sessionId: string) => void; onAssign: (task: BoardTask, agent: Agent) => Promise<void>
}

/** A draft opens in the editor (it is the only state the daemon lets the owner edit); anything else opens its details. */
function TaskDialog(props: TaskDialogProps) {
  const { task, agents, projects, connected, board, onClose, onAssign, startsNote } = props
  if (task.state !== 'unassigned') return <TaskDetailDialog {...props} />
  return <TaskFormDialog startsNote={startsNote} task={task} agents={agents} projects={projects} connected={connected} loadImage={board.image} onClose={onClose}
    onSave={async (input, start) => { const saved = await board.update(task, input); onClose(); if (start) await onAssign(saved, start) }}
    onDiscard={async () => { await board.act('task.cancel', task); onClose() }} />
}

type TaskResult = { state: 'none' | 'loading' | 'failed'; reply?: undefined; files: 0 } | { state: 'ready'; reply: string | null; files: number }
/** What the employee sent back: its last reply, and how many files its newest turn changed. */
function useTaskResult(sessionId: string | null, wanted: boolean): TaskResult {
  const [result, setResult] = useState<TaskResult>({ state: 'none', files: 0 })
  useEffect(() => {
    if (!sessionId || !wanted) { setResult({ state: 'none', files: 0 }); return }
    let live = true
    setResult({ state: 'loading', files: 0 })
    rpc<Session | { session?: Session }>('session.get', { sessionId }).then((raw) => {
      const session = (raw && 'session' in raw && raw.session ? raw.session : raw) as Session | undefined
      if (!live) return
      const reply = (session?.messages ?? []).filter((message) => message.role === 'assistant' && typeof message.content === 'string' && !!message.content.trim()).at(-1)
      const turnId = reply?.turnId
      const files = new Set((session?.files ?? []).filter((file) => !turnId || file.turnId === turnId).map((file) => String(file.path ?? '')).filter(Boolean))
      setResult(session?.id ? { state: 'ready', reply: typeof reply?.content === 'string' ? reply.content.trim() : null, files: files.size } : { state: 'failed', files: 0 })
    }, () => { if (live) setResult({ state: 'failed', files: 0 }) })
    return () => { live = false }
  }, [sessionId, wanted])
  return result
}

function TaskDetailDialog({ task, agents, projects, connected, nowMs, board, onClose, onOpenSession, onReviewChanges, onAssign }: {
  task: BoardTask; agents: readonly Agent[]; projects: readonly Project[]; connected: boolean; nowMs: number
  board: ReturnType<typeof useTasks>; onClose: () => void; onOpenSession: (sessionId: string) => void; onReviewChanges?: (sessionId: string) => void; onAssign: (task: BoardTask, agent: Agent) => Promise<void>
}) {
  const entered = useDialogEntered()
  const { ref, close } = useDialogAccessibility(onClose)
  const [runs, setRuns] = useState<BoardTaskRun[]>([])
  const [failure, setFailure] = useState<string | null>(null)
  const [working, setWorking] = useState(false)
  const assignee = agents.find((agent) => agent.id === task.assigneeAgentId)
  const project = projects.find((item) => item.id === task.projectId)
  useEffect(() => { let live = true; void board.runs(task.id).then((list) => { if (live) setRuns(list) }).catch(() => undefined); return () => { live = false } }, [task.id, task.version]) // eslint-disable-line react-hooks/exhaustive-deps
  const latest = useMemo(() => runs.slice().sort((a, b) => b.attempt - a.attempt)[0] ?? null, [runs])
  const runWith = useWorkMode() === 'professional' ? 'Run with' : 'Employee'
  const run = async (action: () => Promise<unknown>) => { setWorking(true); setFailure(null); try { await action() } catch (reason) { setFailure(rpcFailure(reason).message) } finally { setWorking(false) } }
  const when = (value?: string | null) => value ? formatDayTime(value, nowMs) : null
  const result = useTaskResult(latest?.sessionId ?? null, task.state === 'awaiting_review' || task.state === 'needs_you' || task.state === 'done' || task.state === 'failed')
  const [sendingBack, setSendingBack] = useState(false)
  const [message, setMessage] = useState('')
  const delivered = useRef<string | null>(null)
  const sendBack = () => run(async () => {
    const text = message.trim()
    if (!text || !latest?.sessionId) return
    // The message goes first: if the conversation refuses it, the task keeps its place in review.
    // A retry after the review failed does not send the same words twice.
    // The message puts the task back to work, which moves its version on, so the note goes with the version it has now.
    if (delivered.current !== text) { await rpc('session.prompt', { sessionId: latest.sessionId, text }); delivered.current = text }
    const now = await rpc<{ task?: BoardTask }>('task.get', { taskId: task.id })
    await board.review(now?.task ?? task, latest.id, 'needs_changes', text)
    onClose()
  })
  const took = task.startedAt ? elapsedLabel(task.startedAt, task.completedAt, nowMs) : null
  const state = task.state
  const limitWait = waitsForLimit(task)
  // Only a run with nothing left to answer is tried again; a question or permission is answered in its conversation.
  const canRetry = state === 'failed' || state === 'awaiting_review' || (state === 'needs_you' && nextStep(task).action !== 'answer')
  const others = assignableAgents(agents).filter((agent) => agent.id !== task.assigneeAgentId)
  const first = board.tasks.find((item) => item.state === 'queued' && item.assigneeAgentId === task.assigneeAgentId && item.queuePosition === 0)
  const held = heldNote(task, nowMs)
  const reason = held ? `${held}. It starts by itself when the limit ends.`
    : state === 'queued' ? `${linePlace(task.queuePosition)}${assignee ? ` for ${assignee.name}` : ''}.`
    : limitWait ? 'It reached its usage limit and goes on by itself when the limit ends.'
    : state === 'needs_you' || (state === 'failed' && task.latestRun?.errorCode) ? `${nextStep(task).reason}.${task.latestRun?.errorCode === 'restart_ambiguous' ? ' Open the conversation to see how far it got, then send a message to go on.' : ''}`
    : null
  return <div className={`sheet-backdrop blob-dialog-backdrop ${entered ? 'is-entered' : ''}`} onPointerDown={(event) => { if (event.target === event.currentTarget) close() }}>
    <section ref={ref} className="blob-dialog task-dialog task-detail-dialog" role="dialog" aria-modal="true" aria-labelledby="task-detail-title" tabIndex={-1}>
      <header className="task-dialog-head"><h2 id="task-detail-title">{task.title}</h2>{state === 'needs_you' ? <StatusWord status={limitWait ? 'limited' : 'needs-you'} /> : <span className={`task-state tone-${state}`}>{taskStateLabel(task)}</span>}<button type="button" className="icon-button" aria-label="Close" onClick={close}><X size={16} aria-hidden="true" /></button></header>
      <div className="task-detail-content">
      {reason && <p className="task-reason">{reason}</p>}
      {result.state !== 'none' && <section className="task-text task-result"><h3>{assignee ? `${assignee.name}'s last reply` : 'Last reply'}</h3>
        {result.state === 'loading' ? <LoadingBlock label="Reading the reply" lines={2} variant="text" />
          : result.state === 'failed' ? <p className="task-hint">The reply could not be read. Open the conversation to see it.</p>
          : result.reply ? <div className="task-result-reply"><SafeMarkdown text={result.reply} onOpenLink={(url) => void openSafeLink(url)} /></div> : <p className="task-hint">There is no reply in this conversation yet.</p>}
        {result.state === 'ready' && result.files > 0 && latest?.sessionId && <button type="button" className="task-result-files" onClick={() => (onReviewChanges ?? onOpenSession)(latest.sessionId as string)}>{result.files === 1 ? '1 file changed' : `${result.files} files changed`}<span>Review</span></button>}
      </section>}
      {task.doneGoal && <section className="task-text"><h3>Done when</h3><SafeMarkdown text={task.doneGoal} onOpenLink={(url) => void openSafeLink(url)} /></section>}
      <dl className="task-facts">
        {assignee && <><dt>{runWith}</dt><dd>{assignee.name}</dd></>}
        {project && <><dt>Project</dt><dd>{project.name}</dd></>}
        {task.startedAt && <><dt>Started</dt><dd>{when(task.startedAt)}</dd></>}
        {took && <><dt>{task.completedAt ? 'Took' : 'Running for'}</dt><dd>{took}</dd></>}
        {task.estimateMinutes ? <><dt>Estimate</dt><dd>about {task.estimateMinutes} min</dd></> : null}
        {task.maxRuntimeSecs ? <><dt>Time limit</dt><dd>{Math.round(task.maxRuntimeSecs / 60)} min</dd></> : null}
        {task.unattended && <><dt>Started by</dt><dd>A schedule</dd></>}
        {task.schedule && <><dt>Schedule</dt><dd>{scheduleSummary(task, agents)}{task.scheduleLastOutcome ? ` · ${SCHEDULE_OUTCOME_LABEL[task.scheduleLastOutcome] ?? task.scheduleLastOutcome}` : ''}</dd></>}
      </dl>
      {task.brief && <section className="task-text"><h3>What needs doing</h3><SafeMarkdown text={task.brief} onOpenLink={(url) => void openSafeLink(url)} /></section>}
      {task.reportBack && <section className="task-text"><h3>Report back</h3><SafeMarkdown text={task.reportBack} onOpenLink={(url) => void openSafeLink(url)} /></section>}
      {!!task.images?.length && <section className="task-text"><h3>Images</h3><TaskImageStrip taskId={task.id} images={task.images} load={board.image} /></section>}
      {runs.length > 1 && <ul className="task-runs" aria-label="Attempts">{runs.slice().sort((a, b) => b.attempt - a.attempt).map((item) => <li key={item.id}>
        <span>Attempt {item.attempt}</span><span>{item.assigneeAgentName ?? 'Employee'}</span>
        <span className="task-run-how">{[runReason(item), elapsedLabel(item.startedAt, item.endedAt, nowMs)].filter(Boolean).join(' · ')}</span>
        {item.sessionId && item.id !== latest?.id && <button type="button" className="link-btn" aria-label={`Open attempt ${item.attempt}`} onClick={() => onOpenSession(item.sessionId as string)}>Open</button>}
        {item.decision?.reviewer === 'owner' && item.decision.summary && <span className="task-run-note">{item.decision.summary}</span>}
      </li>)}</ul>}
      {failure && <p className="tasks-problem" role="alert">{failure}</p>}
      </div>
      {sendingBack ? <form className="blob-dialog-actions task-actions task-send-back" onSubmit={(event) => { event.preventDefault(); void sendBack() }}>
        <label className="blob-field"><span>What should {assignee?.name ?? 'the employee'} change?</span><textarea autoFocus rows={3} maxLength={12000} value={message} placeholder="This is sent as your next message in the conversation." onChange={(event) => setMessage(event.target.value)} onKeyDown={(event) => { if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) { event.preventDefault(); void sendBack() } }} /></label>
        <div className="task-action-buttons">
          <Button tone="quiet" disabled={working} className="task-close-undone" onClick={() => void run(async () => { await board.review(task, latest?.id ?? null, 'not_done', message.trim() || 'Marked not done by you.'); onClose() })}>Close as not done</Button>
          <Button disabled={working} onClick={() => setSendingBack(false)}>Cancel</Button>
          <Button type="submit" tone="primary" busy={working} disabled={!connected || !message.trim() || !latest?.sessionId}>Send back</Button>
        </div>
      </form> : <div className="blob-dialog-actions task-actions">
        {state === 'queued' && others.length > 0 && <Select ariaLabel="Move to" variant="muted" className="task-retry-select" align="left" disabled={!connected || working} value="" placeholder="Move to…" menuPlacement="top" options={others.map((agent) => ({ value: agent.id, label: agent.name }))} onChange={(value) => { const agent = agents.find((item) => item.id === value); if (agent) void run(async () => { const draft = await board.act('task.unassign', task); await onAssign(draft, agent); onClose() }) }} />}
        {canRetry && <Select ariaLabel="Try again with" variant="muted" className="task-retry-select" align="left" disabled={!connected || working} value="" placeholder="Try again with…" menuPlacement="top" options={assignableAgents(agents).map((agent) => ({ value: agent.id, label: agent.name }))} onChange={(value) => { const agent = agents.find((item) => item.id === value); if (agent) void run(async () => { await onAssign(task, agent); onClose() }) }} />}
        <div className="task-action-buttons">
        {latest?.sessionId && <Button onClick={() => onOpenSession(latest.sessionId as string)}>Open conversation</Button>}
        {state === 'queued' && first && first.id !== task.id && <Button disabled={working} onClick={() => void run(() => board.reorder(task, first.id))}>Do this next</Button>}
        {state === 'queued' && <><Button disabled={working} onClick={() => void run(() => board.act('task.unassign', task))}>Unassign</Button><Button disabled={working} onClick={() => void run(async () => { await board.act('task.cancel', task); onClose() })}>Cancel task</Button></>}
        {(state === 'running' || state === 'needs_you') && <Button disabled={working} onClick={() => void run(() => board.act('task.stop', task))}>Stop</Button>}
        {(state === 'awaiting_review' || (state === 'needs_you' && !limitWait)) && <><Button disabled={working} onClick={() => setSendingBack(true)}>Send back…</Button><Button tone="primary" disabled={working} onClick={() => void run(async () => { await board.review(task, latest?.id ?? null, 'done', 'Marked done by you.'); onClose() })}>Mark done</Button></>}
        </div>
      </div>}
    </section>
  </div>
}
