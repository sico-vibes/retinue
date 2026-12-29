// Friendly schedule presets for automations. The daemon stores a 5-field cron
// expression plus an IANA zone, or a one-time instant; this file maps between
// those and the handful of choices the editor offers.

import { entityNoun } from './vocabulary'
import { themeStyle } from '../blob/retinue'
import { formatDay, formatHourMinute, formatTime } from './clock'

export type SchedulePreset = 'daily' | 'weekdays' | 'weekly' | 'hours' | 'once' | 'custom'

export interface ScheduleDraft {
  preset: SchedulePreset
  /** `HH:MM`, 24-hour, for daily, weekdays and weekly. */
  time: string
  /** 0 (Sunday) to 6 (Saturday), for weekly. */
  weekday: number
  /** 1 to 12, for "every N hours". */
  everyHours: number
  /** `YYYY-MM-DDTHH:mm`, local, for one-time. */
  onceAt: string
  cron: string
  timezone: string
}

export type DaemonSchedule =
  | { kind: 'cron'; cron: string; timezone: string }
  | { kind: 'once'; at: string }

export const WEEKDAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'] as const

const pad = (value: number) => String(value).padStart(2, '0')
const TIME = /^([01]?\d|2[0-3]):([0-5]\d)$/

export function localTimeZone(): string {
  try { return Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC' } catch { return 'UTC' }
}

export function defaultDraft(timezone = localTimeZone()): ScheduleDraft {
  return { preset: 'daily', time: '09:00', weekday: 1, everyHours: 6, onceAt: '', cron: '0 9 * * *', timezone }
}

/** The cron a preset stands for; `null` when the draft is incomplete or invalid. */
export function presetCron(draft: ScheduleDraft): string | null {
  const match = TIME.exec(draft.time)
  const [hour, minute] = match ? [Number(match[1]), Number(match[2])] : [null, null]
  switch (draft.preset) {
    case 'daily': return hour === null ? null : `${minute} ${hour} * * *`
    case 'weekdays': return hour === null ? null : `${minute} ${hour} * * 1-5`
    case 'weekly': return hour === null || draft.weekday < 0 || draft.weekday > 6 ? null : `${minute} ${hour} * * ${draft.weekday}`
    case 'hours': return draft.everyHours >= 1 && draft.everyHours <= 12 ? `0 */${draft.everyHours} * * *` : null
    case 'custom': return draft.cron.trim().split(/\s+/).length === 5 ? draft.cron.trim().replace(/\s+/g, ' ') : null
    default: return null
  }
}

/** Builds the daemon schedule from the draft, or `null` while it is not valid yet. */
export function draftToSchedule(draft: ScheduleDraft): DaemonSchedule | null {
  if (draft.preset === 'once') {
    const at = new Date(draft.onceAt)
    return draft.onceAt && !Number.isNaN(at.getTime()) ? { kind: 'once', at: at.toISOString() } : null
  }
  const cron = presetCron(draft)
  return cron ? { kind: 'cron', cron, timezone: draft.timezone } : null
}

/** Recognises the editor's own presets so an existing schedule opens on the right choice. */
export function scheduleToDraft(schedule: DaemonSchedule, fallbackZone = localTimeZone()): ScheduleDraft {
  const base = defaultDraft(fallbackZone)
  if (schedule.kind === 'once') {
    const at = new Date(schedule.at)
    const local = Number.isNaN(at.getTime()) ? '' : `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}T${pad(at.getHours())}:${pad(at.getMinutes())}`
    return { ...base, preset: 'once', onceAt: local }
  }
  const draft: ScheduleDraft = { ...base, preset: 'custom', cron: schedule.cron, timezone: schedule.timezone }
  const parts = schedule.cron.trim().split(/\s+/)
  if (parts.length !== 5) return draft
  const [minute, hour, dom, month, dow] = parts
  const num = (value: string) => /^\d{1,2}$/.test(value) ? Number(value) : null
  const everyHours = /^\*\/(\d{1,2})$/.exec(hour)
  if (minute === '0' && everyHours && dom === '*' && month === '*' && dow === '*') {
    const n = Number(everyHours[1])
    if (n >= 1 && n <= 12) return { ...draft, preset: 'hours', everyHours: n }
  }
  const m = num(minute)
  const h = num(hour)
  if (m !== null && h !== null && m <= 59 && h <= 23 && dom === '*' && month === '*') {
    const time = `${pad(h)}:${pad(m)}`
    if (dow === '*') return { ...draft, preset: 'daily', time }
    if (dow === '1-5') return { ...draft, preset: 'weekdays', time }
    const day = num(dow)
    if (day !== null && day >= 0 && day <= 6) return { ...draft, preset: 'weekly', time, weekday: day }
  }
  return draft
}

const ordinal = (n: number) => `${n}${n % 10 === 1 && n !== 11 ? 'st' : n % 10 === 2 && n !== 12 ? 'nd' : n % 10 === 3 && n !== 13 ? 'rd' : 'th'}`
const STEP = /^\*\/(\d{1,2})$/
const list = (words: string[]) => words.length < 2 ? words.join('') : `${words.slice(0, -1).join(', ')} and ${words.at(-1)}`

/** The words for the cron shapes people and employees really write; null when only the code says it exactly. */
function cronWords(cron: string): string | null {
  const parts = cron.trim().split(/\s+/)
  if (parts.length !== 5) return null
  const [minute, hour, dom, month, dow] = parts
  if (month !== '*') return null
  const days = dow === '*' ? '' : dow === '1-5' ? 'Weekdays' : /^(0,6|6,0|6,7)$/.test(dow) ? 'Weekends' : /^[0-7](,[0-7])+$/.test(dow) ? list(dow.split(',').map((day) => WEEKDAYS[Number(day) % 7])) : /^[0-7]$/.test(dow) ? `${WEEKDAYS[Number(dow) % 7]}s` : null
  if (days === null || (days && dom !== '*')) return null
  const every = STEP.exec(minute), span = /^(\d{1,2})-(\d{1,2})$/.exec(hour), hours = STEP.exec(hour)
  const clock = (h: number, m: number) => h <= 23 && m <= 59 ? formatHourMinute(`${pad(h)}:${pad(m)}`) : null
  if (dom === '*' && (every && 60 % Number(every[1]) === 0 || minute === '*' || /^\d{1,2}$/.test(minute))) {
    const n = every ? Number(every[1]) : minute === '*' ? 1 : 60, past = n === 60 ? Number(minute) || 0 : 0
    const on = days ? ` on ${days.startsWith('Week') ? days.toLowerCase() : days}` : ''
    const pace = n === 1 ? 'Every minute' : n === 60 ? `Every hour${past ? `, ${past} min past` : ''}` : `Every ${n} minutes`
    if (hour === '*') return pace + on
    if (hours && n === 60 && !past && 24 % Number(hours[1]) === 0) return `${Number(hours[1]) === 1 ? 'Every hour' : `Every ${Number(hours[1])} hours`}${on}`
    const from = span && clock(Number(span[1]), past), to = span && clock(Number(span[2]), n === 60 ? past : 60 - n)
    if (from && to) return `${pace}${on}, ${from} to ${to}`
  }
  const times = /^\d{1,2}$/.test(minute) && /^\d{1,2}(,\d{1,2})*$/.test(hour) ? hour.split(',').map((h) => clock(Number(h), Number(minute))) : null
  if (!times || times.some((time) => !time)) return null
  const at = list(times as string[])
  if (/^\d{1,2}$/.test(dom) && Number(dom) >= 1 && Number(dom) <= 31) return `The ${ordinal(Number(dom))} of every month at ${at}`
  return dom === '*' ? `${days || 'Every day'} at ${at}` : null
}

/** One line for a list row: "Every day at 09:00", "Weekdays at 07:30", "Every 15 minutes", "Today at 18:00". Never cron code. */
export function describeSchedule(schedule: DaemonSchedule, nowMs = Date.now()): string {
  const draft = scheduleToDraft(schedule)
  switch (draft.preset) {
    case 'daily': return `Every day at ${formatHourMinute(draft.time)}`
    case 'weekdays': return `Weekdays at ${formatHourMinute(draft.time)}`
    case 'weekly': return `Every ${WEEKDAYS[draft.weekday]} at ${formatHourMinute(draft.time)}`
    case 'hours': return draft.everyHours === 1 ? 'Every hour' : `Every ${draft.everyHours} hours`
    case 'once': {
      const at = new Date(draft.onceAt)
      return Number.isNaN(at.getTime()) ? 'Once' : `Once, ${formatDay(at, nowMs).replace(/^T/, 't').replace(/^Y/, 'y')} at ${formatTime(at)}`
    }
    default: return cronWords(draft.cron) ?? 'Custom schedule'
  }
}

/** The cron code behind "Custom schedule", for a tooltip; null when the words already say it all. */
export function scheduleCode(schedule: DaemonSchedule): string | null {
  return schedule.kind === 'cron' && describeSchedule(schedule) === 'Custom schedule' ? schedule.cron : null
}

/** "in 3 h", "in 12 min", "tomorrow 09:00" style text for a next-run instant. */
export function describeNextRun(next: string | null | undefined, nowMs: number): string {
  if (!next) return ''
  const at = new Date(next)
  if (Number.isNaN(at.getTime())) return ''
  const diff = at.getTime() - nowMs
  if (diff <= 0) return 'due now'
  if (diff < 60_000) return 'in under a minute'
  if (diff < 3_600_000) return `in ${Math.round(diff / 60_000)} min`
  if (diff < 24 * 3_600_000) {
    const total = Math.round(diff / 60_000)
    const hours = Math.floor(total / 60)
    const minutes = total % 60
    if (hours === 24) return 'in 24 h'
    return minutes ? `in ${hours} h ${minutes} min` : `in ${hours} h`
  }
  return `${at.toLocaleDateString([], { weekday: 'short', day: 'numeric', month: 'short' })} ${formatTime(at)}`
}

export const RUN_STATUS_LABEL: Record<string, string> = {
  running: 'Running',
  completed: 'Done',
  failed: 'Failed',
  skipped: 'Skipped',
  cancelled: 'Cancelled',
  timeout: 'Timed out',
  interrupted: 'Interrupted',
}

/** A failed run that changed things is never retried by the daemon: the owner decides (wave 13). */
export function needsManualRetry(run: { status?: string; reason?: string | null } | null | undefined): boolean {
  return !!run && (run.status === 'failed' || run.status === 'timeout') && !!run.reason?.endsWith('_after_changes')
}

export function runReasonText(reason: string | null | undefined): string {
  if (!reason) return ''
  if (reason.startsWith('late:')) {
    const secs = Number(reason.slice(5))
    return Number.isFinite(secs) && secs >= 60 ? `Started ${Math.round(secs / 60)} min late` : ''
  }
  switch (reason) {
    case 'still_running': return 'The previous run was still going.'
    case 'nothing_to_report': return 'Nothing to report.'
    case 'error_after_changes': return 'It stopped after changing things, so it was not retried on its own.'
    case 'timeout_after_changes': return 'It ran out of time after changing things, so it was not retried on its own.'
    case 'busy': return `The ${entityNoun(themeStyle())} was busy for too long.`
    case 'unchanged': return 'The project had not changed since the last good run.'
    case 'check_no_work': return 'Your check found nothing to do.'
    case 'reported_failure': return 'It said it could not do the job. Open the run to see why.'
    case 'spend_check': return 'Stopped at your spend check-in.'
    default: return ''
  }
}

/** Dollars from a decimal string the daemon sent ("18.4" → "$18.40"); small amounts keep their precision. */
export function formatUsd(amount: string | null | undefined): string | null {
  if (amount == null || amount === '') return null
  const value = Number(amount)
  if (!Number.isFinite(value) || value < 0) return null
  if (value > 0 && value < 0.01) return '<$0.01'
  return `$${value.toFixed(2)}`
}

/**
 * The schedule card's cost line (wave 2). Only costs the provider reported
 * count, so a schedule with none says so instead of showing $0. Never
 * "budget" or "limit": nothing here stops a run except the owner's check-in.
 */
export function spendLine(spend: { projection?: string | null; basis?: string; sampledRuns?: number } | null | undefined): string | null {
  if (!spend) return null
  switch (spend.basis) {
    case 'recent_runs': {
      const amount = formatUsd(spend.projection)
      const runs = spend.sampledRuns ?? 0
      return amount ? `About ${amount} a month, from ${runs} run${runs === 1 ? '' : 's'}` : 'No cost reported yet'
    }
    case 'no_priced_runs': return 'No cost reported yet'
    case 'one_off': return 'One-time run'
    case 'no_upcoming_runs': return null
    default: return null
  }
}

/** A run's reported cost, or null when the provider reported none (unknown, never zero). */
export function runCostText(cost: { amount?: string | null; unreported?: number } | null | undefined): string | null {
  const amount = formatUsd(cost?.amount ?? null)
  if (!amount) return null
  return cost?.unreported ? `${amount} reported, some not` : amount
}

/** A spend check-in the owner typed: empty is off; otherwise dollars with at most two decimals, up to 10,000. */
export function parseSpendCheck(text: string): { ok: true; value: string | null } | { ok: false } {
  const trimmed = text.trim().replace(/^\$/, '')
  if (!trimmed) return { ok: true, value: null }
  if (!/^\d+(\.\d{1,2})?$/.test(trimmed)) return { ok: false }
  const value = Number(trimmed)
  return value > 10000 ? { ok: false } : { ok: true, value: trimmed }
}
