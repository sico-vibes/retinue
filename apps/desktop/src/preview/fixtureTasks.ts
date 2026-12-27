// Preview-only task ledger. It mimics the daemon's task.* contract (drafts, dispatch -> started or queued, review) with in-memory
// data; it is not evidence of daemon behaviour. A started task "finishes its turn" after a few seconds so the review step can be seen.
import type { BoardTask, BoardTaskRun } from '../types'

type Notify = (type: string, payload: Record<string, unknown>) => void
type Fail = (code: string, message: string) => Error

const minutesAgo = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString()
const draft = (id: string, title: string, brief: string, estimateMinutes: number, ageMinutes: number): BoardTask => ({
  id, title, brief, doneGoal: '', reportBack: '', projectId: null, assigneeAgentId: null, supervisionPolicy: 'report_only', estimateMinutes, state: 'unassigned', version: 1,
  createdAt: minutesAgo(ageMinutes), updatedAt: minutesAgo(ageMinutes),
})
const assigned = (id: string, title: string, agent: string, state: BoardTask['state'], extra: Partial<BoardTask> = {}): BoardTask => ({
  id, title, brief: '', doneGoal: '', reportBack: '', projectId: null, assigneeAgentId: agent, supervisionPolicy: 'report_only', state, version: 3,
  createdAt: minutesAgo(90), updatedAt: minutesAgo(5), assignedAt: minutesAgo(40), ...extra,
})

