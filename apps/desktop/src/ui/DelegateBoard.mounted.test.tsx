// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Agent, BoardTask } from '../types'
import { DelegateBoard } from './DelegateBoard'
import type { EmployeeWork } from './employeeWork'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const NOW = Date.parse('2026-10-21T12:00:00Z')
const agent = (id: string, name: string, extra: Partial<Agent> = {}): Agent => ({ id, name, color: '#82aaff', runtimeId: 'runtime-codex', sortOrder: 0, archived: false, ...extra } as Agent)
const AGENTS = [agent('a1', 'Codex'), agent('a2', 'Claude', { sortOrder: 1 }), agent('a3', 'Retired', { archived: true, sortOrder: 2 })]
const task = (id: string, state: BoardTask['state'], extra: Partial<BoardTask> = {}): BoardTask => ({
  id, title: `Task ${id}`, brief: '', doneGoal: '', reportBack: '', projectId: null, assigneeAgentId: state === 'unassigned' ? null : 'a1', supervisionPolicy: 'report_only', state, version: 1,
  createdAt: '2026-10-21T10:00:00Z', updatedAt: '2026-10-21T10:00:00Z', ...extra,
})

let root: Root
let host: HTMLDivElement
beforeEach(() => { host = document.createElement('div'); document.body.appendChild(host); root = createRoot(host) })
afterEach(() => { act(() => root.unmount()); host.remove() })
const all = (selector: string) => [...host.querySelectorAll<HTMLElement>(selector)]

function board(tasks: BoardTask[]) {
  const onAssign = vi.fn(); const onOpen = vi.fn()
  act(() => root.render(<DelegateBoard tasks={tasks} agents={AGENTS} projects={[]} nowMs={NOW} connected busy={new Set()} runtimeName={() => 'Codex · GPT'} onAssign={onAssign} onOpen={onOpen} />))
  return { onAssign, onOpen }
}
const withTransfer = (type: string, data: unknown) => { const event = new Event(type, { bubbles: true, cancelable: true }) as Event & { dataTransfer?: unknown }; event.dataTransfer = data; return event }
const dragStart = (card: HTMLElement) => act(() => { card.dispatchEvent(withTransfer('dragstart', { setData: () => undefined, effectAllowed: 'move' })) })
const drop = (lane: HTMLElement, id: string) => act(() => { lane.dispatchEvent(withTransfer('drop', { getData: () => id, dropEffect: 'move' })) })

