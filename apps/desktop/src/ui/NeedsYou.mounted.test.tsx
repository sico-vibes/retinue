// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import type { Agent, BoardTask, PermissionRequest, Session } from '../types'
import { isUnread } from './sessionSeen'
import { NeedsYouBell, needsYouItems } from './NeedsYou'

const now = Date.parse('2026-12-25T12:00:00Z')
const at = (minutes: number) => new Date(now - minutes * 60_000).toISOString()
const agents = [{ id: 'a1', name: 'Ada' }] as unknown as Agent[]
const session = (id: string, more: object = {}) => ({ id, agentId: 'a1', state: 'completed', title: `Talk ${id}`, updatedAt: at(5), messages: [], ...more }) as unknown as Session
const task = (id: string, state: string, sessionId: string | null, more: object = {}) => ({ id, title: `Task ${id}`, state, assigneeAgentId: 'a1', updatedAt: at(30), latestRun: sessionId ? { sessionId } : null, ...more }) as unknown as BoardTask
const sessions = [session('s1'), session('s2'), session('cut', { interrupted: true, state: 'offline' })]
const asks = [{ id: 'p1', sessionId: 's2', status: 'pending', kind: 'approval', title: 'Run npm publish', createdAt: at(1) }] as unknown as PermissionRequest[]
const tasks = [task('t1', 'awaiting_review', 's1'), task('t2', 'needs_you', 's2'), task('t3', 'running', null)]

let host: HTMLDivElement, root: Root
beforeEach(() => { (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true; host = document.body.appendChild(document.createElement('div')); root = createRoot(host) })
afterEach(() => { act(() => root.unmount()); host.remove() })

it('lists a task ready for review once, and not one whose request is already there', () => {
  const items = needsYouItems(asks, sessions, agents, now, new Set(), tasks)
  expect(items.map((item) => [item.kind, item.taskId ?? item.sessionId])).toEqual([['task', 't1'], ['approval', 's2']])
  expect(items[0]).toMatchObject({ summary: 'Task t1', note: 'Ready for review' })
})

it('names what an approval would run or touch, not only which tool asks', () => {
  const card = (more: object) => [{ id: 'p', sessionId: 's2', status: 'pending', title: 'Allow Claude to use Bash?', createdAt: at(1), ...more }] as unknown as PermissionRequest[]
  const summary = (more: object) => needsYouItems(card(more), sessions, agents, now, new Set())[0]!.summary
  expect(summary({ tool: 'Bash', command: 'npm run build\nnpm publish', detail: 'Publish the package' })).toBe('npm run build npm publish')
  expect(summary({ tool: 'Edit', command: null, detail: 'src/parser.ts · 1 line replaced by 1 line' })).toBe('Edit: src/parser.ts · 1 line replaced by 1 line')
  expect(summary({ tool: null, command: null, detail: null })).toBe('Allow Claude to use Bash?')
})

it('lists work a restart cut off until its conversation is opened', () => {
  const cut = sessions[2]!
  expect(isUnread(cut, { cut: at(60) })).toBe(true)
  expect(isUnread(cut, { cut: at(0) })).toBe(false)
  expect(needsYouItems([], sessions, agents, now, new Set(['cut'])).map((item) => item.kind)).toEqual(['interrupted'])
  expect(needsYouItems([], sessions, agents, now, new Set())).toEqual([])
})

it('says what waits in words, and opens the task or the conversation', () => {
  const onOpen = vi.fn(), onOpenTask = vi.fn()
  act(() => root.render(<NeedsYouBell permissions={asks} sessions={sessions} agents={agents} now={now} unread={new Set(['cut'])} tasks={tasks} onOpen={onOpen} onOpenTask={onOpenTask} />))
  const bell = host.querySelector<HTMLButtonElement>('.needs-bell > button')!
  expect(bell.getAttribute('aria-label')).toBe('1 request is waiting for you, 1 task needs you, 1 conversation was cut off by a restart')
  act(() => bell.click())
  const row = (word: string) => [...host.querySelectorAll<HTMLButtonElement>('.needs-bell-row')].find((item) => item.textContent?.includes(word))!
  expect(row('Task t1').textContent).toContain('Ada · Ready for review')
  act(() => row('Task t1').click())
  expect(onOpenTask).toHaveBeenCalledWith('t1')
  act(() => bell.click())
  act(() => row('Cut off by a restart').click())
  expect(onOpen).toHaveBeenCalledWith('cut')
})
