// The card on a failed turn (owner, 14 December 2026; design in docs/research/self-healing-2026-12-14.md §3.5).
// It says what happened, what Retinue already did about it, and offers the ways out: try again, copy the facts for a
// bug report or another agent, and ask the CEO, on a different, healthy coding agent when the CEO's own is the one
// failing. Everything it shows comes from the daemon: the error details block is built there (`turn.errorDetails`),
// and so is the choice of troubleshooter (`troubleshoot.health`). An older daemon without those methods still gets
// the card, with today's single "Ask the CEO" button and no copy.
import { lazy, Suspense, useEffect, useRef, useState, type ReactNode } from 'react'
import { Check, Copy, Ellipsis, KeyRound, Radio } from 'lucide-react'
import { rpc } from '../tauri'
import { SignInHelp } from './SignInHelp'
import { TONE_ICON } from './ToneNote'
import { providerBrand } from './providerBrand'
import { CardMenu } from './CardMenu'
import { Button } from './parts'
import type { FriendlyErrorAction, FriendlyErrorActionKind } from './errorCopy'
import type { Runtime } from '../types'
import './failureCard.css'

const DiagnosticsDialog = lazy(() => import('./DiagnosticsDialog').then((module) => ({ default: module.DiagnosticsDialog })))
const AgentInstallDialog = lazy(() => import('./AgentInstall').then((module) => ({ default: module.AgentInstallDialog })))

type JsonRecord = Record<string, unknown>
type Friendly = { title: string; reason: string; detail?: string; tone?: string; action?: FriendlyErrorAction | null; also?: FriendlyErrorAction | null }

/** What `troubleshoot.health` answers: whether the CEO can read this failure, and if not, which agent can. */
export type CeoHealth = {
  ceo: { agentId?: string; name?: string; provider?: string; model?: string; healthy: boolean; reasons: string[] }
  alternative: { runtimeId: string; provider?: string; label: string } | null
}

/** How the "Ask the CEO" button reads, from the health answer. `null` health means the daemon could not say. The daemon
 *  chooses what the CEO runs on for this one conversation (16 December 2026), so the button never names a coding agent. */
export function ceoChoice(health: CeoHealth | null, failingProviderLabel: string | null): { label: string; hint?: string; fallback?: boolean } {
  if (!health || health.ceo.healthy) return { label: 'Ask the CEO' }
  const name = health.ceo.name || 'The CEO'
  // The daemon sends the provider's id (`codex`); the sentence names the coding agent (`Codex`).
  const why = ceoReason(health.ceo.reasons, health.ceo.provider ? providerBrand(health.ceo.provider).name : failingProviderLabel)
  // A paused model may have a working sibling on the same coding agent, which only the daemon can see.
  if (health.alternative || health.ceo.reasons.includes('model_paused')) return { label: 'Ask the CEO', hint: `${name} ${why}, so this one conversation runs on a model that works. ${name}'s settings stay as they are.` }
  return { label: "Open the CEO's conversation", fallback: true, hint: `${name} ${why}, and no other coding agent is ready. The facts are put in ${name}'s message box for you to send when it's back.` }
}

function ceoReason(reasons: string[], provider: string | null | undefined): string {
  const on = provider ? ` ${provider}` : ' the same coding agent'
  if (reasons.includes('signed_out')) return `is signed out of${on}`
  if (reasons.includes('runtime_down')) return `runs on${on}, which isn't running`
  if (reasons.includes('model_paused')) return `uses a model that keeps failing on${on}`
  if (reasons.includes('unreachable')) return "couldn't be reached just now"
  return `runs on${on}, which is failing`
}

