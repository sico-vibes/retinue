// @vitest-environment happy-dom
// The task list as one quiet line of the conversation (owner, 29 December 2026).
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { ActivitySummaryLine } from './ActivityDetails'
import { LivePlanLine, TurnPlan, liveStepFor, liveStepOf, type LivePlan, type PlanStatus } from './TurnPlan'
import { WorkingMark } from './WorkingMark'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
let host: HTMLDivElement
let root: Root
beforeEach(() => { host = document.createElement('div'); document.body.append(host); root = createRoot(host) })
afterEach(() => { act(() => root.unmount()); host.remove() })
const plan = (...statuses: PlanStatus[]) => ({ items: statuses.map((status, index) => ({ text: `Step ${index + 1}`, status })) })
const show = (node: React.ReactNode) => act(() => root.render(node))
const toggle = () => host.querySelector<HTMLButtonElement>('.turn-plan-toggle')!

describe('the task list line', () => {
  it('says how far it is and the step it is on, and opens to the list on a click', () => {
    show(<TurnPlan plan={plan('completed', 'completed', 'in_progress', 'pending')} />)
    expect(host.querySelector('.turn-plan-count')?.textContent).toBe('2 of 4 steps')
    expect(host.querySelector('.turn-plan-now')?.textContent).toBe('Step 3')
    expect(host.querySelector('ol')).toBeNull()
    expect(toggle().getAttribute('aria-expanded')).toBe('false')
    act(() => toggle().click())
    expect(toggle().getAttribute('aria-expanded')).toBe('true')
    expect([...host.querySelectorAll('li')].map((row) => row.getAttribute('data-status'))).toEqual(['completed', 'completed', 'in_progress', 'pending'])
    act(() => toggle().click())
    expect(host.querySelector('ol')).toBeNull()
  })

  it('is one short phrase once every step is done', () => {
    show(<TurnPlan plan={plan('completed', 'completed')} />)
    expect(toggle().textContent).toBe('2 steps done')
    show(<TurnPlan plan={plan('completed')} />)
    expect(toggle().textContent).toBe('1 step done')
  })

  it('never shows a stopped turn as still running, and marks a list from an earlier turn', () => {
    show(<TurnPlan plan={plan('completed', 'in_progress')} stopped earlier />)
    expect(host.querySelector('[data-status="in_progress"]')).toBeNull()
    expect(host.querySelector('.turn-plan-earlier')?.textContent).toBe('from an earlier turn')
    expect(host.querySelector('section')?.getAttribute('aria-label')).toBe('Task list from an earlier turn, 1 of 2 done')
  })
})

// Owner, 29 December 2026: "why two line loading at the same time, just combine and organize them in a single line".
describe('the working line of a turn with a task list', () => {
  const live = (over: Partial<LivePlan> = {}): LivePlan => ({ plan: plan('completed', 'completed', 'in_progress', 'pending'), earlier: false, open: false, onToggle: () => undefined, ...over })
  const line = (label: string, kind: 'command' | null, over: Partial<LivePlan> = {}) => <LivePlanLine live={live(over)}><WorkingMark label={label} kind={kind} since={new Date(Date.now() - 5000).toISOString()} step={liveStepFor(live(over))} /></LivePlanLine>
  const words = () => [...host.querySelectorAll('.working-words')].map((node) => node.textContent)

  it('is one line with one mark: the step, what is running, the count and the time', () => {
    show(line('Running npm test', 'command'))
    expect(host.querySelectorAll('button')).toHaveLength(1)
    expect(host.querySelectorAll('.working-step')).toHaveLength(1)
    expect(host.querySelector('.plan-mark')).toBeNull()
    expect(words()).toEqual(['Step 3', 'Running npm test'])
    expect(host.querySelector('.working-count')?.textContent).toBe('2 of 4')
    expect(host.querySelectorAll('.working-time')).toHaveLength(1)
  })

  it('leaves out words that say nothing beside the step', () => {
    show(line('Ada is working', null))
    expect(words()).toEqual(['Step 3'])
    show(<WorkingMark label="step 3" kind="command" step={liveStepOf(plan('in_progress'))} />)
    expect(words()).toEqual(['Step 1', 'step 3'])
    show(<WorkingMark key="same" label="step 1" kind="command" step={liveStepOf(plan('in_progress'))} />)
    expect(words()).toEqual(['Step 1'])
  })

  it('goes back to what is running once every step is done', () => {
    show(<WorkingMark label="Running npm test" kind="command" step={liveStepOf(plan('completed', 'completed'))} />)
    expect(words()).toEqual(['Running npm test'])
    expect(host.querySelector('.working-count')?.textContent).toBe('2 of 2')
  })

  it('never names a step of an earlier turn, and keeps that list one click away', () => {
    show(line('Running npm test', 'command', { earlier: true, open: true }))
    expect(words()).toEqual(['Running npm test'])
    expect(host.querySelector('.working-count')).toBeNull()
    expect(host.querySelector('.plan-steps-from')?.textContent).toBe('From an earlier turn')
    expect(host.querySelector('[data-status="in_progress"]')).toBeNull()
  })

  it('opens a running group of steps to the list first, then to what was done', () => {
    let toggled = 0
    const group = { id: 'g', kind: 'activity-group', turnId: 't', items: [{ id: 'a', kind: 'activity', activityKind: 'tool', activity: { id: 'a', kind: 'command', state: 'running', title: 'npm test', detail: { command: 'npm test' } } }], failed: 0, runningTitle: 'npm test' } as unknown as Parameters<typeof ActivitySummaryLine>[0]['group']
    const draw = (open: boolean) => show(<ActivitySummaryLine group={group} live={{ label: 'Running npm test', kind: 'command', since: null, plan: live({ open, onToggle: () => { toggled += 1 } }) }} />)
    draw(false)
    expect(host.querySelector('.plan-steps')).toBeNull()
    act(() => host.querySelector<HTMLButtonElement>('.activity-summary-toggle')!.click())
    expect(toggled).toBe(1)
    draw(true)
    expect(host.querySelectorAll('.plan-steps li')).toHaveLength(4)
    expect(host.querySelector('.plan-steps')!.compareDocumentPosition(host.querySelector('.activity-step-group')!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })
})
