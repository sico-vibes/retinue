// "Opened a pull request", and for the newest one how it is doing: read when it comes on screen, then once a minute while
// checks are still running and the window shows. The GitHub CLI does the reading, with its own sign-in.
import { useEffect, useRef, useState } from 'react'
import { CircleAlert, CircleCheck, CircleDashed, GitPullRequest } from 'lucide-react'
import { rpc } from '../tauri'
import { openSafeLink } from './openSafeLink'
import { everyWhileVisible } from './visiblePoll'
import './pullRequestNotice.css'

export interface PullRequestChecks { state: string; draft: boolean; review: string | null; comments: number; passed: number; running: number; failed: Array<{ name: string; url: string | null }> }

const checks = (count: number) => `${count} ${count === 1 ? 'check' : 'checks'}`

/** One short line, worst news first. */
export function checksLine(state: PullRequestChecks): string {
  if (state.state === 'MERGED') return 'Merged'
  if (state.state === 'CLOSED') return 'Closed'
  const parts = state.failed.length ? [`${checks(state.failed.length)} failed`, ...(state.running ? [`${state.running} running`] : [])]
    : state.running ? [`${checks(state.running)} running`] : state.passed ? ['Checks passed'] : []
  if (state.review === 'CHANGES_REQUESTED') parts.push('changes requested')
  else if (state.review === 'APPROVED') parts.push('approved')
  if (state.comments) parts.push(`${state.comments} ${state.comments === 1 ? 'comment' : 'comments'}`)
  return parts.join(', ')
}

/** Check names come from outside, so they are only named; the employee reads the logs itself. */
export function fixChecksPrompt(url: string, failed: PullRequestChecks['failed']): string {
  const names = failed.slice(0, 10).map((check) => `- ${check.name.replace(/\s+/g, ' ')}${check.url ? ` (${check.url})` : ''}`)
  return `These checks failed on ${url}:\n${names.join('\n')}\n\nRead their logs with the GitHub CLI, find the cause and fix it here. Run the same checks locally where you can, then tell me what was wrong. Do not commit or push until I ask.`
}

export function PullRequestNotice({ url, sessionId, watch, onFix }: { url: string; sessionId: string; watch: boolean; onFix: (prompt: string) => void }) {
  const row = useRef<HTMLDivElement>(null)
  const [state, setState] = useState<PullRequestChecks | null>(null)
  const [seen, setSeen] = useState(false)
  const [asked, setAsked] = useState(false)
  useEffect(() => {
    if (!watch || !row.current) return
    if (typeof IntersectionObserver === 'undefined') { setSeen(true); return }
    const observer = new IntersectionObserver((entries) => setSeen(entries.some((entry) => entry.isIntersecting)))
    observer.observe(row.current)
    return () => observer.disconnect()
  }, [watch])
  const settled = !!state && (state.running === 0 || state.state !== 'OPEN')
  useEffect(() => {
    if (!watch || !seen) return
    let live = true
    // No sign-in, no network or a deleted pull request: the notice stays the plain link it always was.
    const read = () => { void rpc<PullRequestChecks>('session.pr.checks', { sessionId, url }).then((next) => { if (live && Array.isArray(next?.failed)) setState(next) }).catch(() => undefined) }
    if (!settled) read()
    const stop = settled ? undefined : everyWhileVisible(read, 60_000)
    return () => { live = false; stop?.() }
  }, [watch, seen, settled, sessionId, url])
  const line = state ? checksLine(state) : ''
  const failed = state?.state === 'OPEN' ? state.failed : []
  const Icon = failed.length ? CircleAlert : state?.running ? CircleDashed : CircleCheck
  return <div ref={row} className="team-chip-row pull-request-row">
    <button type="button" className="team-notice pull-request-notice" title={url} onClick={() => void openSafeLink(url)}><GitPullRequest size={11} aria-hidden="true" />Opened a pull request</button>
    {line && <span className={`pull-request-checks${failed.length ? ' bad' : ''}`} role="status" title={failed.map((check) => check.name).join(', ') || undefined}><Icon size={12} aria-hidden="true" />{line}</span>}
    {failed.length > 0 && <button type="button" className="ghost-button small" disabled={asked} onClick={() => { setAsked(true); onFix(fixChecksPrompt(url, failed)) }}>{asked ? 'Asked' : 'Fix failed checks'}</button>}
  </div>
}
