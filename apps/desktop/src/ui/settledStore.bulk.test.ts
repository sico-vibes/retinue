// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
vi.mock('../tauri', () => ({ rpc: vi.fn() }))
import { rpc } from '../tauri'
import { importLegacyChoices, isSettled, resetSettledChoices, settleConversations, SETTLE_BATCH } from './settledStore'
import { durationLabel, hoursSetting } from './SettingsSheet'
import type { Session } from '../types'

const mocked = vi.mocked(rpc)
const recent = (id: string, over: Partial<Session> = {}) => ({ id, state: 'idle', lastMessageAt: new Date().toISOString(), ...over }) as Session

describe('settle in the daemon (14 December 2026)', () => {
  beforeEach(() => { mocked.mockReset(); window.localStorage.clear(); resetSettledChoices() })

  it('sends many chats in batches the daemon accepts', async () => {
    mocked.mockResolvedValue({ sessions: [], skipped: [] })
    const ids = Array.from({ length: SETTLE_BATCH + 3 }, (_, index) => `s${index}`)
    await settleConversations(ids, 'settled')
    expect(mocked).toHaveBeenCalledTimes(2)
    expect(mocked.mock.calls[0]).toEqual(['session.settle', { ids: ids.slice(0, SETTLE_BATCH), choice: 'settled' }])
    expect((mocked.mock.calls[1][1] as { ids: string[] }).ids).toHaveLength(3)
  })

  it('reads the choice from the daemon row', () => {
    expect(isSettled(recent('a', { settleChoice: 'settled' }), Date.now(), {})).toBe(true)
    expect(isSettled(recent('a', { settleChoice: 'settled' }), Date.now(), { a: 'active' })).toBe(false)
  })

  it('keeps the old localStorage behaviour on a daemon without session.settle', async () => {
    mocked.mockRejectedValue(Object.assign(new Error('unknown method'), { code: 'unsupported' }))
    await settleConversations(['a'], 'settled')
    expect(JSON.parse(window.localStorage.getItem('retinue.conversations.settled') ?? '{}')).toEqual({ a: 'settled' })
  })

  it('moves the old choices over once and forgets them', async () => {
    window.localStorage.setItem('retinue.conversations.settled', JSON.stringify({ a: 'settled', b: 'active' }))
    resetSettledChoices()
    mocked.mockResolvedValue({ imported: 2 })
    await importLegacyChoices()
    expect(mocked).toHaveBeenCalledWith('session.settle.import', { choices: { a: 'settled', b: 'active' } })
    expect(window.localStorage.getItem('retinue.conversations.settled')).toBeNull()
    expect(window.localStorage.getItem('retinue.conversations.settled.imported')).toBe('1')
  })
})

describe('timer settings', () => {
  it('say durations in words', () => {
    expect(durationLabel(1)).toBe('1 hour')
    expect(durationLabel(24)).toBe('1 day')
    expect(durationLabel(336)).toBe('2 weeks')
    expect(durationLabel(720)).toBe('1 month')
    expect(durationLabel(8760)).toBe('1 year')
  })
  it('fall back outside the daemon range', () => {
    expect(hoursSetting(0, 24, 720)).toBe(24)
    expect(hoursSetting(721, 24, 720)).toBe(24)
    expect(hoursSetting(48, 24, 720)).toBe(48)
  })
})
