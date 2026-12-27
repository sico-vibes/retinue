// Pure helpers for the task board: labels, grouping and the honest "how long" text. Times come only from observed timestamps.
import type { Agent, BoardTask, TaskScheduleOutcome, TaskState } from '../types'
import { describeSchedule } from './automationSchedule'
import { formatClock } from './clock'

export const TASK_STATE_LABEL: Record<string, string> = {
  claimed: 'Starting', ambiguous: 'Needs a look', unassigned: 'Draft', queued: 'Queued', running: 'Working', needs_you: 'Needs you', awaiting_review: 'Ready for review', done: 'Done', failed: 'Failed', cancelled: 'Cancelled',
}

/**
 * What to print for a task's state. A task the owner just dropped on a bot says
 * "Starting" until the daemon's own answer replaces it (`pendingDispatch`); the
 * stored state behind it is the one the board already knew.
 */
/** "Checking back in 3 h" while a bot's planned check is ahead and the task is idle (wave 2), else null. */
export function checkBackLabel(task: Pick<BoardTask, 'state' | 'nextCheckAt'>, nowMs: number, describe: (at: string, nowMs: number) => string): string | null {
  if (!task.nextCheckAt || task.state === 'running' || task.state === 'queued') return null
  const at = Date.parse(task.nextCheckAt)
  if (!Number.isFinite(at) || at <= nowMs) return null
  return `Checking back ${describe(task.nextCheckAt, nowMs)}`
}

export function taskStateLabel(task: Pick<BoardTask, 'state' | 'pendingDispatch'>): string {
  if (task.pendingDispatch) return 'Starting'
  return TASK_STATE_LABEL[task.state] ?? task.state
}

/** Why an attempt stands where it does, in the owner's words; the codes are the daemon's (`tasks.rs`). */
const RUN_REASON: Record<string, string> = {
  permission_pending: 'Asks permission', question_pending: 'Asked you a question', usage_limit: 'Waiting for its usage limit', limit_stopped: 'Reached its usage limit',
  gave_up: 'Stopped after 3 tries', retry_cancelled: 'Its retry was stopped', restart_ambiguous: 'Cut off when Retinue closed', timeout: 'Ran out of time', session_error: 'Could not start',
  bot_archived: 'Its employee is archived', provider_error: 'Its last turn failed', superseded: 'Replaced by the next attempt', unassigned: 'Taken back before it started',
}
export function runReason(run: { state: string; errorCode?: string | null }): string {
  if (run.errorCode && RUN_REASON[run.errorCode]) return RUN_REASON[run.errorCode]
  if (run.state === 'failed') return run.errorCode ? 'Could not finish' : 'Not accepted'
  return TASK_STATE_LABEL[run.state] ?? run.state
}

/** Waiting for a usage limit goes on by itself, so it is not a thing for the owner to do. */
export const waitsForLimit = (task: Pick<BoardTask, 'state' | 'latestRun'>) => task.state === 'needs_you' && task.latestRun?.errorCode === 'usage_limit'
const FAILED_SHOWN_MS = 24 * 3_600_000
/** A run that failed by itself (not one the owner closed) asks for a decision, for a day; after that it is only history. */
const failedLately = (task: BoardTask, nowMs: number) => task.state === 'failed' && !!task.latestRun?.errorCode && nowMs - Date.parse(task.completedAt ?? task.updatedAt) < FAILED_SHOWN_MS
export const needsOwner = (task: BoardTask, nowMs: number) => !task.pendingDispatch && (task.state === 'awaiting_review' || (task.state === 'needs_you' && !waitsForLimit(task)) || failedLately(task, nowMs))

const ATTENTION_ORDER: Record<string, number> = { needs_you: 0, awaiting_review: 1, failed: 2 }
/** Everything only the owner can move on, across all employees: questions first, then results, then failures; the longest wait first. */
export const attentionTasks = (tasks: readonly BoardTask[], nowMs: number) => tasks.filter((task) => needsOwner(task, nowMs))
  .sort((a, b) => (ATTENTION_ORDER[a.state] ?? 9) - (ATTENTION_ORDER[b.state] ?? 9) || a.updatedAt.localeCompare(b.updatedAt))

