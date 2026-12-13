import { describe, expect, it } from 'vitest'
import { quotaRows, quotaTone, resetIn, updatedAgo } from './quotaModel'

const now = Date.parse('2026-10-10T12:00:00Z')

describe('quota display model', () => {
  it('names windows by duration and orders supported providers', () => {
    const rows = quotaRows([
      { provider:'opencode', snapshot:{ limits:[{ label:'5-hour', primary:{ usedPercent:3, windowDurationMins:300 } }, { label:'Monthly', primary:{ usedPercent:16, windowDurationMins:null } }] } },
      { provider:'generic', snapshot:{ limits:[{ label:'Other', primary:{ usedPercent:9 } }] } },
      { provider:'claude', snapshot:{ limits:[{ label:'Claude Code', primary:{ usedPercent:1, windowDurationMins:300 }, secondary:{ usedPercent:27, windowDurationMins:10080 } }, { label:'Claude Opus', primary:{ usedPercent:12, windowDurationMins:10080 } }] } },
      { provider:'codex', snapshot:{ limits:[{ label:'Codex', primary:{ usedPercent:140, windowDurationMins:300 } }] } },
    ])
    expect(rows.map((row) => row.provider)).toEqual(['claude', 'codex', 'opencode'])
    expect(rows[0].windows.map((window) => [window.label, window.short, window.usedPercent])).toEqual([['Session', '5h', 1], ['Weekly', 'wk', 27], ['Weekly · Opus', 'Opus', 12]])
    expect(rows[1].windows[0].usedPercent).toBe(100)
    expect(rows[2].windows.map((window) => window.short)).toEqual(['5h', '30d'])
  })

  it('keeps failures visible without inventing values', () => {
    const [missing, stale] = quotaRows([
      { provider:'claude', lastError:'unauthorized', snapshot:null },
      { provider:'codex', lastError:'timeout', snapshot:{ limits:[{ label:'Codex', primary:{ usedPercent:5, windowDurationMins:300 } }] } },
    ])
    expect(missing).toMatchObject({ windows:[], status:'Sign-in needed', stale:false })
    expect(stale).toMatchObject({ status:'Timed out', stale:true })
    expect(quotaRows([{ provider:'codex', snapshot:{ limits:[{ label:'Codex', primary:{ usedPercent:'50' } }] } }])[0]).toMatchObject({ windows:[], status:'Unavailable' })
    // A provider whose CLI reports no sign-in says so instead of a generic failure.
    expect(quotaRows([{ provider:'claude', lastError:'unavailable', snapshot:null }], ['claude'])[0].status).toBe('Sign-in needed')
    expect(quotaRows([{ provider:'claude', lastError:'unavailable', snapshot:null }])[0].status).toBe('Unavailable')
  })

  it('groups one row per provider and account and keeps named windows', () => {
    const rows = quotaRows([
      { provider:'antigravity', accountId:'', lastError:'signed_out', snapshot:null },
      { provider:'claude', accountId:'', snapshot:{ windows:[
        { id:'five_hour', kind:'session', label:'Session', usedPercent:31, remainingPercent:69, resetsAt:'2026-10-10T16:00:00Z', windowDurationMins:300 },
      ], resetCredits:{ availableCount:2, nextCreditId:'g1', nextExpiresAt:null, options:[{ creditId:'g1', kind:'session', label:'5-hour reset', description:'Refills your 5-hour limit.', availableCount:2, expiresAt:null }] } } },
      { provider:'claude', accountId:'acct', snapshot:{ windows:[
        { id:'five_hour', kind:'session', label:'Session', usedPercent:58, remainingPercent:42, resetsAt:'2026-10-10T15:00:00Z', windowDurationMins:300 },
      ] } },
      { provider:'grok', accountId:'', snapshot:{ windows:[{ id:'subscription', kind:'weekly', label:'Weekly', usedPercent:18, windowDurationMins:10_080 }] } },
      { provider:'codex', accountId:'', snapshot:{ windows:[{ id:'primary', kind:'session', label:'Session', usedPercent:0, windowDurationMins:300 }] } },
      { provider:'opencode', accountId:'', snapshot:{ windows:[{ id:'monthly', kind:'monthly', label:'Monthly', usedPercent:16, windowDurationMins:43_200 }] } },
    ], [], [{ id:'acct', provider:'claude', name:'Work' }])
    expect(rows.map((item) => `${item.provider}:${item.accountId}`)).toEqual(['claude:', 'claude:acct', 'codex:', 'opencode:', 'grok:', 'antigravity:'])
    expect(rows[1].accountLabel).toBe('Work')
    expect(rows[2].windows[0]).toMatchObject({ label:'Session', remainingPercent:100, refillPercent:0 })
    expect(rows[3].windows[0]).toMatchObject({ short:'30d', kind:'monthly' })
    expect(rows[4].windows[0]).toMatchObject({ short:'wk' })
    expect(rows[5]).toMatchObject({ signedOut:true, status:'Signed out', windows:[] })
    expect(rows[0].resetCredits?.availableCount).toBe(2)
    expect(rows[0].resetCredits?.options[0]).toMatchObject({ creditId:'g1', label:'5-hour reset' })
    // The hatched refill is the used part that returns at the reset.
    expect(rows[0].windows[0].refillPercent).toBe(31)
  })

  it('formats reset countdowns, freshness and tone thresholds', () => {
    expect(resetIn('2026-10-10T16:59:00Z', now)).toBe('4h 59m')
    expect(resetIn('2026-10-14T15:00:00Z', now)).toBe('4d 3h')
    expect(resetIn('2026-10-10T12:00:20Z', now)).toBe('1m')
    expect(resetIn('2026-10-10T11:00:00Z', now)).toBe('now')
    expect(resetIn(null, now)).toBeNull()
    expect(resetIn('not a date', now)).toBeNull()
    expect(updatedAgo('2026-10-10T11:59:30Z', now)).toBe('Updated just now')
    expect(updatedAgo('2026-10-10T11:30:00Z', now)).toBe('Updated 30m ago')
    expect(updatedAgo('2026-10-10T09:00:00Z', now)).toBe('Updated 3h ago')
    expect([quotaTone(69), quotaTone(70), quotaTone(90)]).toEqual(['normal', 'warning', 'critical'])
  })
})
