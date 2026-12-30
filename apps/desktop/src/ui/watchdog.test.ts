import { describe, expect, it } from 'vitest'
import { deriveCompanionStatus } from './companionStatus'
import { DEFAULT_EXPERIMENTS } from './experiments'
import { buildConversationItems } from './conversation'
import { limitResetTime } from './usageLimitSend'

describe('P8 watchdog presentation', () => {
  it('shows a usage reset in the companion and defaults recovery on', () => {
    const status = deriveCompanionStatus({ connected: true, runtime: { id: 'r', provider: 'codex', status: 'online' }, session: { id: 's', runtimeId: 'r', state: 'limited', limitedUntil: '2026-10-18T12:00:00Z' } })
    expect(status.mood).toBe('rate_limited')
    expect(status.label).toContain('Limited until')
    // One short time everywhere: no year and no seconds in a sidebar row.
    expect(status.label).toBe(`Limited until ${limitResetTime('2026-10-18T12:00:00Z')}`)
    expect(status.label).not.toMatch(/2026|:\d\d:\d\d/)
    expect(DEFAULT_EXPERIMENTS.resumeAfterUsageLimits).toBe(true)
  })
  it('keeps the watchdog reason alongside automatic recovery', () => {
    const items = buildConversationItems({ id: 's', runtimeId: 'r', messages: [{ id: 'n', role: 'notice', content: 'Retrying (2 of 3)…' }], turns: [{ id: 't', state: 'error', recoveryHandled: true }] })
    expect(items.some(item => item.kind === 'activity' && item.id === 'turn-error:t')).toBe(true)
  })
})
