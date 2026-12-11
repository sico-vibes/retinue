import { describe, expect, it } from 'vitest'
import { planCursor, type PlanStatus } from './TurnPlan'

const plan = (...statuses: PlanStatus[]) => ({ items: statuses.map((status, index) => ({ text: `Step ${index + 1}`, status })) })

describe('planCursor, where the step loader stands', () => {
  it('points at the first open step of a plan done in order', () => {
    expect(planCursor(plan('completed', 'completed', 'in_progress', 'pending'), false)).toBe(2)
    expect(planCursor(plan('pending', 'pending'), false)).toBe(0)
  })

  it('is past the end once every step is done, stopped or not', () => {
    expect(planCursor(plan('completed', 'completed'), false)).toBe(2)
    expect(planCursor(plan('completed', 'completed'), true)).toBe(2)
  })

  it('declines a step done after an open one, which the loader would draw as not done', () => {
    expect(planCursor(plan('completed', 'pending', 'completed'), false)).toBeNull()
  })

  it('declines a stopped turn with steps still open, which the loader would show as running', () => {
    expect(planCursor(plan('completed', 'in_progress', 'pending'), true)).toBeNull()
  })
})
