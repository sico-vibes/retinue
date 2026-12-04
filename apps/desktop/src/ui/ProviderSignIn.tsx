// In-app sign-in for Antigravity and Grok Build (owner, 3 December 2026, after OpenBot's
// "Connect your AI" screen). The daemon runs the vendor's own login command and surfaces only
// its sign-in link (and Grok's device code); the owner approves in the browser, pastes
// Antigravity's code here, and the daemon confirms with the agent's own status before saying
// so. Retinue never sees the credential (AGENTS.md, 3 December amendment).
import { useCallback, useEffect, useRef, useState } from 'react'
import { Check, Copy, ExternalLink, LogIn } from 'lucide-react'
import { listenForDaemonEvents, rpc } from '../tauri'
import { openSafeLink } from './openSafeLink'
import { reasonText } from './errorCopy'
import './providerSignIn.css'

export type InAppSignInProvider = 'antigravity' | 'grok'
export type SignInPhase = 'starting' | 'waiting' | 'verifying' | 'succeeded' | 'failed' | 'cancelled' | 'expired'

export interface SignInFlow {
  flowId: string
  provider: InAppSignInProvider
  phase: SignInPhase
  url?: string | null
  userCode?: string | null
  needsCode: boolean
  expiresAt?: string | null
  reason?: string | null
}

export function inAppSignInProvider(provider: string | null | undefined): InAppSignInProvider | null {
  const key = String(provider ?? '').toLowerCase()
  return key === 'antigravity' || key === 'grok' ? key : null
}

/** A link is shown only when it is https; the daemon has already checked the vendor's host. */
export function safeSignInUrl(url: string | null | undefined): string | null {
  if (!url) return null
  try { return new URL(url).protocol === 'https:' ? url : null } catch { return null }
}

export function failureSentence(reason: string | null | undefined, name: string): string {
  if (reason === 'no_link') return `${name} did not give a sign-in link. Check that it is installed and up to date, then try again.`
  if (reason === 'not_signed_in') return `${name} still says you are signed out. Try again.`
  if (reason === 'exited') return `${name}'s sign-in stopped before it finished. Try again.`
  return `${name} could not finish signing in. Try again.`
}

/** The names the owner chose on 3 December 2026 (xAI renamed Cursor to Grok Build). */
const SIGN_IN_NAMES: Record<InAppSignInProvider, string> = { antigravity: 'Antigravity', grok: 'Grok Build' }

const SETTLED: SignInPhase[] = ['succeeded', 'failed', 'cancelled', 'expired']
/** How long "Signed in" stays before the row moves on, so a click never confirms something unseen (OpenBot holds it for one second). */
const CONFIRMED_FOR_MS = 1000

