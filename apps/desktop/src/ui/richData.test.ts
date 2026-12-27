import { expect, it } from 'vitest'
import { niceTicks } from './richData'

it('puts the last mark of an axis at or above the highest value', () => {
  for (const [min, max] of [[0, 97], [0, 100], [0, 1_301], [0, .37], [-40, 62], [5, 5]] as const) {
    const ticks = niceTicks(min, max)
    expect(ticks[0], `${min} to ${max}`).toBeLessThanOrEqual(min)
    expect(ticks.at(-1), `${min} to ${max}`).toBeGreaterThanOrEqual(max)
    // One step past the value at most, or the bars would shrink to nothing.
    expect(ticks.at(-2)!, `${min} to ${max}`).toBeLessThan(Math.max(max, min + 1))
  }
})
