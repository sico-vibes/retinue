import { describe, expect, it } from 'vitest'
import type { Session } from '../types'
import { lastTurnChanges, lastTurnEdits } from './ChangeBanner'
import { reviewFiles } from './ChangeReview'

const base = (extra: Partial<Session>): Session => ({ id: 's', runtimeId: 'rt', state: 'completed', ...extra })

describe('change banner', () => {
  const turns = [{ id: 't1', state: 'completed' }, { id: 't2', state: 'completed' }]
  const files = [
    { id: 'f1', turnId: 't1', path: 'old.ts', detail: { diff: '@@ -1 +1 @@\n-a\n+b' } },
    { id: 'f2', turnId: 't2', path: 'src/a.ts', detail: { diff: '@@ -1 +1,2 @@\n+x\n+y' } },
    { id: 'f3', turnId: 't2', path: 'src/a.ts', detail: { diff: '@@ -1 +1 @@\n-x\n+z' } },
    { id: 'f4', turnId: 't2', path: 'gone.ts', detail: { reverted: true } },
  ]

  it('shows only the latest finished turn, one row per path, without reverted files', () => {
    expect(lastTurnChanges(base({ turns, files })).map((file) => file.id)).toEqual(['f3'])
  })

  it('sums every edit of a file, the same totals as the review card', () => {
    const edits = lastTurnEdits(base({ turns, files }))
    expect(edits.map((file) => file.id)).toEqual(['f2', 'f3'])
    const [row] = reviewFiles(edits, [])
    expect([row.path, row.added, row.removed, row.edits.length]).toEqual(['src/a.ts', 3, 1, 2])
  })

  it('stays quiet while a turn is running', () => {
    expect(lastTurnChanges(base({ turns, files, state: 'working' }))).toEqual([])
    expect(lastTurnChanges(base({ turns: [...turns.slice(0, 1), { id: 't2', state: 'working' }], files }))).toEqual([])
    expect(lastTurnChanges(null)).toEqual([])
  })
})