export function ProviderSignIn({ provider, compact = false, onSignedIn }: { provider: InAppSignInProvider; compact?: boolean; onSignedIn?: () => void }) {
  const name = SIGN_IN_NAMES[provider]
  const [flow, setFlow] = useState<SignInFlow | null>(null)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const [code, setCode] = useState('')
  const [copied, setCopied] = useState(false)
  const openedUrl = useRef<string | null>(null)
  const flowRef = useRef<SignInFlow | null>(null)
  flowRef.current = flow

  const apply = useCallback((next: SignInFlow | null) => {
    if (!next) return
    setFlow(next)
    // The browser opens once by itself; the link stays on screen in case nothing opened.
    const url = safeSignInUrl(next.url)
    if (next.phase === 'waiting' && url && openedUrl.current !== url) { openedUrl.current = url; void openSafeLink(url) }
  }, [])

  const refresh = useCallback(async () => {
    const current = flowRef.current
    if (!current || SETTLED.includes(current.phase)) return
    try { apply(await rpc<SignInFlow>('account.signIn.status', { flowId: current.flowId })) } catch { /* the event or the next tick tries again */ }
  }, [apply])

  // Follow the flow by its content-free event, with a slow tick as a fallback.
  useEffect(() => {
    if (!flow || SETTLED.includes(flow.phase)) return
    let live = true
    let stop: (() => void) | undefined
    void listenForDaemonEvents((event) => {
      const payload = (event.payload ?? {}) as { flowId?: string }
      if (event.type === 'account.signIn.changed' && payload.flowId === flowRef.current?.flowId) void refresh()
    }).then((unlisten) => { if (live) stop = unlisten; else unlisten() }).catch(() => undefined)
    const timer = window.setInterval(() => void refresh(), 2000)
    return () => { live = false; stop?.(); window.clearInterval(timer) }
  }, [flow?.flowId, flow?.phase, refresh])

  useEffect(() => {
    if (flow?.phase !== 'succeeded') return
    const timer = window.setTimeout(() => onSignedIn?.(), CONFIRMED_FOR_MS)
    return () => window.clearTimeout(timer)
  }, [flow?.phase, onSignedIn])

  const start = async () => {
    setBusy(true); setProblem(null); setCode(''); openedUrl.current = null
    try { apply(await rpc<SignInFlow>('account.signIn.start', { provider })) } catch (reason) { setProblem(reasonText(reason, `${name}'s sign-in could not be started.`)) } finally { setBusy(false) }
  }
  const submit = async () => {
    const value = code.trim()
    if (!flow || !value) return
    setBusy(true); setProblem(null)
    // The code never appears in an error here: only the daemon's own sentence or ours.
    try { apply(await rpc<SignInFlow>('account.signIn.submit', { flowId: flow.flowId, code: value })); setCode('') } catch { setProblem('That code was not accepted. Copy it again from the browser.') } finally { setBusy(false) }
  }
  const cancel = async () => {
    if (!flow) return
    try { await rpc('account.signIn.cancel', { flowId: flow.flowId }) } catch { /* the flow ends by itself */ }
    setFlow(null); setCode('')
  }
  const copyCode = async () => {
    if (!flow?.userCode) return
    try { await navigator.clipboard.writeText(flow.userCode); setCopied(true); window.setTimeout(() => setCopied(false), 1500) } catch { /* the code is on screen */ }
  }

  const phase = flow?.phase
  const url = safeSignInUrl(flow?.url)

  if (phase === 'succeeded') {
    return <div className="provider-sign-in is-done" role="status" data-sign-in="succeeded"><Check size={14} aria-hidden="true" /><span>Signed in to {name}.</span></div>
  }

  if (phase === 'starting' || phase === 'waiting' || phase === 'verifying') {
    return <div className={`provider-sign-in${compact ? ' compact' : ''}`} data-sign-in={phase}>
      <p className="provider-sign-in-lead" role="status" aria-live="polite">
        {phase === 'starting' ? 'Preparing sign-in…'
          : phase === 'verifying' ? `Checking with ${name}…`
            : flow?.needsCode ? 'Approve Retinue in your browser, then paste the code the page shows.' : 'Waiting for you to approve sign-in in your browser.'}
      </p>
      {url && phase === 'waiting' && <button type="button" className="ghost-button small provider-sign-in-link" onClick={() => void openSafeLink(url)}><ExternalLink size={13} aria-hidden="true" />Open sign-in page</button>}
      {flow?.userCode && phase === 'waiting' && <div className="provider-sign-in-code">
        <span>Verification code</span>
        <code data-sign-in-code>{flow.userCode}</code>
        <button type="button" className="icon-button tiny" aria-label="Copy the code" title={copied ? 'Copied' : 'Copy the code'} onClick={() => void copyCode()}>{copied ? <Check size={13} /> : <Copy size={13} />}</button>
      </div>}
      {flow?.needsCode && phase === 'waiting' && <form className="provider-sign-in-form" onSubmit={(event) => { event.preventDefault(); void submit() }}>
        <input className="text-input" aria-label={`${name} sign-in code`} placeholder="Paste the code" autoComplete="off" spellCheck={false} value={code} maxLength={512} onChange={(event) => setCode(event.target.value)} />
        <button type="submit" className="primary-button small" disabled={busy || !code.trim()}>Continue</button>
      </form>}
      <div className="provider-sign-in-actions"><button type="button" className="secondary-button small" onClick={() => void cancel()}>Cancel sign-in</button></div>
      {problem && <small className="sign-in-help-problem" role="alert">{problem}</small>}
    </div>
  }

  return <div className={`provider-sign-in${compact ? ' compact' : ''}`} data-sign-in={phase ?? 'idle'}>
    {(phase === 'failed' || phase === 'expired') && <p className="provider-sign-in-lead" role="alert">{phase === 'expired' ? 'Sign-in expired. Start again.' : failureSentence(flow?.reason, name)}</p>}
    <div className="provider-sign-in-actions">
      <button type="button" className="primary-button small" disabled={busy} onClick={() => void start()}><LogIn size={13} aria-hidden="true" />{phase === 'failed' || phase === 'expired' ? 'Try again' : `Sign in to ${name}`}</button>
    </div>
    {!compact && !phase && <small className="sign-in-help-note">{provider === 'antigravity' ? 'Google asks you to approve Retinue in your browser. Then paste the code it shows here.' : 'Grok Build asks you to approve in your browser with a short code. Retinue never sees your sign-in.'}</small>}
    {problem && <small className="sign-in-help-problem" role="alert">{problem}</small>}
  </div>
}
