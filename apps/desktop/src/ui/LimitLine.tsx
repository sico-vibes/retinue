// The usage limit of the open conversation, as one line above the message box (owner, 29 December 2026): "limited until",
// an amber icon, a countdown that runs, and a switch that turns resuming on its own off for this conversation only. The
// daemon owns the timer and the choice (`session.limit.resume`); this line only shows them.
import { useEffect, useState } from 'react'
import { ArrowRightLeft, Hourglass } from 'lucide-react'
import { Switch } from './parts'
import { limitResetTime } from './usageLimitSend'
import './limitLine.css'

export type LimitLine = {
  /** The ISO time the limit resets; null when the provider gave none. */
  until: string | null
  /** The provider did not say when: `until` is when Retinue looks again. */
  guessed?: boolean
  /** The daemon continues this conversation on its own at the reset. */
  resumes: boolean
  /** Absent when the daemon does not keep the choice per conversation. */
  onResumeAtReset?: (on: boolean) => unknown
  /** Opens the picker to continue with someone on another agent or account. */
  onContinueElsewhere?: () => void
}

/** "2h 13m 05s", "13m 05s", "5s". Whole seconds, rounded up, so it reaches zero exactly at the reset. */
export function countdown(ms: number): string {
  const total = Math.max(0, Math.ceil(ms / 1000))
  const days = Math.floor(total / 86_400), hours = Math.floor(total / 3600) % 24, minutes = Math.floor(total / 60) % 60, seconds = total % 60
  const two = (value: number) => String(value).padStart(2, '0')
  if (days) return `${days}d ${hours}h ${two(minutes)}m`
  if (hours) return `${hours}h ${two(minutes)}m ${two(seconds)}s`
  return minutes ? `${minutes}m ${two(seconds)}s` : `${seconds}s`
}

/** The clock ticks here, so a second passing never redraws the conversation. */
export function useSecondClock(on: boolean): number {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    if (!on) return
    setNow(Date.now())
    const timer = window.setInterval(() => setNow(Date.now()), 1000)
    return () => window.clearInterval(timer)
  }, [on])
  return now
}

export function ComposerLimit({ limit, disabled, noun = 'employee' }: { limit: LimitLine; disabled?: boolean; noun?: string }) {
  const at = limit.until ? Date.parse(limit.until) : Number.NaN
  const known = Number.isFinite(at)
  const now = useSecondClock(known)
  const left = known ? at - now : 0
  const text = !known ? 'Usage limit reached. The reset time is unknown.'
    : left <= 0 ? (limit.resumes ? 'The limit has reset. Resuming…' : 'The limit has reset. Send a message to go on.')
    : limit.guessed ? (limit.resumes ? `Limited. Trying again at ${limitResetTime(limit.until!, now)}` : 'Limited. The reset time is unknown.')
    : `Limited until ${limitResetTime(limit.until!, now)}`
  return <div className="composer-limit" role="group" aria-label="Usage limit">
    <Hourglass size={14} aria-hidden="true" />
    <span className="composer-limit-text" role="status" title={text}>{text}</span>
    {known && left > 0 && (!limit.guessed || limit.resumes) && <span className="composer-limit-clock" role="timer" aria-live="off">{countdown(left)}</span>}
    <span className="composer-limit-end">
      {limit.onResumeAtReset && known && <label className="composer-limit-resume" title={limit.resumes ? 'This conversation goes on by itself at the reset. Turn off to keep it stopped.' : 'This conversation stays stopped at the reset. Turn on to let it go on by itself.'}><span aria-hidden="true">Auto-resume</span><Switch small label="Resume this conversation at the reset" checked={limit.resumes} disabled={disabled} onSave={limit.onResumeAtReset} /></label>}
      {limit.onContinueElsewhere && <button type="button" className="problem-line-button usage-limit-continue" aria-label={`Continue with another ${noun}`} title={`Continue with another ${noun}`} onClick={limit.onContinueElsewhere}><ArrowRightLeft size={14} aria-hidden="true" /></button>}
    </span>
  </div>
}