const DECLINE: Record<string, string> = {
  disabled: 'automatic retries are off',
  not_acknowledged: "the coding agent never confirmed it got the message",
  no_hint: 'the error gave no sign that trying again would help',
  auth_required: 'the coding agent needs you to sign in',
  unknown_reset: "the provider didn't say when the limit resets",
  too_long: 'the wait would be too long',
  max_attempts: 'it already tried the most times allowed',
  superseded: 'a newer message replaced this one',
  pending_retry: 'a retry is already waiting',
  session_unavailable: 'the conversation could not be reopened',
  cancelled: 'you stopped it',
  delivery_unknown: "it couldn't tell whether the message arrived, and sending twice could repeat work",
}

/** The lines under "What Retinue did", from what the turn row already carries. */
export function whatRetinueDid(activity: JsonRecord): string[] {
  const lines: string[] = []
  const decision = activity.retryDecision as JsonRecord | undefined
  const attempt = typeof activity.attempt === 'number' ? activity.attempt : null
  if (activity.recoveryHandled === true) lines.push('It is trying again on its own.')
  if (decision?.decision === 'retry') lines.push(attempt ? `It scheduled try ${attempt + 1}.` : 'It scheduled another try.')
  if (decision?.decision === 'decline') lines.push(`It did not try again: ${DECLINE[String(decision.reason)] ?? 'trying again would not help'}.`)
  if (activity.delivery === 'acknowledged') lines.push('The employee received your message.')
  if (activity.delivery === 'absent') lines.push("Your message never reached the employee. It's kept, so nothing is lost.")
  return lines
}

type ErrorDetails = { text?: string; reported?: boolean }
/** One `turn.errorDetails` per failed turn: the daemon runs its health checks to build the text, so a conversation with
 *  several failed turns must not run them for every card on every open, nor again on Copy (Wolfie's 0.3.0 audit). A
 *  failed request is not kept, so the next open tries again. */
const errorDetailsCache = new Map<string, Promise<ErrorDetails>>()
function errorDetails(sessionId: string, turnId: string): Promise<ErrorDetails> {
  const key = `${sessionId}\u0000${turnId}`
  let pending = errorDetailsCache.get(key)
  if (!pending) {
    pending = rpc<ErrorDetails>('turn.errorDetails', { sessionId, turnId })
    pending.catch(() => errorDetailsCache.delete(key))
    errorDetailsCache.set(key, pending)
    if (errorDetailsCache.size > 64) errorDetailsCache.delete(errorDetailsCache.keys().next().value as string)
  }
  return pending
}

/** Ways out that belong to the window, not the card: it says which of them it can do by passing them. */
export type FailureWays = Partial<Record<Extract<FriendlyErrorActionKind, 'open-settings' | 'new-conversation' | 'hand-over'>, () => void>>

/** "Codex stopped unexpectedly": the title names the agent it is about, and reads as a title. */
export function failureTitle(title: string, provider: string | null | undefined): string {
  const named = provider ? title.replace(/^The coding agent\b/, providerBrand(provider).name) : title
  return named.replace(/^([^.]*)\.$/, '$1')
}

