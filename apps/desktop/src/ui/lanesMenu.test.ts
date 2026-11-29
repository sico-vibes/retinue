import { describe, expect, it } from 'vitest'
import { laneId, normalizeLanes } from './LanesMenu'

describe('the Lanes menu (28 November 2026)', () => {
  it('makes a lane id the daemon accepts from any label', () => {
    expect(laneId('Frontend')).toBe('frontend')
    expect(laneId('  Docs & release notes! ')).toBe('docs-release-notes')
    expect(laneId('!!!')).toBe('lane')
    expect(laneId('x'.repeat(80))).toHaveLength(40)
  })
  it('keeps only well-formed rows from the daemon and its sentence for an unusable lane', () => {
    const rows = normalizeLanes({ lanes: [
      { id: 'frontend', label: 'Frontend', source: 'project', usable: true, described: 'Claude · Opus', provider: 'claude', model: 'claude-opus-5-5' },
      { id: 'testing', label: 'Testing', source: 'chat', usable: false, unusableReason: 'Gemini CLI is not set up on this computer' },
      { label: 'no id' }, null,
    ] })
    expect(rows.map((row) => [row.id, row.source, row.usable])).toEqual([['frontend', 'project', true], ['testing', 'chat', false]])
    expect(rows[1].unusableReason).toBe('Gemini CLI is not set up on this computer')
  })
})
