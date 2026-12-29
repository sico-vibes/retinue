// The one way these pages write a time (22 December 2026): the clock the computer uses, and "Today", "Yesterday" or
// "Tomorrow" before any date.
type When = string | number | Date | null | undefined
const instant = (value: When): Date | null => { if (value === null || value === undefined || value === '') return null; const at = value instanceof Date ? value : new Date(value); return Number.isNaN(at.getTime()) ? null : at }
const dayOf = (at: Date) => new Date(at.getFullYear(), at.getMonth(), at.getDate()).getTime()

/** "09:00" or "9:00 AM", as the computer is set. */
export function formatTime(value: When): string {
  const at = instant(value)
  return at ? at.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' }) : ''
}
/** The same for a clock time a schedule stores as `HH:MM`. */
export function formatHourMinute(time: string): string {
  const match = /^(\d{1,2}):(\d{2})$/.exec(time)
  return match ? formatTime(new Date(2026, 0, 1, Number(match[1]), Number(match[2]))) : time
}
/** "Today", "Yesterday", "Tomorrow", else "24 Oct". */
export function formatDay(value: When, nowMs: number = Date.now()): string {
  const at = instant(value)
  if (!at) return ''
  const days = Math.round((dayOf(at) - dayOf(new Date(nowMs))) / 86_400_000)
  if (days === 0) return 'Today'
  if (days === -1) return 'Yesterday'
  if (days === 1) return 'Tomorrow'
  return at.toLocaleDateString([], { day: 'numeric', month: 'short', ...(at.getFullYear() === new Date(nowMs).getFullYear() ? {} : { year: 'numeric' }) })
}
/** "Today 11:09", "Yesterday 23:00", "24 Oct 09:00". */
export function formatDayTime(value: When, nowMs: number = Date.now()): string {
  return instant(value) ? `${formatDay(value, nowMs)} ${formatTime(value)}` : ''
}
/** Inside a sentence: just the time when it is today, else "tomorrow 09:00" or "24 Oct 09:00". */
export function formatClock(value: When, nowMs: number = Date.now()): string {
  const day = formatDay(value, nowMs)
  return day === 'Today' ? formatTime(value) : day === 'Tomorrow' || day === 'Yesterday' ? `${day.toLowerCase()} ${formatTime(value)}` : instant(value) ? formatDayTime(value, nowMs) : ''
}

/** How long since something happened: "just now", "5 min ago", "2 h ago", "3 d ago". */
export function ago(iso: string | null, now: number): string {
  if (!iso) return 'never'
  const seconds = Math.max(0, Math.round((now - Date.parse(iso)) / 1000))
  if (seconds < 90) return 'just now'
  if (seconds < 3600) return `${Math.round(seconds / 60)} min ago`
  if (seconds < 86_400) return `${Math.round(seconds / 3600)} h ago`
  return `${Math.round(seconds / 86_400)} d ago`
}