const tasks: BoardTask[] = [
  draft('task-notes', 'Write release notes', 'Summarise what changed since the last release for the changelog.', 15, 12),
  draft('task-flaky', 'Fix flaky checkout test', 'The checkout test fails about one run in ten. Find the cause and fix it.', 20, 30),
  draft('task-churn', 'Summarise churn calls', 'Read the last five churn calls and list the common reasons.', 15, 45),
  draft('task-pricing', 'Update pricing page', 'Apply the new plan names to the pricing page copy.', 10, 70),
  draft('task-crm', 'Clean up CRM duplicates', '', 18, 95),
  assigned('task-release', 'Ship the pricing relaunch', 'agent-manager', 'running', { startedAt: minutesAgo(70), assignedAt: minutesAgo(72) }),
  assigned('task-refactor', 'Refactor auth module', 'agent-codex', 'running', { estimateMinutes: 30, startedAt: minutesAgo(12), assignedAt: minutesAgo(16), queuePosition: null, parentTaskId: 'task-release' }),
  assigned('task-stripe', 'Upgrade Stripe SDK', 'agent-codex', 'queued', { queuePosition: 0, assignedAt: minutesAgo(9), parentTaskId: 'task-release' }),
  assigned('task-competitor', 'Competitor scan', 'agent-claude', 'awaiting_review', { startedAt: minutesAgo(35), completedAt: minutesAgo(6), assignedAt: minutesAgo(38), parentTaskId: 'task-release' }),
  assigned('task-copy', 'Confirm the copy direction', 'agent-opencode', 'needs_you', { startedAt: minutesAgo(18), assignedAt: minutesAgo(20), parentTaskId: 'task-release' }),
  assigned('task-import', 'Import the old invoices', 'agent-codex', 'failed', { startedAt: minutesAgo(140), completedAt: minutesAgo(110), updatedAt: minutesAgo(110), assignedAt: minutesAgo(141) }),
  assigned('task-audit', 'Check the access rules', 'agent-claude', 'needs_you', { startedAt: minutesAgo(50), assignedAt: minutesAgo(52) }),
  assigned('task-lint', 'Fix lint warnings', 'agent-claude', 'done', { startedAt: minutesAgo(200), completedAt: minutesAgo(180), updatedAt: minutesAgo(180), assignedAt: minutesAgo(203) }),
  assigned('task-empty-cart', 'Redraw the empty cart page', 'agent-pololo', 'done', { startedAt: minutesAgo(150), completedAt: minutesAgo(118), updatedAt: minutesAgo(118), assignedAt: minutesAgo(152) }),
]
// ?task-held: the next task in line waits for its account's usage limit.
if (new URLSearchParams(location.search).has('task-held')) Object.assign(tasks.find((task) => task.id === 'task-stripe')!, { heldReason: 'usage_limit', heldUntil: new Date(Date.now() + 135 * 60_000).toISOString() })
// ?no-tasks: a board nobody has used yet.
if (new URLSearchParams(location.search).has('no-tasks')) tasks.length = 0
const run = (taskId: string, attempt: number, agentId: string, agentName: string, state: string, started: number | null, ended: number | null): BoardTaskRun => ({ id: `run-${taskId}-${attempt}`, taskId, attempt, sessionId: null, assigneeAgentId: agentId, assigneeAgentName: agentName, state, startedAt: started == null ? null : minutesAgo(started), endedAt: ended == null ? null : minutesAgo(ended) })
const runs: Record<string, BoardTaskRun[]> = {
  'task-release': [run('task-release', 1, 'agent-manager', 'Manager', 'running', 70, null)],
  'task-refactor': [run('task-refactor', 1, 'agent-codex', 'Codex', 'failed', 88, 80), run('task-refactor', 2, 'agent-codex', 'Codex', 'running', 12, null)],
  'task-competitor': [run('task-competitor', 1, 'agent-claude', 'Claude', 'awaiting_review', 35, 6)],
  'task-copy': [run('task-copy', 1, 'agent-opencode', 'OpenCode', 'needs_you', 18, null)],
  'task-import': [run('task-import', 1, 'agent-codex', 'Codex', 'failed', 140, 110)],
  'task-audit': [run('task-audit', 1, 'agent-claude', 'Claude', 'needs_you', 50, null)],
  'task-lint': [run('task-lint', 1, 'agent-claude', 'Claude', 'done', 200, 180)],
}
// Why each task stands where it does, as the daemon reports it: the newest attempt's state and code.
const CODES: Record<string, string> = { 'task-copy': 'question_pending', 'task-import': 'timeout', 'task-audit': 'usage_limit' }
for (const task of tasks) { const last = runs[task.id]?.at(-1); if (last) { last.errorCode = CODES[task.id] ?? null; task.latestRun = { id: last.id, attempt: last.attempt, state: String(last.state), errorCode: last.errorCode, sessionId: last.sessionId } } }
const bump = (task: BoardTask, patch: Partial<BoardTask>) => Object.assign(task, patch, { version: task.version + 1, updatedAt: new Date().toISOString() })
const PIXEL = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=='
/** The preview keeps no files: a staged path becomes an image record whose thumbnail is a one-pixel picture. */
function imagesFrom(params: Record<string, unknown>, existing: BoardTask | null): BoardTask['images'] {
  if (!Array.isArray(params.attachments)) return existing?.images ?? []
  return (params.attachments as Array<{ id?: string; name?: string }>).map((item, index) => item.id ? (existing?.images ?? []).find((image) => image.id === item.id) : { id: `image-${Date.now().toString(36)}-${index}`, name: item.name ?? 'image.png', mediaType: 'image/png', bytes: 1 }).filter((image): image is NonNullable<typeof image> => !!image)
}
/** A schedule's next occurrence: a one-time instant, or tomorrow at the cron's time (the preview is not a scheduler). */
function scheduleFields(params: Record<string, unknown>): Partial<BoardTask> {
  const schedule = params.schedule as BoardTask['schedule'] | undefined
  if (!schedule) return { schedule: null, scheduleAgentId: null, scheduleState: null, scheduleNextAt: null, scheduleLastOutcome: null }
  const next = schedule.kind === 'once' ? schedule.at : new Date(Date.now() + 86_400_000).toISOString()
  return { schedule, scheduleAgentId: (params.scheduleAgentId as string | null) ?? null, scheduleState: 'active', scheduleNextAt: next, scheduleLastOutcome: null }
}
const keys = new Map<string, Record<string, unknown>>()