export function FailureCard({ id, activity, friendly, time, runtime, sessionId, turnId, onSignedIn, onRetry, onTroubleshoot, providerLabel, ceoConversation, ways = {} }: {
  id: string
  activity: JsonRecord
  friendly: Friendly
  time: Date | null
  runtime?: Runtime | null
  sessionId?: string | null
  turnId?: string | null
  onSignedIn?: () => void
  onRetry?: () => void
  /** Ask the CEO; `fallback` opens the CEO's own conversation with the facts in its message box. */
  onTroubleshoot?: (choice: { fallback?: boolean }) => void
  providerLabel?: string | null
  /** The failing conversation is the CEO's own: asking the CEO only makes sense on a different, working model. */
  ceoConversation?: boolean
  ways?: FailureWays
}) {
  const tone = friendly.tone === 'failure' ? 'danger' : friendly.tone === 'info' ? 'info' : 'warning'
  const Icon = friendly.action?.kind === 'sign-in' ? KeyRound : TONE_ICON[tone]
  const [health, setHealth] = useState<CeoHealth | null>(null)
  const [reported, setReported] = useState(false)
  const [copy, setCopy] = useState<'idle' | 'copied' | 'failed'>('idle')
  const [canCopy, setCanCopy] = useState(true)
  const [dialog, setDialog] = useState<'logs' | 'update' | null>(null)
  const [scan, setScan] = useState<'idle' | 'busy' | 'failed'>('idle')
  const copyTimer = useRef(0)
  useEffect(() => () => window.clearTimeout(copyTimer.current), [])
  const did = whatRetinueDid(activity)
  const step = typeof activity.step === 'string' && /^[A-Za-z0-9/_-]{1,64}$/.test(activity.step) ? activity.step : null
  const code = typeof activity.failureClass === 'string' ? activity.failureClass : null

  useEffect(() => {
    setReported(false)
    setCanCopy(true)
    setCopy('idle')
    if (!sessionId || !turnId) return
    let live = true
    errorDetails(sessionId, turnId)
      .then((details) => { if (live) setReported(details?.reported === true) })
      .catch(() => { if (live) setCanCopy(false) })
    return () => { live = false }
  }, [sessionId, turnId])
  // Keyed on whether the button exists, not on the callback: App passes a new function on every render.
  const asksCeo = !!onTroubleshoot
  useEffect(() => {
    if (!asksCeo || !sessionId) return
    let live = true
    rpc<CeoHealth>('troubleshoot.health', { sessionId, ...(turnId ? { turnId } : {}) })
      .then((answer) => { if (live && answer?.ceo) setHealth({ ceo: { ...answer.ceo, reasons: Array.isArray(answer.ceo.reasons) ? answer.ceo.reasons : [] }, alternative: answer.alternative ?? null }) })
      .catch(() => undefined)
    return () => { live = false }
  }, [sessionId, turnId, asksCeo])

  const copyDetails = async () => {
    if (!sessionId || !turnId) return
    try {
      const details = await errorDetails(sessionId, turnId)
      if (typeof details?.text !== 'string' || !details.text) throw new Error('empty')
      await navigator.clipboard.writeText(details.text)
      setCopy('copied')
    } catch {
      setCopy('failed')
    }
    window.clearTimeout(copyTimer.current)
    copyTimer.current = window.setTimeout(() => setCopy('idle'), 2400)
  }
  const choice = ceoChoice(health, providerLabel ?? null)
  // In the CEO's own conversation, the button appears only once the daemon names a different agent to ask.
  const offerCeo = !!onTroubleshoot && (!ceoConversation || (!!health && !health.ceo.healthy && !choice.fallback))

  const title = failureTitle(friendly.title, runtime?.provider)
  const rescan = async () => {
    setScan('busy')
    try { await rpc('runtime.refresh'); setScan('idle'); onSignedIn?.() } catch { setScan('failed') }
  }
  // Every kind of way out has its handler here, so a new kind cannot ship without one. A way that cannot be taken now has no button.
  const handlers: Record<FriendlyErrorActionKind, (() => void) | undefined> = {
    retry: onRetry,
    'sign-in': undefined, // SignInHelp, above the buttons, is the way in.
    rescan: () => void rescan(),
    'open-logs': () => setDialog('logs'),
    'update-agent': runtime ? () => setDialog('update') : undefined,
    'open-settings': ways['open-settings'],
    'new-conversation': ways['new-conversation'],
    'hand-over': ways['hand-over'],
  }
  const offered = [friendly.action, friendly.also].filter((way): way is FriendlyErrorAction => !!way && !!handlers[way.kind])
  const [first, ...rest] = offered
  const wayButton = (way: FriendlyErrorAction, primary: boolean) => <Button key={way.kind} size="l" tone={primary ? 'primary' : 'quiet'} busy={way.kind === 'rescan' && scan === 'busy'} onClick={handlers[way.kind]}>{way.label}</Button>
  const next = offered.some((way) => way.kind === 'retry') ? 'Your message is kept. Try again sends it once more.' : friendly.detail && friendly.detail !== friendly.reason ? friendly.detail : null
  // Our own copy ends in "Try again.": the button and the line above it say that, and only when it can be done.
  const plain = (text: string) => text === friendly.detail ? text.replace(/(?<=\S) Try again\.$/, '') : text
  const canCopyNow = canCopy && !!sessionId && !!turnId
  const codeLine = [code, step].filter(Boolean).join(' · ')
  let dialogNode: ReactNode = null
  if (dialog === 'logs') dialogNode = <DiagnosticsDialog onClose={() => setDialog(null)} />
  if (dialog === 'update' && runtime) dialogNode = <AgentInstallDialog provider={runtime.provider} found={!/not_?installed|missing/i.test(String(runtime.status ?? ''))} onClose={() => setDialog(null)} onChanged={() => onSignedIn?.()} />

  return <article id={`conversation-message-${encodeURIComponent(id)}`} tabIndex={-1} className="turn-error-card" data-tone={tone} role="group" aria-label={title}>
    <span className="tone-icon" aria-hidden="true"><Icon size={16} /></span>
    <div className="turn-error-main">
      <div className="turn-error-head">
        <strong>{title}</strong>
        <span className="turn-error-meta">
          {reported && <span className="turn-error-reported" title="Telemetry is on: Retinue sent this error's code, with no text, to help fix it."><Radio size={11} aria-hidden="true" />Issue reported</span>}
          <b>{tone === 'danger' ? 'Failed' : tone === 'info' ? 'Note' : 'Needs you'}</b>
          {time && !Number.isNaN(time.valueOf()) && <time>{time.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</time>}
        </span>
        {(codeLine || canCopyNow) && <CardMenu label="More about this failure" title="More" className="icon-button turn-error-more" icon={<Ellipsis size={16} aria-hidden="true" />}>{() => <>
          {canCopyNow && <button type="button" role="menuitem" className="menu-item copy-details" onClick={() => void copyDetails()}>{copy === 'copied' ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}<span aria-live="polite">{copy === 'copied' ? 'Copied' : copy === 'failed' ? "Couldn't copy" : 'Copy error details'}</span></button>}
          {codeLine && <p className="card-menu-note mono turn-error-code">{codeLine}</p>}
        </>}</CardMenu>}
      </div>
      {friendly.reason !== friendly.title && <p>{plain(friendly.reason)}</p>}
      {activity.delivery !== 'unknown' && next && <p className="turn-error-next">{plain(next)}</p>}
      {friendly.action?.kind === 'sign-in' && runtime && <SignInHelp provider={runtime.provider} runtimeId={runtime.id} onChecked={onSignedIn} />}
      {activity.delivery === 'unknown' && <p className="activity-delivery-note">Retinue could not confirm the employee received this message, so it may have reached it. It will not be sent again on its own; check the conversation before sending it again.</p>}
      {scan === 'failed' && <p className="turn-error-hint" role="alert">The scan did not finish. Try it again.</p>}
      {did.length > 0 && <details className="turn-error-did">
        <summary>What Retinue did</summary>
        <ul>{did.map((line) => <li key={line}>{line}</li>)}</ul>
      </details>}
      {offerCeo && choice.hint && <p className="turn-error-hint">{choice.hint}</p>}
      {(offerCeo || first) && <div className="turn-error-actions">
        {offerCeo && <Button size="l" tone="quiet" title={choice.hint} onClick={() => onTroubleshoot?.({ fallback: choice.fallback })}>{choice.label}</Button>}
        {rest.map((way) => wayButton(way, false))}
        {first && wayButton(first, true)}
      </div>}
    </div>
    {dialogNode && <Suspense fallback={null}>{dialogNode}</Suspense>}
  </article>
}
