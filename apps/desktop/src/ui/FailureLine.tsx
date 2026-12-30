// The line for a failed turn. Owner, 29 December 2026: one line with an icon, at most two lines of text, and icon buttons
// at the end to act or dismiss, in place of the card of 14 December 2026 (docs/research/self-healing-2026-12-14.md §3.5).
// What Retinue already did, the code and the copy for a bug report are in the menu. Everything it shows comes from the
// daemon: `turn.problem` (one plain sentence and the next steps), `turn.errorDetails` and `troubleshoot.health`. An older
// daemon without `problem` gets the window's own wording (errorCopy.ts).
import { lazy, Suspense, useEffect, useRef, useState, type ReactNode } from 'react'
import { ArrowRightLeft, Check, Copy, Download, Ellipsis, FileText, KeyRound, LifeBuoy, LogIn, MessageSquarePlus, Radio, RefreshCw, RotateCw, Settings, type LucideIcon } from 'lucide-react'
import { rpc } from '../tauri'
import { SignInHelp } from './SignInHelp'
import { providerBrand } from './providerBrand'
import { CardMenu } from './CardMenu'
import { ProblemLine, type LineAction } from './ProblemLine'
import type { FriendlyErrorAction, FriendlyErrorActionKind } from './errorCopy'
import type { Runtime } from '../types'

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

/** The daemon's own account of a failed turn: one sentence, and what can be done, the best first. */
export type TurnProblem = { code: string; line: string; actions: FriendlyErrorActionKind[]; healing: { state: string; what: string } | null }

/** Reads `turn.problem`; null when the daemon is older than it, or sent something else. */
export function problemOf(activity: JsonRecord): TurnProblem | null {
  const raw = activity.problem as JsonRecord | null | undefined
  if (!raw || typeof raw !== 'object' || typeof raw.line !== 'string' || !raw.line.trim()) return null
  const healing = raw.healing as JsonRecord | null | undefined
  return {
    code: typeof raw.code === 'string' ? raw.code : 'unknown',
    line: raw.line.trim(),
    actions: Array.isArray(raw.actions) ? raw.actions.map((name) => String(name).replaceAll('_', '-')).filter((name): name is FriendlyErrorActionKind => name in WAY) : [],
    healing: healing && typeof healing.state === 'string' && typeof healing.what === 'string' ? { state: healing.state, what: healing.what } : null,
  }
}

const WAY: Record<FriendlyErrorActionKind, { label: string; icon: LucideIcon }> = {
  retry: { label: 'Try again', icon: RotateCw },
  'sign-in': { label: 'Sign in', icon: LogIn },
  rescan: { label: 'Scan again', icon: RefreshCw },
  'open-logs': { label: 'Open logs', icon: FileText },
  'update-agent': { label: 'Update agent', icon: Download },
  'open-settings': { label: 'Open settings', icon: Settings },
  'new-conversation': { label: 'Continue in a new conversation', icon: MessageSquarePlus },
  'hand-over': { label: 'Hand over', icon: ArrowRightLeft },
}

/** Turns dismissed in this window, so the line goes at once and stays gone while an older daemon cannot store it. */
const dismissedHere = new Set<string>()

/** What the line says: the daemon's sentence, or the title and the reason on one line. */
export function failureText(activity: JsonRecord, friendly: Friendly, provider: string | null | undefined): string {
  const problem = problemOf(activity)
  const title = failureTitle(friendly.title, provider)
  // Our own copy ends in "Try again.": the button says that, and only when it can be done.
  const reason = friendly.reason === friendly.title ? '' : friendly.reason === friendly.detail ? friendly.reason.replace(/(?<=\S) Try again\.$/, '') : friendly.reason
  const said = problem?.line ?? (reason && !/[{}]/.test(reason) ? `${title}. ${reason}` : title)
  const whole = /[.!?]$/.test(said) ? said : `${said}.`
  // A message that may have arrived is never offered again as if it had not.
  return activity.delivery === 'unknown' && problem?.code !== 'delivery_unknown' ? `${whole} It may have your message, so check before sending again.` : whole
}

