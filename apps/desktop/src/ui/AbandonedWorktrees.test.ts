import { describe, expect, it } from 'vitest'
import { workUnknown, wouldLose } from './AbandonedWorktrees'

describe('leftover task copies', () => {
  it('treats a copy whose git state could not be read as unknown', () => {
    expect(workUnknown({ dirtyFiles: null, commitsAhead: null, workUnknown: true })).toBe(true)
    expect(workUnknown({ dirtyFiles: 0, commitsAhead: null })).toBe(true)
    expect(workUnknown({ dirtyFiles: 0, commitsAhead: 0 })).toBe(false)
  })

  it('names what would be lost, and nothing for unknown counts', () => {
    expect(wouldLose({ dirtyFiles: 2, commitsAhead: 3 }, true)).toBe('2 uncommitted files and 3 commits')
    expect(wouldLose({ dirtyFiles: 0, commitsAhead: 3 }, false)).toBeNull()
    expect(wouldLose({ dirtyFiles: null, commitsAhead: null }, true)).toBeNull()
  })
})