describe('DelegateBoard', () => {
  it('lists drafts on the left and one lane per live employee', () => {
    board([task('d1', 'unassigned'), task('r1', 'running', { estimateMinutes: 30, startedAt: '2026-10-21T11:48:00Z' }), task('q1', 'queued', { queuePosition: 0 }), task('x', 'done')])
    expect(all('.delegate-draft')).toHaveLength(1)
    expect(all('.delegate-draft')[0].textContent).toContain('Task d1')
    expect(all('.delegate-lane').map((lane) => lane.getAttribute('aria-label'))).toEqual(['Codex, Working · Task r1 · 18 min left', 'Claude, Free'])
    expect(host.textContent).toContain('1 queued')
    expect(all('.delegate-done')).toHaveLength(0)
    act(() => all('.delegate-finished-toggle')[0].click())
    expect(all('.delegate-done')).toHaveLength(1)
  })

  // 22 December 2026 (C-03, C-29): an employee in a conversation is not free, and a card never repeats its lane's word.
  it('reads the live work it is given, and says nothing while that is unknown', () => {
    const render = (work: (id: string) => EmployeeWork | null) => act(() => root.render(<DelegateBoard tasks={[task('r1', 'running')]} agents={AGENTS} projects={[]} nowMs={NOW} connected busy={new Set()} runtimeName={() => 'Codex · GPT'} onAssign={() => undefined} onOpen={() => undefined} work={work} />))
    render((id) => ({ status: 'working', detail: id === 'a1' ? 'Task r1' : 'In a conversation · 40 min', sessionId: null, kind: 'conversation', queued: 0 }))
    expect(all('.delegate-lane')[1].textContent).toContain('Working · In a conversation · 40 min')
    expect(all('.delegate-chip small')).toHaveLength(0)
    render(() => null)
    expect(all('.delegate-lane')[1].textContent).not.toContain('Free')
  })

  it('is quiet but not blank when nothing was ever asked: the team, asleep', () => {
    board([])
    expect(all('.delegate-backlog .empty-state .profile-photo-mark.is-resting')).toHaveLength(2)
    // Someone at work or waiting for the owner is not drawn asleep beside a lane that says so.
    act(() => root.render(<DelegateBoard tasks={[]} agents={AGENTS} projects={[]} nowMs={NOW} connected busy={new Set()} runtimeName={() => 'Codex · GPT'} onAssign={() => undefined} onOpen={() => undefined} work={(id) => ({ status: id === 'a1' ? 'working' : 'free', detail: null, sessionId: null, kind: null, queued: 0 })} />))
    expect(all('.delegate-backlog .empty-state .is-resting')).toHaveLength(1)
    board([task('x', 'done')])
    expect(all('.delegate-backlog .empty-state-art')).toHaveLength(0)
    act(() => root.render(<DelegateBoard tasks={[]} agents={[]} projects={[]} nowMs={NOW} connected busy={new Set()} runtimeName={() => 'Codex · GPT'} onAssign={() => undefined} onOpen={() => undefined} />))
    expect(all('.empty-state.delegate-empty')[0].textContent).toContain('Create an employee first')
    expect(all('.empty-state-art')).toHaveLength(0)
  })

  it('runs the single assign action when a draft is dropped on an employee, and ignores work that is not a draft', () => {
    const { onAssign } = board([task('d1', 'unassigned'), task('r1', 'running')])
    dragStart(all('.delegate-draft')[0])
    const lanes = all('.delegate-lane')
    drop(lanes[1], 'd1')
    expect(onAssign).toHaveBeenCalledTimes(1)
    expect(onAssign.mock.calls[0][0].id).toBe('d1')
    expect(onAssign.mock.calls[0][1].id).toBe('a2')
    drop(lanes[1], 'r1')
    expect(onAssign).toHaveBeenCalledTimes(1)
  })

  it('offers the same assignment from a menu for keyboard use', () => {
    const { onAssign } = board([task('d1', 'unassigned')])
    act(() => host.querySelector<HTMLButtonElement>('.delegate-draft button[aria-haspopup]')!.click())
    const option = [...document.querySelectorAll<HTMLElement>('[role="option"]')].find((item) => item.textContent === 'Claude')
    act(() => option!.click())
    expect(onAssign).toHaveBeenCalledWith(expect.objectContaining({ id: 'd1' }), expect.objectContaining({ id: 'a2' }))
  })

  it('says so when there is nothing to assign', () => {
    board([])
    expect(host.textContent).toContain('No drafts')
  })

  it('in Professional mode shows only the orchestrator and assigns a task to a coding agent through it', async () => {
    const onAssign = vi.fn(); const onAssignVia = vi.fn()
    const ceo = agent('ceo', 'Rio', { systemRole: 'manager', sortOrder: 5 } as Partial<Agent>)
    act(() => root.render(<DelegateBoard tasks={[task('d1', 'unassigned')]} agents={[...AGENTS, ceo]} projects={[]} nowMs={NOW} connected busy={new Set()} runtimeName={() => 'OpenCode'} runtimeProvider={() => 'opencode'} professional providers={[{ provider: 'claude', name: 'Claude Code' }, { provider: 'codex', name: 'Codex' }]} orchestratorId="ceo" onAssign={onAssign} onAssignVia={onAssignVia} onOpen={vi.fn()} />))
    expect(host.querySelector('#delegate-bots-title')?.textContent).toBe('Orchestrator')
    expect(all('.delegate-lane-name strong').map((item) => item.textContent)).toEqual(['Orchestrator'])
    expect(host.textContent).not.toContain('Rio')
    await act(async () => { host.querySelector<HTMLButtonElement>('.delegate-draft [aria-haspopup="listbox"]')!.click() })
    const options = [...document.querySelectorAll<HTMLElement>('[role="option"]')]
    expect(options.map((item) => item.textContent)).toEqual(['Claude Code', 'Codex'])
    await act(async () => { options[0].click() })
    expect(onAssignVia).toHaveBeenCalledWith(expect.objectContaining({ id: 'd1' }), 'claude')
    expect(onAssign).not.toHaveBeenCalled()
  })

  // 23 December 2026: one place for everything only the owner can move on, with why and the next step.
  it('puts what needs the owner above the lanes, once, with its reason and one next step', () => {
    const run = (id: string, state: string, errorCode: string | null) => ({ latestRun: { id: `run-${id}`, attempt: 1, state, errorCode, sessionId: `s-${id}` } })
    const onOpen = vi.fn(); const onOpenSession = vi.fn()
    const tasks = [
      task('review', 'awaiting_review', run('review', 'awaiting_review', null)),
      task('asked', 'needs_you', { ...run('asked', 'needs_you', 'question_pending'), assigneeAgentId: 'a3' }),
      task('cut', 'needs_you', run('cut', 'ambiguous', 'restart_ambiguous')),
      task('late', 'failed', { ...run('late', 'failed', 'timeout'), completedAt: '2026-10-21T11:00:00Z' }),
      task('closed', 'failed', { ...run('closed', 'failed', null), completedAt: '2026-10-21T11:00:00Z' }),
      task('old', 'failed', { ...run('old', 'failed', 'provider_error'), completedAt: '2026-10-19T11:00:00Z', updatedAt: '2026-10-19T11:00:00Z' }),
      task('limit', 'needs_you', run('limit', 'needs_you', 'usage_limit')),
      task('away', 'queued', { assigneeAgentId: 'a3', queuePosition: 1 }),
    ]
    act(() => root.render(<DelegateBoard tasks={tasks} agents={AGENTS} projects={[]} nowMs={NOW} connected busy={new Set()} runtimeName={() => 'Codex · GPT'} onAssign={() => undefined} onOpen={onOpen} onOpenSession={onOpenSession} limitedUntil={() => '2026-10-21T14:00:00Z'} />))
    const rows = all('.delegate-attention-row')
    expect(rows.map((row) => row.querySelector('small')!.textContent)).toEqual(['Retired · Asked you a question', 'Codex · Cut off when Retinue closed', 'Codex · Ready for review', 'Codex · Ran out of time'])
    expect(rows.map((row) => [...row.querySelectorAll('button')].at(-1)!.textContent)).toEqual(['Answer', 'Open', 'Review', 'Try again'])
    const go = (index: number) => act(() => [...rows[index].querySelectorAll('button')].at(-1)!.click())
    go(0); expect(onOpenSession).toHaveBeenLastCalledWith('s-asked')
    go(2); expect(onOpen).toHaveBeenLastCalledWith(expect.objectContaining({ id: 'review' }))
    // The lanes keep the rest: a wait that ends by itself, and work whose employee is archived.
    const chips = all('.delegate-lane .delegate-chip').map((chip) => chip.textContent)
    expect(chips).toHaveLength(2)
    expect(chips[0]).toContain('Task limitUsage limit until')
    expect(chips[1]).toBe('Task away2nd in line')
    expect(all('.delegate-lane').at(-1)!.textContent).toContain('Archived')
  })

  it('keeps finished work apart from the unassigned drafts, with who did it and when', () => {
    board([task('d1', 'unassigned'), task('f1', 'done', { assigneeAgentId: AGENTS[0]!.id, completedAt: new Date(NOW - 86_400_000).toISOString() })])
    expect(all('.delegate-backlog .delegate-finished-toggle')).toHaveLength(0)
    act(() => all('.delegate-finished-toggle')[0].click())
    expect(all('.delegate-done')[0].textContent).toContain(AGENTS[0]!.name)
    expect(all('.delegate-done')[0].textContent).toContain('Yesterday')
  })

  it('shows ten finished tasks until all are asked for', () => {
    board(Array.from({ length: 12 }, (_, index) => task(`f${index}`, 'done')))
    act(() => all('.delegate-finished-toggle')[0].click())
    expect(all('.delegate-done')).toHaveLength(10)
    act(() => all('.delegate-finished button').find((item) => item.textContent === 'Show all 12')!.click())
    expect(all('.delegate-done')).toHaveLength(12)
  })
})
