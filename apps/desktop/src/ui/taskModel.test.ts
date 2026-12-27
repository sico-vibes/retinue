import { describe, expect, it } from 'vitest'
import type { BoardTask } from '../types'
import { SCHEDULE_DISCLAIMER, dispatchMessage, draftTasks, elapsedLabel, heldNote, laneTasks, linePlace, remainingMinutes, runReason, scheduleSummary, scheduledTasks, taskStateLabel } from './taskModel'
import type { Agent, PermissionRequest, Session } from '../types'
import { employeeWork } from './employeeWork'
import { formatHourMinute } from './clock'

const NOW = Date.parse('2026-10-21T12:00:00Z')
const task = (id: string, state: BoardTask['state'], extra: Partial<BoardTask> = {}): BoardTask => ({
  id, title: id, brief: '', doneGoal: '', reportBack: '', projectId: null, assigneeAgentId: 'a1', supervisionPolicy: 'report_only', state, version: 1,
  createdAt: '2026-10-21T10:00:00Z', updatedAt: '2026-10-21T10:00:00Z', ...extra,
})

describe('task model', () => {
  // 2026-11-01: a drop shows as starting before the daemon has answered, and
  // goes back to its stored label when the answer replaces it.
  it('reads a task the owner just dropped as Starting until the daemon answers', () => {
    expect(taskStateLabel(task('t', 'queued', { pendingDispatch: true }))).toBe('Starting')
    expect(taskStateLabel(task('t', 'queued'))).toBe('Queued')
    expect(taskStateLabel(task('t', 'unassigned'))).toBe('Draft')
  })

  it('shows a remaining time only when the estimate and an observed start both exist', () => {
    expect(remainingMinutes(task('t', 'running', { estimateMinutes: 30, startedAt: '2026-10-21T11:48:00Z' }), NOW)).toBe(18)
    expect(remainingMinutes(task('t', 'running', { estimateMinutes: 30 }), NOW)).toBeNull()
    expect(remainingMinutes(task('t', 'running', { startedAt: '2026-10-21T11:48:00Z' }), NOW)).toBeNull()
    expect(remainingMinutes(task('t', 'running', { estimateMinutes: 10, startedAt: '2026-10-21T11:00:00Z' }), NOW)).toBe(0)
  })

  it('orders a lane: needs you, review, working, then the queue in order', () => {
    const tasks = [task('q2', 'queued', { queuePosition: 1 }), task('run', 'running'), task('q1', 'queued', { queuePosition: 0 }), task('rev', 'awaiting_review'), task('need', 'needs_you'), task('done', 'done'), task('other', 'running', { assigneeAgentId: 'a2' })]
    expect(laneTasks(tasks, 'a1').map((item) => item.id)).toEqual(['need', 'rev', 'run', 'q1', 'q2'])
  })

  // 22 December 2026 (C-03): the board reads live conversations and open cards too, so it never calls a working employee free.
  it('describes what an employee is doing without inventing a duration', () => {
    const work = (tasks: BoardTask[], sessions: Partial<Session>[] = [], permissions: Partial<PermissionRequest>[] = []) => {
      const { status, detail, queued } = employeeWork('a1', { tasks, nowMs: NOW, permissions: permissions as PermissionRequest[], sessions: sessions.map((session, index) => ({ id: `s${index}`, agentId: 'a1', runtimeId: 'r', ...session })) as Session[] })
      return { status, detail, queued }
    }
    expect(work([])).toEqual({ status: 'free', detail: null, queued: 0 })
    expect(work([task('r', 'running')])).toEqual({ status: 'working', detail: 'r', queued: 0 })
    expect(work([task('r', 'running', { estimateMinutes: 30, startedAt: '2026-10-21T11:48:00Z' }), task('q', 'queued')])).toEqual({ status: 'working', detail: 'r · 18 min left', queued: 1 })
    expect(work([task('n', 'needs_you'), task('q', 'queued')]).status).toBe('needs-you')
    expect(work([task('q', 'queued')])).toEqual({ status: 'queued', detail: 'q', queued: 1 })
    expect(work([], [{ state: 'working', title: 'Fix the parser' }])).toEqual({ status: 'working', detail: 'Fix the parser', queued: 0 })
    expect(work([], [{ state: 'working', title: 'New conversation', turns: [{ startedAt: '2026-10-21T11:20:00Z' }] }]).detail).toBe('In a conversation · 40 min')
    expect(work([], [{ state: 'waiting_permission' }])).toMatchObject({ status: 'needs-you', detail: 'Asks permission' })
    // A question outlives its turn: the conversation is idle, the owner is still needed.
    expect(work([], [{ state: 'completed' }], [{ id: 'p', sessionId: 's0', kind: 'question' }])).toMatchObject({ status: 'needs-you', detail: 'Asked you something' })
    expect(work([], [{ state: 'limited' }]).status).toBe('limited')
    expect(work([], [{ state: 'working', archived: true }]).status).toBe('free')
  })

  it('counts the line the way people do, and says why an attempt ended', () => {
    expect([null, 0, 1, 2, 3, 10, 11, 12, 20, 21].map(linePlace)).toEqual(['In line', 'Next in line', '2nd in line', '3rd in line', '4th in line', '11th in line', '12th in line', '13th in line', '21st in line', '22nd in line'])
    expect(runReason({ state: 'failed', errorCode: 'timeout' })).toBe('Ran out of time')
    expect(runReason({ state: 'failed', errorCode: 'something_new' })).toBe('Could not finish')
    expect(runReason({ state: 'failed', errorCode: null })).toBe('Not accepted')
    expect(runReason({ state: 'done' })).toBe('Done')
  })

  it('does not call an employee waiting for a usage limit one that needs you', () => {
    const waiting = task('t', 'needs_you', { latestRun: { id: 'r', attempt: 1, state: 'needs_you', errorCode: 'usage_limit' } })
    expect(employeeWork('a1', { tasks: [waiting], nowMs: NOW, sessions: [{ id: 's', agentId: 'a1', state: 'limited' } as Session] }).status).toBe('limited')
  })

  it('lists drafts newest first and leaves finished work out of lanes', () => {
    const tasks = [task('old', 'unassigned', { assigneeAgentId: null, createdAt: '2026-10-21T08:00:00Z' }), task('new', 'unassigned', { assigneeAgentId: null, createdAt: '2026-10-21T09:00:00Z' }), task('d', 'done')]
    expect(draftTasks(tasks).map((item) => item.id)).toEqual(['new', 'old'])
    expect(laneTasks(tasks, 'a1')).toEqual([])
  })

  it('words the dispatch result and elapsed time plainly', () => {
    expect(dispatchMessage('started', 'Codex')).toBe('Started on Codex.')
    expect(dispatchMessage('queued', 'Codex', 1, 'bot_busy')).toBe('Codex is busy. Queued at position 2 for Codex.')
    expect(dispatchMessage('queued', 'Codex', null, 'global_pause')).toBe('Tasks are paused. Queued for Codex.')
    expect(dispatchMessage('queued', 'Codex', 0, 'usage_limit')).toBe("Codex's account has reached its usage limit. Queued at position 1 for Codex.")
    expect(elapsedLabel('2026-10-21T11:00:00Z', null, NOW)).toBe('1 h')
    expect(elapsedLabel(null, null, NOW)).toBeNull()
    expect(elapsedLabel('2026-10-21T12:00:30Z', null, NOW)).toBeNull()
  })

  it('keeps scheduled tasks out of the drafts and describes their schedule', () => {
    const repeat = task('r', 'unassigned', { assigneeAgentId: null, schedule: { kind: 'cron', cron: '0 9 * * 1-5', timezone: 'UTC' }, scheduleAgentId: 'a1', scheduleState: 'active', scheduleNextAt: '2026-10-22T09:00:00Z' })
    const missed = task('m', 'unassigned', { assigneeAgentId: null, schedule: { kind: 'once', at: '2026-10-20T09:00:00Z' }, scheduleAgentId: 'a1', scheduleState: 'missed' })
    const plain = task('p', 'unassigned', { assigneeAgentId: null })
    expect(draftTasks([repeat, missed, plain]).map((item) => item.id).sort()).toEqual(['m', 'p'])
    expect(scheduledTasks([repeat, missed, plain]).map((item) => item.id)).toEqual(['r'])
    expect(scheduleSummary(repeat, [{ id: 'a1', name: 'Codex' } as Agent])).toBe(`Weekdays at ${formatHourMinute('09:00')} · Codex`)
    expect(scheduleSummary(plain, [])).toBeNull()
    expect(SCHEDULE_DISCLAIMER).toContain('skipped, not run late')
  })
})

it('says why a task in line is not started, and until when', () => {
  const now = Date.parse('2026-12-25T10:00:00Z')
  const held = (state: string, heldUntil?: string) => heldNote({ state, heldReason: 'usage_limit', heldUntil } as Parameters<typeof heldNote>[0], now)
  expect(held('queued', '2026-12-25T12:00:00Z')).toMatch(/^Usage limit until \d/)
  expect(held('queued')).toBe('Waiting for its usage limit')
  expect(held('queued', '2026-12-25T09:00:00Z')).toBe('Waiting for its usage limit')
  expect(held('running', '2026-12-25T12:00:00Z')).toBeNull()
  expect(heldNote({ state: 'queued' } as Parameters<typeof heldNote>[0], now)).toBeNull()
})
