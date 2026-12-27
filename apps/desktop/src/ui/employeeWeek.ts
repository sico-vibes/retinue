// One employee's last seven days, for the strip under the employee card (24 December 2026). The daemon already counts
// run time per employee and per day (`usage.analytics`) and sends every day of the range, so a day without work is a
// real zero. A read that fails says so; it is never drawn as an empty week.
import { useEffect, useState } from 'react'
import { fetchUsageAnalytics } from '../tauri'
import type { UsageAnalytics } from '../analyticsTypes'
import { buildAnalyticsRequest } from './analyticsFormat'

export interface WeekDay { key: string; letter: string; name: string; ms: number; runs: number; failed: number; today: boolean }
export interface EmployeeWeek { days: WeekDay[]; totalMs: number }

const FRESH_MS = 5 * 60_000
const cache = new Map<string, { at: number; key: string; week: EmployeeWeek }>()
/** For tests. */
export function clearEmployeeWeeks() { cache.clear() }

/** Hours and minutes, as a person says them. */
export function workTime(ms: number): string {
  if (!(ms > 0)) return 'No work'
  const minutes = Math.round(ms / 60_000)
  if (minutes < 1) return 'Under 1 min'
  if (minutes < 60) return `${minutes} min`
  const rest = minutes % 60
  return rest ? `${Math.floor(minutes / 60)} h ${rest} min` : `${Math.floor(minutes / 60)} h`
}

export function weekOf(data: UsageAnalytics): EmployeeWeek {
  const timeZone = data.range.tz
  const letter = new Intl.DateTimeFormat('en-GB', { timeZone, weekday: 'narrow' })
  const name = new Intl.DateTimeFormat('en-GB', { timeZone, weekday: 'long' })
  const points = data.series.slice(-7)
  const days = points.map((point, index) => {
    // Noon of the day, so a clock change at midnight cannot name the day before.
    const at = new Date(Date.parse(point.bucketStart) + 12 * 3_600_000)
    return { key: point.bucketStart, letter: letter.format(at), name: name.format(at), ms: point.runTimeMs, runs: point.runs, failed: point.failedRuns, today: index === points.length - 1 }
  })
  return { days, totalMs: days.reduce((sum, day) => sum + day.ms, 0) }
}

/** What a day says to a screen reader and in its tooltip. */
export function dayLabel(day: WeekDay): string {
  const runs = day.runs === 1 ? '1 run' : `${day.runs} runs`
  return [`${day.today ? 'Today' : day.name}: ${workTime(day.ms)}`, day.runs > 0 && runs, day.failed > 0 && `${day.failed} failed`].filter(Boolean).join(', ')
}

/** `revision` changes when a turn ends, so the strip counts the work just done. `null` is still reading. */
export function useEmployeeWeek(agentId: string | null, active: boolean, revision: string): EmployeeWeek | 'failed' | null {
  const [week, setWeek] = useState<EmployeeWeek | 'failed' | null>(() => agentId ? cache.get(agentId)?.week ?? null : null)
  useEffect(() => {
    if (!agentId) { setWeek(null); return }
    const held = cache.get(agentId)
    setWeek(held?.week ?? null)
    if (!active || (held && held.key === revision && Date.now() - held.at < FRESH_MS)) return
    let live = true
    void fetchUsageAnalytics(buildAnalyticsRequest({ days: 7, bucket: 'day', agentId })).then((data) => {
      const next = weekOf(data)
      cache.set(agentId, { at: Date.now(), key: revision, week: next })
      if (live) setWeek(next)
    }).catch(() => { if (live && !cache.has(agentId)) setWeek('failed') })
    return () => { live = false }
  }, [agentId, active, revision])
  return week
}
