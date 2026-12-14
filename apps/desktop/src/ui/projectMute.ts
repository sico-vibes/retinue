/**
 * Per-project notification mute (14 December 2026, from Monocode #242): the
 * setting `notifications.mutedProjects` maps a project id to the time its mute
 * ends (an ISO string) or to `"always"` until the owner turns it back on.
 * A muted project sends no desktop notification and does not flash the
 * taskbar; its conversations still show unread and needs-you marks in the window.
 */
export const MUTED_PROJECTS_SETTING = 'notifications.mutedProjects'
export type MutedProjects = Record<string, string>
export type MuteChoice = 'hour' | 'morning' | 'always'

export function normalizeMutedProjects(value: unknown): MutedProjects {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return {}
  const out: MutedProjects = {}
  for (const [id, until] of Object.entries(value as Record<string, unknown>)) {
    if (typeof until !== 'string' || !id) continue
    if (until === 'always' || Number.isFinite(Date.parse(until))) out[id] = until
  }
  return out
}

export function isProjectMuted(muted: MutedProjects, projectId: string | null | undefined, now = Date.now()): boolean {
  if (!projectId) return false
  const until = muted[projectId]
  if (!until) return false
  return until === 'always' || Date.parse(until) > now
}

/** The end of a mute: an hour from now, 8:00 tomorrow (local time), or until turned back on. */
export function muteUntil(choice: MuteChoice, now = new Date()): string {
  if (choice === 'always') return 'always'
  if (choice === 'hour') return new Date(now.getTime() + 60 * 60 * 1000).toISOString()
  const morning = new Date(now)
  morning.setDate(morning.getDate() + 1)
  morning.setHours(8, 0, 0, 0)
  return morning.toISOString()
}

/** Muting one project; a mute that already ended is dropped so the setting never grows. */
export function withMute(muted: MutedProjects, projectId: string, until: string | null, now = Date.now()): MutedProjects {
  const next: MutedProjects = {}
  for (const [id, value] of Object.entries(muted)) if (id !== projectId && isProjectMuted(muted, id, now)) next[id] = value
  if (until) next[projectId] = until
  return next
}

/** "until you turn them back on", "until 6:40 PM", "until tomorrow, 8:00 AM". */
export function describeMute(until: string, now = new Date()): string {
  if (until === 'always') return 'until you turn them back on'
  const end = new Date(until)
  const time = end.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })
  const sameDay = end.toDateString() === now.toDateString()
  const tomorrow = new Date(now); tomorrow.setDate(now.getDate() + 1)
  if (sameDay) return `until ${time}`
  if (end.toDateString() === tomorrow.toDateString()) return `until tomorrow, ${time}`
  return `until ${end.toLocaleDateString([], { month: 'short', day: 'numeric' })}, ${time}`
}
