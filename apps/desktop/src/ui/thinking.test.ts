import { describe, expect, it } from 'vitest'
import { lastSentence, thoughtsByTurn } from './thinking'

describe('the thinking line (28 November 2026)', () => {
  it('keeps only the last sentence, on one line, without markdown', () => {
    expect(lastSentence('The handler runs late. **Checking it.** I should make the link first.')).toBe('I should make the link first.')
    expect(lastSentence('one   line\n\nonly')).toBe('one line only')
    expect(lastSentence('')).toBeNull()
    expect(lastSentence('x'.repeat(400))?.length).toBe(300)
  })
  it('takes the newest thought of each turn and counts them', () => {
    const map = thoughtsByTurn({ messages: [
      { id: 'a', role: 'thinking', turnId: 't1', content: 'First.' },
      { id: 'b', role: 'assistant', turnId: 't1', content: 'Reply.' },
      { id: 'c', role: 'reasoning', turnId: 't1', content: 'Second.' },
      { id: 'd', role: 'thinking', turnId: 't2', content: '   ' },
    ] } as never)
    expect(map.get('t1')).toEqual({ text: 'Second.', count: 2, texts: ['First.', 'Second.'], seconds: null })
    expect(map.has('t2')).toBe(false)
  })
})
