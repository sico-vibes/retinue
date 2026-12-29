// @vitest-environment happy-dom
// The task list as one quiet line of the conversation (owner, 29 December 2026).
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { TurnPlan, type PlanStatus } from './TurnPlan'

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
