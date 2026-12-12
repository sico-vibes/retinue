import { describe, expect, it } from 'vitest'
import { transcriptAnchorMessageId, transcriptOldestMessageId } from './transcriptWindow'

describe('transcript anchors and the page cursor', () => {
  it('reads the message id a jump anchor names', () => {
    expect(transcriptAnchorMessageId('conversation-message-' + encodeURIComponent('message:abc-123'))).toBe('abc-123')
    expect(transcriptAnchorMessageId('conversation-message-' + encodeURIComponent('tool:t1'))).toBeNull()
    expect(transcriptAnchorMessageId('conversation-message-%E0%A4%A')).toBeNull()
    expect(transcriptAnchorMessageId('elsewhere')).toBeNull()
  })

  it('resumes before the oldest message the window holds', () => {
    expect(transcriptOldestMessageId([{ id: 'm1' }, { id: 'm2' }])).toBe('m1')
    expect(transcriptOldestMessageId([])).toBeNull()
    expect(transcriptOldestMessageId(undefined)).toBeNull()
  })
})
