// @vitest-environment happy-dom
// The employee's ID card and week strip (24 December 2026): facts come from the conversation, a day off is a real zero,
// a failed read says so, and nothing is read while the panel is closed.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ fetchUsageAnalytics: vi.fn() }))
vi.mock('../tauri', () => ({ rpc: vi.fn(async () => ({})), fetchUsageAnalytics: h.fetchUsageAnalytics, previewMode: false, inDesktop: true }))
vi.mock('../blob/BlobCanvas', () => ({ BlobCanvas: () => null }))

import { EmployeeSummary, WeekStrip } from './EmployeeCard'
import { clearEmployeeWeeks, weekOf, workTime } from './employeeWeek'
import type { UsageAnalytics } from '../analyticsTypes'
import type { Agent, Session } from '../types'

const agent = { id: 'a1', name: 'Mira', role: 'Engineer', color: 'blue', runtimeId: 'rt', approvalMode: 'auto', systemRole: null, look: null } as unknown as Agent
const session = (extra: Partial<Session> = {}): Session => ({ id: 's1', runtimeId: 'rt', agentId: 'a1', state: 'completed', projectName: 'Korus', turnId: 't1', ...extra })
const HOUR = 3_600_000
/** London, over the March clock change: the last bucket starts at 23:00 UTC the day before. */
const starts = ['2026-03-24T00:00:00.000Z', '2026-03-25T00:00:00.000Z', '2026-03-26T00:00:00.000Z', '2026-03-27T00:00:00.000Z', '2026-03-28T00:00:00.000Z', '2026-03-29T00:00:00.000Z', '2026-03-29T23:00:00.000Z']
const week = (minutes: readonly number[], failed: readonly number[] = []): UsageAnalytics => ({
  range: { from: starts[0]!, to: '2026-03-30T23:00:00.000Z', bucket: 'day', tz: 'Europe/London' },
  totals: {} as UsageAnalytics['totals'], leaderboard: [], errors: [],
  series: minutes.map((value, index) => ({ bucketStart: starts[index]!, tokens: {} as never, runTimeMs: value * 60_000, runs: value ? 2 : 0, failedRuns: failed.includes(index) ? 1 : 0 })),
})

let host: HTMLDivElement
let root: Root
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true); clearEmployeeWeeks()
  h.fetchUsageAnalytics.mockReset().mockResolvedValue(week([60, 0, 30, 90, 0, 0, 120], [2]))
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
})
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals() })
const show = (props: Partial<Parameters<typeof EmployeeSummary>[0]> = {}) => act(async () => { root.render(<EmployeeSummary agent={agent} session={session()} provider="codex" model="gpt-5.6" active {...props} />); await Promise.resolve() })
const facts = () => Object.fromEntries([...host.querySelectorAll('.employee-card-facts > div')].map((row) => [row.querySelector('dt')!.textContent, row.querySelector('dd')!.textContent]))

describe('employee portrait', () => {
  const button = (label: string) => [...host.querySelectorAll<HTMLButtonElement>('.employee-portrait-actions button')].find((item) => item.textContent === label)
  const portraitFacts = () => Object.fromEntries([...host.querySelectorAll('.employee-portrait-facts > div')].map((row) => [row.querySelector('dt')!.textContent, row.querySelector('dd')!.textContent]))

  it('says the same facts as the card, with the week below it', async () => {
    await show({ form: 'portrait', session: session({ state: 'waiting_permission' }) })
    expect(host.querySelector('.employee-card')).toBeNull()
    expect(host.querySelector('h2')!.textContent).toBe('Mira')
    expect(host.querySelector('.employee-portrait > p')!.textContent).toBe('Engineer')
    expect(host.querySelector('.part-status')!.textContent).toBe('Needs you')
    expect(host.querySelector('.employee-portrait-photo')!.getAttribute('data-status')).toBe('needs-you')
    expect(portraitFacts()).toEqual({ 'Runs on': 'Codex, gpt-5.6', Access: 'Auto', Project: 'Korus' })
    expect(host.querySelectorAll('.employee-week li')).toHaveLength(7)
  })

  it('offers only the actions it was given, and says why a new chat has to wait', async () => {
    await show({ form: 'portrait' })
    expect(host.querySelector('.employee-portrait-actions')).toBeNull()
    const onNewChat = vi.fn(), onGiveTask = vi.fn(), onEdit = vi.fn()
    await show({ form: 'portrait', actions: { onNewChat, canNewChat: false, onEdit } })
    expect(button('Give a task')).toBeUndefined()
    expect(button('New chat')!.disabled).toBe(true)
    expect(button('New chat')!.title).toContain('still empty')
    await show({ form: 'portrait', actions: { onNewChat, onGiveTask, onEdit } })
    for (const label of ['New chat', 'Give a task', 'Edit']) act(() => button(label)!.click())
    for (const action of [onNewChat, onGiveTask, onEdit]) expect(action).toHaveBeenCalledTimes(1)
  })
})

