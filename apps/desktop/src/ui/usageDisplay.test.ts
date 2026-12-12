import { describe, expect, it } from 'vitest'
import { forcedDisplay } from './usageDisplay'

describe('usage display choice', () => {
  it('reads the forced demo choice from the URL', () => {
    expect(forcedDisplay('?usage-display=left')).toBe(false)
    expect(forcedDisplay('?usage-display=used')).toBe(true)
    expect(forcedDisplay('?usage-display=other')).toBeNull()
    expect(forcedDisplay('?usage-display')).toBeNull()
    expect(forcedDisplay('')).toBeNull()
  })
})
