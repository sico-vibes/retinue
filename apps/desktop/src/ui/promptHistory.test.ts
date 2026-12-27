import { describe, expect, it } from 'vitest'
import type { ChatMessage } from '../types'
import { recallPrompt, sentPrompts } from './promptHistory'

const sent = (content: string, meta?: object) => ({ role: 'user', content, ...(meta ? { meta } : {}) }) as unknown as ChatMessage

describe('earlier prompts with the arrow keys', () => {
  it('lists what the owner sent, newest first, without repeats or messages Retinue wrote', () => {
    expect(sentPrompts([sent('one'), { role: 'assistant', content: 'reply' } as ChatMessage, sent('two'), sent('one'), sent('Please continue.', { kind: 'auto_retry' })])).toEqual(['one', 'two'])
  })
  it('steps back and forward, and ends on an empty box', () => {
    const prompts = ['newest', 'older']
    expect(recallPrompt('ArrowUp', '', prompts)).toBe('newest')
    expect(recallPrompt('ArrowUp', 'newest', prompts)).toBe('older')
    expect(recallPrompt('ArrowUp', 'older', prompts)).toBeNull()
    expect(recallPrompt('ArrowDown', 'older', prompts)).toBe('newest')
    expect(recallPrompt('ArrowDown', 'newest', prompts)).toBe('')
  })
  it('never touches a draft', () => {
    expect(recallPrompt('ArrowUp', 'half a thought', ['newest'])).toBeNull()
    expect(recallPrompt('ArrowDown', '', ['newest'])).toBeNull()
  })
})
