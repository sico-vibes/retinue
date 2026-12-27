import { describe, expect, it } from 'vitest'
import type { Agent, BoardTask, PermissionRequest, Session } from '../../types'
import { deskPeople, deskRows, planStep } from './deskModel'

const now = Date.parse('2026-12-22T12:00:00Z')
const at = (minutes: number) => new Date(now - minutes * 60_000).toISOString()
const agent = (id: string, more: Partial<Agent> = {}) => ({ id, name: id, runtimeId: 'r', ...more }) as Agent
const session = (id: string, agentId: string, state: string, minutes: number, more: Partial<Session> = {}) => ({ id, agentId, runtimeId: 'r', state, title: id, lastMessageAt: at(minutes), updatedAt: at(minutes), messages: [{ id: `${id}-m`, role: 'assistant', content: `About ${id}` }], ...more }) as unknown as Session
const ask = (id: string, sessionId: string, minutes: number) => ({ id, sessionId, state: 'pending', status: 'pending', kind: 'approval', title: 'Run npm publish', createdAt: at(minutes), expiresAt: new Date(now + 600_000).toISOString(), choices: ['once', 'deny'] }) as unknown as PermissionRequest

const agents = [agent('ada'), agent('wu'), agent('rio', { systemRole: 'manager' } as Partial<Agent>), agent('gone', { archived: true } as Partial<Agent>)]
const sessions = [
  session('old', 'ada', 'completed', 500), session('new-result', 'ada', 'completed', 5), session('busy', 'wu', 'working', 1),
  session('asks-late', 'ada', 'waiting_permission', 2), session('asks-early', 'wu', 'waiting_permission', 30), session('archived', 'wu', 'completed', 3, { archived: true }),
  session('between', 'wu', 'working', 1, { link: { kind: 'side', peerAgentId: 'ada' } } as unknown as Partial<Session>),
]
const facts = { agents, sessions, permissions: [ask('p1', 'asks-late', 2), ask('p2', 'asks-early', 30)], unread: new Set(['new-result']), now }

describe('the one list', () => {
  it('puts who needs you first, longest waiting on top, then work, results and the rest', () => {
    expect(deskRows(facts).map((row) => [row.session.id, row.section])).toEqual([
      ['asks-early', 'needs-you'], ['asks-late', 'needs-you'], ['busy', 'working'], ['new-result', 'results'], ['old', 'earlier'],
    ])
  })
  it('says what is wanted, never a made-up state', () => {
    expect(deskRows(facts)[0]).toMatchObject({ status: 'needs-you', line: 'Approve: Run npm publish' })
    expect(deskRows(facts)[2]).toMatchObject({ status: 'working', line: 'Working' })
  })
  it('lists a task to review and work a restart cut off, and tells a failure from a request', () => {
    const task = { id: 't1', title: 'Fix the login', state: 'awaiting_review', assigneeAgentId: 'ada', updatedAt: at(40), latestRun: { sessionId: 'old' } } as unknown as BoardTask
    const all = [...sessions, session('failed', 'wu', 'error', 20), session('cut', 'wu', 'offline', 10, { interrupted: true } as Partial<Session>)]
    const rows = deskRows({ ...facts, sessions: all, unread: new Set(['failed', 'cut']), tasks: [task] })
    const row = (id: string) => rows.find((item) => item.session.id === id)
    expect(row('old')).toMatchObject({ section: 'needs-you', line: 'Ready for review: Fix the login', failed: false })
    expect(row('cut')).toMatchObject({ section: 'needs-you', line: 'Cut off by a restart', failed: false })
    expect(row('failed')).toMatchObject({ section: 'needs-you', line: 'Stopped with an error', failed: true })
  })
  it('narrows to one person', () => {
    expect(deskRows(facts, 'ada').map((row) => row.session.id)).toEqual(['asks-late', 'new-result', 'old'])
  })
  it('lists a conversation between employees only when it asks for you', () => {
    const side = { ...facts, permissions: [...facts.permissions, ask('p3', 'between', 1)], sessions: sessions.map((item) => (item.id === 'between' ? { ...item, state: 'waiting_permission' } : item)) }
    expect(deskRows(side).some((row) => row.session.id === 'between')).toBe(true)
    expect(deskRows(facts).some((row) => row.session.id === 'between')).toBe(false)
  })
})

it('gives each person one word, the CEO first and the archived nowhere', () => {
  expect(deskPeople(facts).map(({ agent: who, status }) => [who.id, status])).toEqual([['rio', 'free'], ['ada', 'needs-you'], ['wu', 'needs-you']])
})

it('reads the plan step of the running turn only', () => {
  const plan = { items: [{ text: 'Read', status: 'completed' }, { text: 'Edit', status: 'in_progress' }, { text: 'Test', status: 'pending' }], updatedAt: at(1), turnId: 't2' }
  expect(planStep({ plan, turns: [{ id: 't2' }] } as unknown as Session)).toEqual({ at: 2, of: 3, text: 'Edit' })
  expect(planStep({ plan, turns: [{ id: 't3' }] } as unknown as Session)).toBeNull()
  expect(planStep({} as Session)).toBeNull()
})