export function handleFixtureTaskRpc(method: string, params: Record<string, unknown>, notify: Notify, fail: Fail): unknown {
  const find = () => tasks.find((task) => task.id === params.taskId)
  const need = () => { const task = find(); if (!task) throw fail('not_found', 'That task no longer exists.'); return task }
  const fresh = (task: BoardTask) => { if (typeof params.expectedVersion === 'number' && params.expectedVersion !== task.version) throw fail('conflict', 'This task changed. Reload the board and try again.'); return task }
  const publish = (task: BoardTask) => notify('task.changed', { task: { ...task } })
  switch (method) {
    case 'task.list': return { tasks: tasks.filter((task) => (!params.state || task.state === params.state) && (!params.assigneeAgentId || task.assigneeAgentId === params.assigneeAgentId)).map((task) => ({ ...task })) }
    case 'task.get': return { task: { ...need() } }
    case 'task.image': { const image = (need().images ?? []).find((item) => item.id === params.imageId); if (!image) throw fail('not_found', 'That image is not part of this task.'); return { id: image.id, name: image.name, mediaType: image.mediaType, dataUrl: PIXEL } }
    case 'task.runs': return { runs: (runs[String(params.taskId)] ?? []).map((run) => ({ ...run })) }
    case 'task.create': {
      const title = String(params.title ?? '').trim()
      if (!title) throw fail('invalid_argument', 'A task needs a title.')
      const task: BoardTask = { ...draft(`task-${Date.now().toString(36)}`, title, String(params.brief ?? ''), 0, 0), doneGoal: String(params.doneGoal ?? ''), reportBack: String(params.reportBack ?? ''), projectId: (params.projectId as string | null) ?? null, estimateMinutes: (params.estimateMinutes as number | null) ?? null, maxRuntimeSecs: (params.maxRuntimeSecs as number | undefined) ?? 1800, images: imagesFrom(params, null), ...scheduleFields(params) }
      tasks.unshift(task)
      publish(task)
      return { task: { ...task } }
    }
    case 'task.dispatch': {
      const task = fresh(need())
      if (task.scheduleState === 'active') throw fail('conflict', 'This task is scheduled. Set When to Now to start it yourself.')
      const agentId = String(params.assigneeAgentId ?? '')
      const key = String(params.idempotencyKey ?? '')
      const replay = keys.get(key)
      if (replay) return { ...replay, replayed: true }
      if (task.state !== 'unassigned') throw fail('conflict', 'Only a draft can be assigned.')
      const busy = tasks.some((item) => item.assigneeAgentId === agentId && item.state === 'running')
      const queued = tasks.filter((item) => item.assigneeAgentId === agentId && item.state === 'queued').length
      // ?task-limit is the daemon's own default of one task at a time; without it the preview allows three.
      const full = new URLSearchParams(location.search).has('task-limit') && tasks.some((item) => item.state === 'running')
      const started = !busy && !full
      bump(task, { assigneeAgentId: agentId, assignedAt: new Date().toISOString(), state: started ? 'running' : 'queued', queuePosition: started ? null : queued, startedAt: started ? new Date().toISOString() : null })
      const run: BoardTaskRun = { id: `run-${task.id}-1`, taskId: task.id, attempt: 1, sessionId: null, assigneeAgentId: agentId, assigneeAgentName: null, state: task.state, startedAt: task.startedAt ?? null }
      runs[task.id] = [run]
      publish(task)
      if (started) window.setTimeout(() => { if (task.state === 'running') { bump(task, { state: 'awaiting_review', completedAt: new Date().toISOString() }); publish(task) } }, 8000)
      const result = { task: { ...task }, run, disposition: started ? 'started' : 'queued', queuePosition: task.queuePosition ?? null, reason: started ? null : busy ? 'bot_busy' : 'global_limit', replayed: false }
      keys.set(key, result)
      return result
    }
    case 'task.unassign': {
      const task = fresh(need())
      if (task.state !== 'queued') throw fail('conflict', 'A running task must be stopped first.')
      bump(task, { assigneeAgentId: null, state: 'unassigned', queuePosition: null, assignedAt: null })
      publish(task)
      return { task: { ...task } }
    }
    case 'task.cancel': {
      const task = fresh(need())
      if (task.state === 'running') throw fail('conflict', 'A running task must be stopped first.')
      bump(task, { state: 'cancelled', queuePosition: null, completedAt: new Date().toISOString() })
      publish(task)
      return { task: { ...task } }
    }
    case 'task.stop': {
      const task = fresh(need())
      bump(task, { state: 'cancelled', completedAt: new Date().toISOString() })
      publish(task)
      return { task: { ...task } }
    }
    case 'task.review': {
      const task = fresh(need())
      const decision = String(params.decision)
      bump(task, { state: decision === 'done' ? 'done' : decision === 'not_done' ? 'failed' : 'awaiting_review', completedAt: new Date().toISOString() })
      publish(task)
      return { task: { ...task } }
    }
    case 'task.reorder': return { task: { ...fresh(need()) } }
    case 'task.update': {
      const task = fresh(need())
      if (task.state !== 'unassigned') throw fail('conflict', 'Only a draft can be edited.')
      for (const field of ['title', 'brief', 'doneGoal', 'reportBack', 'projectId', 'estimateMinutes', 'maxRuntimeSecs'] as const) if (field in params) (task as Record<string, unknown>)[field] = params[field]
      bump(task, { images: imagesFrom(params, task), ...('schedule' in params ? scheduleFields(params) : {}) })
      publish(task)
      return { task: { ...task } }
    }
    default: throw fail('unsupported', `The preview does not support ${method}.`)
  }
}