export function FailureLine({ id, activity, friendly, time, runtime, sessionId, turnId, onSignedIn, onRetry, onTroubleshoot, providerLabel, ceoConversation, ways = {} }: {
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
  const problem = problemOf(activity)
  const tone = friendly.tone === 'failure' ? 'danger' : friendly.tone === 'info' ? 'info' : 'warning'
  const dismissKey = `${sessionId ?? ''}\u0000${turnId ?? id}`
  const [gone, setGone] = useState(() => dismissedHere.has(dismissKey))
  const [health, setHealth] = useState<CeoHealth | null>(null)
  const [reported, setReported] = useState(false)
  const [copy, setCopy] = useState<'idle' | 'copied' | 'failed'>('idle')
  const [canCopy, setCanCopy] = useState(true)
  const [dialog, setDialog] = useState<'logs' | 'update' | null>(null)
  const [scan, setScan] = useState<'idle' | 'busy' | 'failed'>('idle')
  const [signIn, setSignIn] = useState(false)
  const copyTimer = useRef(0)
  useEffect(() => () => window.clearTimeout(copyTimer.current), [])
  const step = typeof activity.step === 'string' && /^[A-Za-z0-9/_-]{1,64}$/.test(activity.step) ? activity.step : null
  const code = problem?.code ?? (typeof activity.failureClass === 'string' ? activity.failureClass : null)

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

  const text = failureText(activity, friendly, runtime?.provider)
  const rescan = async () => {
    setScan('busy')
    try { await rpc('runtime.refresh'); setScan('idle'); onSignedIn?.() } catch { setScan('failed') }
  }
  // Every kind of way out has its handler here, so a new kind cannot ship without one. A way that cannot be taken now has no button.
  const handlers: Record<FriendlyErrorActionKind, (() => void) | undefined> = {
    retry: onRetry,
    'sign-in': runtime ? () => setSignIn((open) => !open) : undefined,
    rescan: () => void rescan(),
    'open-logs': () => setDialog('logs'),
    'update-agent': runtime ? () => setDialog('update') : undefined,
    'open-settings': ways['open-settings'],
    'new-conversation': ways['new-conversation'],
    'hand-over': ways['hand-over'],
  }
  const wanted = problem ? problem.actions : [friendly.action?.kind, friendly.also?.kind]
  const kinds = wanted.filter((kind, index): kind is FriendlyErrorActionKind => !!kind && !!handlers[kind] && wanted.indexOf(kind) === index).slice(0, 2)
  const actions: LineAction[] = kinds.map((kind) => ({ key: kind, ...WAY[kind], onClick: handlers[kind]!, busy: kind === 'rescan' && scan === 'busy', ...(kind === 'sign-in' ? { expanded: signIn } : {}) }))
  if (offerCeo) actions.push({ key: 'ask-ceo', label: choice.label, icon: LifeBuoy, title: choice.hint ? `${choice.label}. ${choice.hint}` : choice.label, onClick: () => onTroubleshoot?.({ fallback: choice.fallback }) })

  const canCopyNow = canCopy && !!sessionId && !!turnId
  const codeLine = [code, step].filter(Boolean).join(' · ')
  const clock = time && !Number.isNaN(time.valueOf()) ? time.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }) : null
  const facts = [clock ? `Stopped at ${clock}.` : null, problem?.healing?.what ?? null, ...whatRetinueDid(activity)].filter((line): line is string => !!line)
  let dialogNode: ReactNode = null
  if (dialog === 'logs') dialogNode = <DiagnosticsDialog onClose={() => setDialog(null)} />
  if (dialog === 'update' && runtime) dialogNode = <AgentInstallDialog provider={runtime.provider} found={!/not_?installed|missing/i.test(String(runtime.status ?? ''))} onClose={() => setDialog(null)} onChanged={() => onSignedIn?.()} />

  const dismiss = () => {
    dismissedHere.add(dismissKey)
    setGone(true)
    // An older daemon has no such method: the line is gone from this window all the same.
    if (sessionId && turnId) void rpc('turn.dismiss', { sessionId, turnId, dismissed: true }).catch(() => undefined)
  }
  if (gone || (typeof activity.dismissedAt === 'string' && activity.dismissedAt)) return null

  return <>
    <ProblemLine id={`conversation-message-${encodeURIComponent(id)}`} className="failure-line" tone={tone} icon={kinds[0] === 'sign-in' ? KeyRound : undefined} label={failureTitle(friendly.title, runtime?.provider)}
      text={scan === 'failed' ? 'The scan did not finish. Try it again.' : text} actions={actions} onDismiss={dismiss} dismissLabel="Dismiss this error"
      menu={(codeLine || canCopyNow || facts.length > 0) && <CardMenu label="More about this failure" title="More" className="problem-line-button failure-line-more" icon={<Ellipsis size={16} aria-hidden="true" />}>{() => <>
        {canCopyNow && <button type="button" role="menuitem" className="menu-item copy-details" onClick={() => void copyDetails()}>{copy === 'copied' ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}<span aria-live="polite">{copy === 'copied' ? 'Copied' : copy === 'failed' ? "Couldn't copy" : 'Copy error details'}</span></button>}
        {facts.map((line) => <p key={line} className="card-menu-note failure-fact">{line}</p>)}
        {reported && <p className="card-menu-note failure-reported" title="Telemetry is on: Retinue sent this error's code, with no text, to help fix it."><Radio size={11} aria-hidden="true" /> Issue reported</p>}
        {codeLine && <p className="card-menu-note mono failure-code">{codeLine}</p>}
      </>}</CardMenu>}>
      {signIn && runtime && <SignInHelp provider={runtime.provider} runtimeId={runtime.id} onChecked={onSignedIn} />}
    </ProblemLine>
    {dialogNode && <Suspense fallback={null}>{dialogNode}</Suspense>}
  </>
}