export type TaskNextStep = { reason: string; action: 'answer' | 'review' | 'open' | 'retry'; label: string }
/** The one thing to do next about a task that needs its owner. */
export function nextStep(task: BoardTask): TaskNextStep {
  const code = task.latestRun?.errorCode
  if (task.state === 'awaiting_review') return { reason: 'Ready for review', action: 'review', label: 'Review' }
  if (task.state === 'failed') return { reason: runReason(task.latestRun ?? { state: 'failed' }), action: 'retry', label: 'Try again' }
  if (code === 'question_pending' || code === 'permission_pending') return { reason: RUN_REASON[code], action: 'answer', label: 'Answer' }
  return { reason: code ? RUN_REASON[code] ?? 'Needs you' : 'Needs you', action: 'open', label: 'Open' }
}

/** Why a task in line is not started although its employee may be free. */
export const heldNote = (task: Pick<BoardTask, 'state' | 'heldReason' | 'heldUntil'>, nowMs: number): string | null => {
  if (task.state !== 'queued' || task.heldReason !== 'usage_limit') return null
  const until = Date.parse(task.heldUntil ?? '')
  return Number.isFinite(until) && until > nowMs ? `Usage limit until ${formatClock(task.heldUntil, nowMs)}` : 'Waiting for its usage limit'
}

/** Place in the line, counted the way people do. */
export function linePlace(position: number | null | undefined): string {
  if (position == null) return 'In line'
  if (position <= 0) return 'Next in line'
  const place = position + 1
  const tail = place % 100 > 10 && place % 100 < 14 ? 'th' : ['th', 'st', 'nd', 'rd'][place % 10] ?? 'th'
  return `${place}${tail} in line`
}

export const FINISHED_STATES: readonly TaskState[] = ['done', 'failed', 'cancelled']
export const isFinished = (task: BoardTask) => FINISHED_STATES.includes(task.state)
/** On a bot's lane: assigned and not finished. */
export const isOnLane = (task: BoardTask) => !!task.assigneeAgentId && !isFinished(task) && task.state !== 'unassigned'

/** Needs-you and review come first on a lane, then work in progress, then the queue in order. */
const LANE_ORDER: Record<string, number> = { needs_you: 0, awaiting_review: 1, running: 2, queued: 3 }
export function laneTasks(tasks: readonly BoardTask[], agentId: string): BoardTask[] {
  return tasks.filter((task) => task.assigneeAgentId === agentId && isOnLane(task))
    .sort((a, b) => (LANE_ORDER[a.state] ?? 9) - (LANE_ORDER[b.state] ?? 9) || (a.queuePosition ?? 0) - (b.queuePosition ?? 0) || a.createdAt.localeCompare(b.createdAt))
}

/** A task whose schedule will start it (once) or copy it (repeat): it waits in its own list, not on the unassigned drafts. */
export const isScheduled = (task: BoardTask) => task.state === 'unassigned' && task.scheduleState === 'active' && !!task.schedule
export const draftTasks = (tasks: readonly BoardTask[]) => tasks.filter((task) => task.state === 'unassigned' && !isScheduled(task)).sort((a, b) => b.createdAt.localeCompare(a.createdAt))
export const scheduledTasks = (tasks: readonly BoardTask[]) => tasks.filter(isScheduled).sort((a, b) => (a.scheduleNextAt ?? '').localeCompare(b.scheduleNextAt ?? ''))

/** One line for a scheduled task: "Every day at 09:00 · Codex". */
export function scheduleSummary(task: BoardTask, agents: readonly Agent[]): string | null {
  if (!task.schedule) return null
  const bot = agents.find((agent) => agent.id === task.scheduleAgentId)?.name
  return [describeSchedule(task.schedule.kind === 'once' ? { kind: 'once', at: task.schedule.at } : task.schedule), bot].filter(Boolean).join(' · ')
}

