import { describe, expect, it } from 'vitest'
import { formatTime } from './clock'
import { bySoonest, limitForecast, spanLabel } from './limitForecast'
import type { QuotaProviderRow, QuotaWindowRow } from './quotaModel'

const NOW = new Date(2026, 9, 12, 12, 0).getTime()
/** A five-hour window with `left` minutes to its reset. */
const five = (usedPercent: number, left: number) => ({ usedPercent, durationMins: 300, resetsAt: new Date(NOW + left * 60_000).toISOString() })

describe('limit forecast', () => {
  it('lasts until the reset when the pace is slower than the window', () => {
    expect(limitForecast(five(31, 200), NOW)).toEqual({ warning: null, text: `Lasts until the reset at ${formatTime(new Date(NOW + 200 * 60_000))}`, runsOutAt: null })
  })
  it('says when it runs out and how early', () => {
    // 100 minutes in, half used: the other half goes in another 100, and the reset is 200 away.
    const forecast = limitForecast(five(50, 200), NOW)
    expect(forecast.warning).toBe(`Runs out about ${formatTime(new Date(NOW + 100 * 60_000))}`)
    expect(forecast.text).toBe('1 h 40 min early')
  })
  it('forecasts nothing from too little, or from numbers the provider did not send', () => {
    expect(limitForecast(five(4, 298), NOW).text).toMatch(/^Resets at/)
    expect(limitForecast({ usedPercent: 50, durationMins: null, resetsAt: five(0, 90).resetsAt }, NOW).text).toMatch(/^Resets at/)
    expect(limitForecast({ usedPercent: 50, durationMins: 300, resetsAt: null }, NOW)).toEqual({ warning: null, text: '', runsOutAt: null })
    expect(limitForecast(five(0, 100), NOW).text).toMatch(/^Lasts until/)
  })
  it('says a full limit is used up', () => {
    expect(limitForecast(five(100, 60), NOW)).toEqual({ warning: 'Used up', text: `until the reset at ${formatTime(new Date(NOW + 3_600_000))}`, runsOutAt: NOW })
  })
  it('writes spans in words', () => {
    expect([spanLabel(25 * 60_000), spanLabel(3_600_000), spanLabel(51 * 3_600_000)]).toEqual(['25 min', '1 h', '2 days 3 h'])
  })
  it('puts the soonest to run out first and an account with no reading last', () => {
    const row = (key: string, windows: ReturnType<typeof five>[]) => ({ key, stale: false, windows: windows.map((window) => ({ ...window, remainingPercent: 100 - window.usedPercent }) as QuotaWindowRow) }) as QuotaProviderRow
    const rows = [row('none', []), row('calm', [five(20, 100)]), row('less left', [five(60, 60)]), row('soon', [five(50, 200)]), row('gone', [five(100, 60)])]
    expect(rows.sort(bySoonest(NOW)).map((item) => item.key)).toEqual(['gone', 'soon', 'less left', 'calm', 'none'])
  })
})
