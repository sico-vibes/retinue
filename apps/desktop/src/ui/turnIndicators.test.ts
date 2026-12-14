import { describe, expect, it } from 'vitest'
import { composerPillFor, reasoningIndicatorFor, thinkingLoaderFor, thinkingLoaderForTurn } from './turnIndicators'
import { THINKING_LOADER_IDS } from './kits/amicro/thinking-loaders/ids'
import type { Session } from '../types'

const start = '2026-12-10T16:00:00Z'
const now = Date.parse('2026-12-10T16:01:05Z')
const turn = { id: 'current', state: 'working', createdAt: start }
const thought = { role: 'reasoning', turnId: 'current', status: 'streaming', content: 'Checking the input.', createdAt: '2026-12-10T16:01:00Z' }
const working: Pick<Session, 'state' | 'turns' | 'messages' | 'tools'> = { state: 'working', turns: [turn], messages: [] }
const command = [{ id: 'tool-1', kind: 'commandExecution', title: 'npm test', state: 'running', detail: { command: 'npm test' } }]

describe('composerPillFor', () => {
  it('shows elapsed turn time for working, thinking, and waiting for the owner', () => {
    expect(composerPillFor(working, now)).toMatchObject({ state: 'working', seconds: 65, activity: 'working', turnId: 'current' })
    expect(composerPillFor({ ...working, messages: [thought] }, now)).toMatchObject({ state: 'thinking', seconds: 65, activity: 'thinking' })
    expect(composerPillFor({ ...working, state: 'waiting_permission', messages: [thought] }, now)).toMatchObject({ state: 'waiting', seconds: 65, activity: 'waiting' })
  })

  it('names the kind of step a running tool is, from the daemon record', () => {
    expect(composerPillFor({ ...working, tools: command as unknown as Session['tools'] }, now)?.activity).toBe('command')
  })

  it('allows an observed zero seconds and refuses an absent, invalid, or future clock', () => {
    expect(composerPillFor(working, Date.parse(start))).toMatchObject({ state: 'working', seconds: 0 })
    for (const createdAt of [undefined, 'bad time', '2026-12-10T16:02:00Z']) {
      expect(composerPillFor({ ...working, turns: [{ ...turn, createdAt }] }, now)).toBeNull()
    }
    expect(composerPillFor(working, NaN)).toBeNull()
  })

  it('requires an active session and its latest live turn', () => {
    expect(composerPillFor(null, now)).toBeNull()
    expect(composerPillFor({ ...working, turns: [] }, now)).toBeNull()
    expect(composerPillFor({ ...working, turns: [turn, { id: 'finished', state: 'completed', createdAt: start }] }, now)).toBeNull()
    for (const state of ['idle', 'starting', 'cancelling', 'completed', 'limited', 'retrying']) {
      expect(composerPillFor({ ...working, state }, now)).toBeNull()
    }
  })

  it('keeps working when the latest output is an answer or the thought is settled or from another turn', () => {
    const answer = { role: 'assistant', turnId: turn.id, status: 'streaming' }
    for (const messages of [[thought, answer], [{ ...thought, status: 'completed' }], [{ ...thought, turnId: 'earlier' }]]) {
      expect(composerPillFor({ ...working, messages }, now)?.state).toBe('working')
    }
  })
})

describe('reasoningIndicatorFor', () => {
  it('shows seconds since the current streamed thought, independently of the turn clock', () => {
    expect(reasoningIndicatorFor({ ...working, messages: [thought] }, turn.id, now)).toBe(5)
  })

  it('requires the active group, reasoning text, a live stream, and a recorded timestamp', () => {
    for (const message of [{ ...thought, content: ' ' }, { ...thought, createdAt: undefined }, { ...thought, createdAt: 'bad' }, { ...thought, createdAt: '2026-12-10T16:02:00Z' }, { ...thought, status: 'completed' }]) {
      expect(reasoningIndicatorFor({ ...working, messages: [message] }, turn.id, now)).toBeNull()
    }
    expect(reasoningIndicatorFor({ ...working, messages: [thought] }, 'earlier', now)).toBeNull()
    expect(reasoningIndicatorFor({ ...working, messages: [thought, { role: 'assistant', turnId: turn.id }] }, turn.id, now)).toBeNull()
  })

  it('stops the indicator when the session waits for the owner or ends', () => {
    for (const state of ['waiting_permission', 'idle', 'completed', 'cancelling']) {
      expect(reasoningIndicatorFor({ ...working, state, messages: [thought] }, turn.id, now)).toBeNull()
    }
  })
})

describe('thinking loaders', () => {
  it('gives a turn the same one of the ten marks every time', () => {
    for (const id of ['current', 'scene-turn', 'turn-42', 'a'.repeat(200)]) {
      expect(thinkingLoaderForTurn(id)).toBe(thinkingLoaderForTurn(id))
      expect(THINKING_LOADER_IDS).toContain(thinkingLoaderForTurn(id))
    }
    const spread = new Set(Array.from({ length: 40 }, (_, index) => thinkingLoaderForTurn(`turn-${index}`)))
    expect(spread.size).toBeGreaterThan(3)
  })

  it('follows the real state, seeds per turn, or draws nothing when off', () => {
    expect(thinkingLoaderFor('follow', 'command', 'current')).toBe('bouncing-square')
    expect(thinkingLoaderFor('follow', 'read', 'current')).toBe('flip-square')
    expect(thinkingLoaderFor('follow', 'waiting', 'current')).toBe('floating-diamonds')
    expect(thinkingLoaderFor('random', 'working', 'current')).toBe(thinkingLoaderForTurn('current'))
    expect(thinkingLoaderFor('random', 'working', null)).toBeNull()
    expect(thinkingLoaderFor('off', 'command', 'current')).toBeNull()
  })
})