describe('employee card', () => {
  it('says who this is, what they run on, what they may do and where', async () => {
    await show()
    expect(host.querySelector('h2')!.textContent).toBe('Mira')
    expect(host.querySelector('.employee-card-id p')!.textContent).toBe('Engineer')
    expect(facts()).toEqual({ 'Runs on': 'Codex, gpt-5.6', Access: 'Auto', Project: 'Korus' })
  })

  it.each([['claude', 'claude-opus-5-6', 'Claude Code, Opus 5.6'], ['codex', 'gpt-6.1-sol', 'Codex, Sol 6.1'], ['opencode', 'opencode-go/deepseek-v4.1-flash', 'OpenCode, deepseek-v4.1-flash'], ['codex', null, 'Codex']])('names %s and %s the way the composer does', async (provider, model, said) => {
    await show({ provider, model, placeName: 'Board' })
    expect(facts()).toMatchObject({ 'Runs on': said, Project: 'Board' })
  })

  it('shows the access this conversation really has, not the employee default', async () => {
    await show({ session: session({ modelLock: { approvalMode: 'bypass' } }) })
    expect(facts().Access).toBe('Full access')
    await show({ session: session({ projectApprovalMode: 'ask' }) })
    expect(facts().Access).toBe('Ask first')
  })

  it('calls the CEO the CEO and never invents a missing fact', async () => {
    await show({ agent: { ...agent, systemRole: 'manager', role: '' } as Agent, provider: null, model: null, session: session({ projectName: undefined, workspaceLabel: undefined }) })
    expect(host.querySelector('.employee-card-id p')!.textContent).toBe('CEO')
    expect(facts()).toMatchObject({ 'Runs on': 'Not known yet', Project: 'No project' })
  })

  it.each([['working', 'Working'], ['waiting_permission', 'Needs you'], ['limited', 'Limited'], ['rate_limited', 'Limited'], ['completed', 'Free']])('reads %s as %s', async (state, word) => {
    await show({ session: session({ state }) })
    expect(host.querySelector('.part-status')!.textContent).toBe(word)
  })
})

describe('the last seven days', () => {
  it('draws one column a day, names each day, and marks a failed run', async () => {
    await show()
    const days = [...host.querySelectorAll('.employee-week li')]
    expect(days.map((day) => day.querySelector('.sr-only')!.textContent)).toEqual([
      'Tuesday: 1 h, 2 runs', 'Wednesday: No work', 'Thursday: 30 min, 2 runs, 1 failed', 'Friday: 1 h 30 min, 2 runs', 'Saturday: No work', 'Sunday: No work', 'Today: 2 h, 2 runs',
    ])
    expect(host.querySelector('.employee-week header span')!.textContent).toBe('5 h')
    expect(host.querySelectorAll('[data-failed]')).toHaveLength(1)
    expect(host.querySelectorAll('[data-empty]')).toHaveLength(3)
    expect(h.fetchUsageAnalytics).toHaveBeenCalledWith(expect.objectContaining({ agentId: 'a1', bucket: 'day' }))
  })

  it('says a failed read failed, and never draws it as an empty week', async () => {
    h.fetchUsageAnalytics.mockRejectedValue(new Error('internal: no'))
    await show()
    expect(host.querySelector('.employee-week')!.textContent).toBe('Last 7 daysCould not be read')
    expect(host.querySelector('.employee-week li')).toBeNull()
  })

  it('reads nothing while the panel is closed, once when it opens, and again only when a turn ends', async () => {
    await show({ active: false })
    expect(h.fetchUsageAnalytics).not.toHaveBeenCalled()
    await show(); await show()
    expect(h.fetchUsageAnalytics).toHaveBeenCalledTimes(1)
    await show({ session: session({ turnId: 't2' }) })
    expect(h.fetchUsageAnalytics).toHaveBeenCalledTimes(2)
  })

  it('never shows one employee the week of another', async () => {
    await show()
    let finish: (value: UsageAnalytics) => void = () => undefined
    h.fetchUsageAnalytics.mockReturnValue(new Promise((resolve) => { finish = resolve }))
    await show({ agent: { ...agent, id: 'a2', name: 'Theo' } as Agent })
    expect(host.querySelector('.employee-week header span')!.textContent).toBe('')
    await act(async () => { finish(week([0, 0, 0, 0, 0, 0, 0])); await Promise.resolve() })
    expect(host.querySelector('.employee-week header span')!.textContent).toBe('No work')
  })

  it('says time the way a person does', () => {
    expect([0, 20_000, 34 * 60_000, HOUR, 14 * HOUR + 20 * 60_000].map(workTime)).toEqual(['No work', 'Under 1 min', '34 min', '1 h', '14 h 20 min'])
    expect(weekOf(week([1, 1, 1, 1, 1, 1, 1])).days.map((day) => day.letter)).toEqual(['T', 'W', 'T', 'F', 'S', 'S', 'M'])
  })

  it('holds its place while it reads', () => {
    act(() => root.render(<WeekStrip week={null} />))
    expect(host.querySelector('ol')!.getAttribute('aria-busy')).toBe('true')
    expect(host.querySelectorAll('li')).toHaveLength(7)
  })
})