export const SCHEDULE_OUTCOME_LABEL: Record<TaskScheduleOutcome, string> = {
  started: 'Started', queued: 'Queued behind other work', skipped_late: 'Skipped: more than five minutes late', skipped_paused: 'Skipped: tasks were paused',
  skipped_overlap: 'Skipped: the last run was still going', failed_to_start: 'Could not start', invalid_schedule: 'The schedule is not valid',
}

/** Shown under every time or schedule control; the second sentence is what the daemon really does (`SCHEDULE_GRACE_SECS`). */
export const SCHEDULE_DISCLAIMER = 'Runs only while Retinue is open and this computer is on and awake. A run that is missed by more than five minutes is skipped, not run late.'

export const TIME_LIMIT_CHOICES = [
  { value: 900, label: '15 minutes' }, { value: 1800, label: '30 minutes' }, { value: 3600, label: '1 hour' }, { value: 7200, label: '2 hours' },
  { value: 14400, label: '4 hours' }, { value: 28800, label: '8 hours' }, { value: 86400, label: '24 hours' },
]
export const finishedTasks = (tasks: readonly BoardTask[]) => tasks.filter(isFinished).sort((a, b) => (b.completedAt ?? b.updatedAt).localeCompare(a.completedAt ?? a.updatedAt))

/** Remaining minutes against the user's own estimate; null when either the estimate or the observed start is missing. */
export function remainingMinutes(task: BoardTask, nowMs: number): number | null {
  if (!task.estimateMinutes || !task.startedAt) return null
  const started = Date.parse(task.startedAt)
  if (Number.isNaN(started)) return null
  return Math.max(0, Math.ceil(task.estimateMinutes - (nowMs - started) / 60000))
}

export function elapsedLabel(from: string | null | undefined, to: string | null | undefined, nowMs: number): string | null {
  if (!from) return null
  const start = Date.parse(from)
  const end = to ? Date.parse(to) : nowMs
  if (Number.isNaN(start) || Number.isNaN(end) || end < start) return null
  const minutes = Math.floor((end - start) / 60000)
  if (minutes < 1) return 'under a minute'
  if (minutes < 60) return `${minutes} min`
  const hours = Math.floor(minutes / 60)
  return `${hours} h${minutes % 60 ? ` ${minutes % 60} min` : ''}`
}

export function dispatchMessage(disposition: 'started' | 'queued', agent: string, position?: number | null, reason?: string | null): string {
  if (disposition === 'started') return `Started on ${agent}.`
  const why = reason === 'global_pause' ? 'Tasks are paused' : reason === 'global_limit' ? 'The task limit is reached' : reason === 'usage_limit' ? `${agent}'s account has reached its usage limit` : `${agent} is busy`
  return `${why}. Queued${position != null ? ` at position ${position + 1}` : ''} for ${agent}.`
}

/** What the daemon starts tasks by (`queue_reason` in tasks.rs): the pause, and how many run at once (1 unless set, 3 at most). */
export type TaskLimits = { paused: boolean; atOnce: number }
export function taskLimits(settings: Record<string, unknown>): TaskLimits {
  const atOnce = Number(settings['task.concurrency.max'])
  return { paused: settings['task.globalPaused'] === true, atOnce: Number.isInteger(atOnce) && atOnce > 0 ? Math.min(atOnce, 3) : 1 }
}

export function newIdempotencyKey(taskId: string): string {
  const random = typeof crypto !== 'undefined' && 'randomUUID' in crypto ? crypto.randomUUID() : `${Date.now()}-${Math.random().toString(36).slice(2)}`
  return `${taskId}:${random}`
}

export const assignableAgents = (agents: readonly Agent[]) => agents.filter((agent) => !agent.archived && !agent.hidden)
