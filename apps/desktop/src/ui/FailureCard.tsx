// The card on a failed turn (owner, 14 December 2026; design in docs/research/self-healing-2026-12-14.md §3.5).
// It says what happened, what Retinue already did about it, and offers the ways out: try again, copy the facts for a
// bug report or another agent, and ask the CEO, on a different, healthy coding agent when the CEO's own is the one
// failing. Everything it shows comes from the daemon: the error details block is built there (`turn.errorDetails`),
// and so is the choice of troubleshooter (`troubleshoot.health`). An older daemon without those methods still gets
// the card, with today's single "Ask the CEO" button and no copy.
import { useEffect, useState } from 'react'
import { Check, Copy, KeyRound, Radio } from 'lucide-react'
import { rpc } from '../tauri'
import { SignInHelp } from './SignInHelp'
import { TONE_ICON } from './ToneNote'
import { providerBrand } from './providerBrand'
import type { Runtime } from '../types'

type JsonRecord = Record<string, unknown>
type Friendly = { title: string; reason: string; tone?: string; action?: { kind: string } | null }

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

export function FailureCard({ id, activity, friendly, time, runtime, sessionId, turnId, onSignedIn, onRetry, onTroubleshoot, providerLabel, ceoConversation }: {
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
}) {
  const tone = friendly.tone === 'failure' ? 'danger' : friendly.tone === 'info' ? 'info' : 'warning'
  const Icon = friendly.action?.kind === 'sign-in' ? KeyRound : TONE_ICON[tone]
  const [health, setHealth] = useState<CeoHealth | null>(null)
  const [reported, setReported] = useState(false)
  const [copy, setCopy] = useState<'idle' | 'copied' | 'failed'>('idle')
  const [canCopy, setCanCopy] = useState(true)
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
    window.setTimeout(() => setCopy('idle'), 2400)
  }
  const choice = ceoChoice(health, providerLabel ?? null)
  // In the CEO's own conversation, the button appears only once the daemon names a different agent to ask.
  const offerCeo = !!onTroubleshoot && (!ceoConversation || (!!health && !health.ceo.healthy && !choice.fallback))

  return <article id={`conversation-message-${encodeURIComponent(id)}`} tabIndex={-1} className="turn-error-card tone-wash" data-tone={tone} role="group" aria-label={friendly.title}>
    <span className="tone-icon" aria-hidden="true"><Icon size={16} /></span>
    <div className="turn-error-main">
      <div className="turn-error-head">
        <strong>{friendly.title}</strong>
        <span className="turn-error-meta">
          {reported && <span className="turn-error-reported" title="Telemetry is on: Retinue sent this error's code, with no text, to help fix it."><Radio size={11} aria-hidden="true" />Issue reported</span>}
          <b>{tone === 'danger' ? 'Failed' : tone === 'info' ? 'Note' : 'Needs you'}</b>
          {time && !Number.isNaN(time.valueOf()) && <time>{time.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</time>}
        </span>
      </div>
      {friendly.reason !== friendly.title && <p>{friendly.reason}</p>}
      {(code || step) && <p className="turn-error-code">{[code, step].filter(Boolean).join(' · ')}</p>}
      {friendly.action?.kind === 'sign-in' && runtime && <SignInHelp provider={runtime.provider} runtimeId={runtime.id} onChecked={onSignedIn} />}
      {activity.delivery === 'unknown' && <p className="activity-delivery-note">Retinue could not confirm the employee received this message, so it may have reached it. It will not be sent again on its own; check the conversation before sending it again.</p>}
      {did.length > 0 && <details className="turn-error-did">
        <summary>What Retinue did</summary>
        <ul>{did.map((line) => <li key={line}>{line}</li>)}</ul>
      </details>}
      <div className="tone-note-actions">
        {onRetry && friendly.action?.kind === 'retry' && <button type="button" className="secondary-button small" onClick={onRetry}>Retry</button>}
        {canCopy && sessionId && turnId && <button type="button" className="secondary-button small copy-details" onClick={() => void copyDetails()} aria-live="polite">
          {copy === 'copied' ? <><Check size={13} aria-hidden="true" />Copied</> : copy === 'failed' ? "Couldn't copy" : <><Copy size={13} aria-hidden="true" />Copy error details</>}
        </button>}
        {offerCeo && <button type="button" className="secondary-button small" title={choice.hint} onClick={() => onTroubleshoot?.({ fallback: choice.fallback })}>{choice.label}</button>}
      </div>
      {offerCeo && choice.hint && <p className="turn-error-hint">{choice.hint}</p>}
    </div>
  </article>
}
