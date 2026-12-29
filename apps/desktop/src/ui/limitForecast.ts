// How long a plan limit lasts at the pace it has been used so far (22 December 2026, C-21). Everything here is worked
// out from the three numbers the provider reported (used, length, reset); when one is missing, nothing is forecast.
import { formatClock } from './clock'
import type { QuotaProviderRow, QuotaWindowRow } from './quotaModel'

/** Too early in a window, one busy minute would look like a trend. */
const MIN_ELAPSED = 0.05

export interface LimitForecast {
  /** "Runs out about 13:40", the part shown in amber; null when it lasts. */
  warning: string | null
  /** The rest of the sentence, or the whole of it. */
  text: string
  /** When it is gone: now for a used-up limit, null when it lasts or that is not known. */
  runsOutAt: number | null
}

/** "1 h 40 min", "25 min", "2 days 3 h". */
export function spanLabel(ms: number): string {
  const minutes = Math.max(1, Math.round(ms / 60_000)), hours = Math.floor(minutes / 60), days = Math.floor(hours / 24)
  if (days) return `${days} ${days === 1 ? 'day' : 'days'}${hours % 24 ? ` ${hours % 24} h` : ''}`
  return hours ? `${hours} h${minutes % 60 ? ` ${minutes % 60} min` : ''}` : `${minutes} min`
}

export function limitForecast(window: Pick<QuotaWindowRow, 'usedPercent' | 'resetsAt' | 'durationMins'>, now = Date.now()): LimitForecast {
  const reset = window.resetsAt ? Date.parse(window.resetsAt) : NaN
  const known = Number.isFinite(reset) && reset > now
  if (window.usedPercent >= 100) return { warning: 'Used up', text: known ? `until the reset at ${formatClock(reset, now)}` : '', runsOutAt: now }
  if (!known) return { warning: null, text: '', runsOutAt: null }
  const length = (window.durationMins ?? 0) * 60_000
  const elapsed = length - (reset - now)
  if (!length || elapsed < length * MIN_ELAPSED) return { warning: null, text: `Resets at ${formatClock(reset, now)}`, runsOutAt: null }
  const runsOutAt = window.usedPercent > 0 ? now + (100 - window.usedPercent) * elapsed / window.usedPercent : Infinity
  if (runsOutAt >= reset) return { warning: null, text: `Lasts until the reset at ${formatClock(reset, now)}`, runsOutAt: null }
  return { warning: `Runs out about ${formatClock(runsOutAt, now)}`, text: `${spanLabel(reset - runsOutAt)} early`, runsOutAt }
}

/** Soonest to run out first, then the least left; an account that reported nothing goes last. */
export function bySoonest(now: number) {
  const key = (row: QuotaProviderRow): [number, number] => row.windows.length === 0 ? [Infinity, Infinity]
    : [row.stale ? Number.MAX_SAFE_INTEGER : Math.min(...row.windows.map((window) => limitForecast(window, now).runsOutAt ?? Number.MAX_SAFE_INTEGER)), Math.min(...row.windows.map((window) => window.remainingPercent))]
  return (a: QuotaProviderRow, b: QuotaProviderRow) => { const [x, y] = [key(a), key(b)]; return x[0] === y[0] ? x[1] === y[1] ? 0 : x[1] - y[1] : x[0] - y[0] }
}
