import { describe, expect, it } from 'vitest'
import { currentReadings, usableWindows, usageGap } from './SidebarUsage'
import { mostPressingWindow, quotaRows, type QuotaProviderRow } from './quotaModel'

const now = Date.parse('2026-10-15T12:00:00Z')
const snapshot = (provider: string, used: number, label = '5-hour') => ({
  provider, fetchedAt: '2026-10-15T10:00:00Z', lastError: null,
  snapshot: { limits: [{ label, primary: { usedPercent: used, windowDurationMins: 300, resetsAt: '2026-10-15T13:00:00Z' } }] },
})

describe('mostPressingWindow', () => {
  it('returns the window closest to its limit across providers', () => {
    const rows = quotaRows([snapshot('claude', 31), snapshot('codex', 82), snapshot('opencode', 12)])
    const pressing = mostPressingWindow(rows)
    expect(pressing?.row.provider).toBe('codex')
    expect(pressing?.window.usedPercent).toBe(82)
  })

  it('is null when no provider reported a window', () => {
    expect(mostPressingWindow(quotaRows([]))).toBeNull()
    expect(mostPressingWindow(quotaRows([{ provider: 'claude', lastError: 'no_credentials', snapshot: { limits: [] } }]))).toBeNull()
  })
})

describe('currentReadings', () => {
  it('keeps the last reading of a failed check, and skips rows with no usable window', () => {
    const rows = quotaRows([
      snapshot('claude', 31),
      { ...snapshot('codex', 82), lastError: 'timeout' },
      { provider: 'opencode', lastError: 'no_credentials', snapshot: null },
    ])
    const kept = currentReadings(rows, now)
    expect(kept.map((row) => row.provider)).toEqual(['claude', 'codex'])
    expect(kept.find((row) => row.provider === 'codex')?.stale).toBe(true)
  })

  it('drops a window whose reset time has passed and keeps one still ahead', () => {
    const rows = quotaRows([{ provider: 'claude', fetchedAt: '2026-10-15T10:00:00Z', snapshot: { windows: [
      { id: 'old', kind: 'session', label: 'Old', usedPercent: 40, remainingPercent: 60, windowDurationMins: 300, resetsAt: '2026-10-15T11:00:00Z' },
      { id: 'ahead', kind: 'weekly', label: 'Ahead', usedPercent: 60, remainingPercent: 40, windowDurationMins: 10_080, resetsAt: '2026-10-15T13:00:00Z' },
    ] } }])
    const windows = usableWindows(rows[0], now)
    expect(windows.map((window) => window.label)).toEqual(['Ahead'])
    expect(currentReadings(quotaRows([{ provider: 'claude', snapshot: { windows: [
      { id: 'old', kind: 'session', label: 'Old', usedPercent: 40, remainingPercent: 60, windowDurationMins: 300, resetsAt: '2026-10-15T11:00:00Z' },
    ] } }]), now)).toEqual([])
  })
})

describe('usageGap', () => {
  const row = (extra: Partial<QuotaProviderRow>): QuotaProviderRow => ({
    key: 'claude:', provider: 'claude', accountId: '', accountLabel: null, name: 'Claude Code',
    windows: [], status: null, stale: false, readOff: false, signedOut: false, fetchedAt: null, resetCredits: null, ...extra,
  })
  it('gives one short reason and the right action for each no-reading case', () => {
    expect(usageGap(undefined)).toMatchObject({ reason: 'Usage is unavailable', action: 'panel' })
    expect(usageGap(row({ readOff: true, status: 'Usage reading is off' }))).toMatchObject({ reason: 'Usage reading is off', action: 'settings' })
    expect(usageGap(row({ signedOut: true, status: 'Sign-in needed' }))).toMatchObject({ reason: 'Sign in to see usage', action: 'panel' })
    expect(usageGap(row({ status: 'No subscription' }))).toMatchObject({ reason: 'No usage plan', action: 'panel' })
    expect(usageGap(row({ status: 'Unreadable' }))).toMatchObject({ reason: 'Usage is unreadable', action: 'panel' })
    expect(usageGap(row({ status: 'Timed out' }))).toMatchObject({ reason: 'Usage timed out', action: 'panel' })
    expect(usageGap(row({ status: 'Unavailable' }))).toMatchObject({ reason: 'Usage is unavailable', action: 'panel' })
    expect(usageGap(row({ windows: [{ key: 'a', id: 'primary', kind: 'session', label: 'Session', short: '5h', usedPercent: 30, remainingPercent: 70, resetsAt: '2026-10-15T11:00:00Z', durationMins: 300, refillPercent: 30 }] }))).toMatchObject({ reason: 'Usage is out of date', action: 'panel' })
  })
})
