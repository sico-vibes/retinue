// In-app sign-in for every coding agent (owner, 3 December 2026 for Antigravity and Grok Build,
// 4 December 2026 for Claude Code, Codex and OpenCode). The daemon runs the vendor's own login
// command with no window and surfaces only its sign-in link (and a device code); the CLI opens
// the browser itself where it can, the owner pastes a code here when the page shows one, and
// the daemon confirms with the agent's own status before saying so. Retinue never sees the
// credential (AGENTS.md, 3 and 4 December amendments).
import { useCallback, useEffect, useRef, useState } from 'react'
import { Check, Copy, ExternalLink, LogIn } from 'lucide-react'
import { listenForDaemonEvents, rpc } from '../tauri'
import { openSafeLink } from './openSafeLink'
import { reasonText } from './errorCopy'
import './providerSignIn.css'

export type InAppSignInProvider = 'claude' | 'codex' | 'opencode' | 'antigravity' | 'grok'
export type SignInPhase = 'starting' | 'waiting' | 'verifying' | 'succeeded' | 'failed' | 'cancelled' | 'expired'

export interface SignInFlow {
  flowId: string
  provider: InAppSignInProvider
  phase: SignInPhase
  url?: string | null
  userCode?: string | null
  needsCode: boolean
  /** The page may show a code to paste, though the CLI usually finishes alone (Claude Code). */
  acceptsCode?: boolean
  /** The CLI opens the browser itself; the link on screen is only the fallback. */
  opensBrowser?: boolean
  method?: string
  accountId?: string | null
  expiresAt?: string | null
  reason?: string | null
}

export function inAppSignInProvider(provider: string | null | undefined): InAppSignInProvider | null {
  const key = String(provider ?? '').toLowerCase()
  return key in SIGN_IN_NAMES ? key as InAppSignInProvider : null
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
const SIGN_IN_NAMES: Record<InAppSignInProvider, string> = { claude: 'Claude Code', codex: 'Codex', opencode: 'OpenCode', antigravity: 'Antigravity', grok: 'Grok Build' }

type SignInChoice = { method: string; label: string }
/** The ways each agent signs in from the app, first one the default. OpenCode's providers that
 * take only an API key keep the terminal (a key never goes on a command line). */
export const SIGN_IN_CHOICES: Record<InAppSignInProvider, SignInChoice[]> = {
  claude: [{ method: '', label: 'Sign in to Claude Code' }],
  codex: [{ method: '', label: 'Sign in to Codex' }],
  opencode: [{ method: 'chatgpt', label: 'Sign in with ChatGPT' }, { method: 'copilot', label: 'Sign in with GitHub Copilot' }],
  antigravity: [{ method: '', label: 'Sign in to Antigravity' }],
  grok: [{ method: 'browser', label: 'Sign in to Grok Build' }],
}
/** A second way, shown as a link under the button. */
const OTHER_WAY: Partial<Record<InAppSignInProvider, SignInChoice>> = { grok: { method: 'code', label: 'Use a code instead' } }

const SIGN_IN_NOTES: Record<InAppSignInProvider, string> = {
  claude: 'Your browser opens Claude’s own sign-in. Retinue never sees your sign-in.',
  codex: 'Your browser opens ChatGPT’s own sign-in. Retinue never sees your sign-in.',
  opencode: 'Sign in with your ChatGPT plan or GitHub Copilot. Retinue never sees your sign-in.',
  antigravity: 'Google asks you to approve Retinue in your browser. Then paste the code it shows here.',
  grok: 'Your browser opens xAI’s own sign-in. Retinue never sees your sign-in.',
}

const SETTLED: SignInPhase[] = ['succeeded', 'failed', 'cancelled', 'expired']
/** How long "Signed in" stays before the row moves on, so a click never confirms something unseen (OpenBot holds it for one second). */
const CONFIRMED_FOR_MS = 1000

export function ProviderSignIn({ provider, accountId = null, compact = false, onSignedIn }: {
  provider: InAppSignInProvider
  /** A named account: the CLI signs in with that account's own folder. */
  accountId?: string | null
  compact?: boolean
  onSignedIn?: () => void
}) {
  const name = SIGN_IN_NAMES[provider]
  const [flow, setFlow] = useState<SignInFlow | null>(null)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const [code, setCode] = useState('')
  const [copied, setCopied] = useState(false)
  /** The owner said the page showed a code (Claude Code's "Paste code here if prompted"). */
  const [pasting, setPasting] = useState(false)
  const lastMethod = useRef('')
  const openedUrl = useRef<string | null>(null)
  const flowRef = useRef<SignInFlow | null>(null)
  flowRef.current = flow

  const apply = useCallback((next: SignInFlow | null) => {
    if (!next) return
    setFlow(next)
    // The browser opens once; the link stays on screen in case nothing opened. A CLI that
    // opens the browser itself is left to do it, so the page never opens twice.
    const url = safeSignInUrl(next.url)
    if (next.phase === 'waiting' && url && !next.opensBrowser && openedUrl.current !== url) { openedUrl.current = url; void openSafeLink(url) }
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

  const start = async (method: string) => {
    setBusy(true); setProblem(null); setCode(''); setPasting(false); openedUrl.current = null; lastMethod.current = method
    const params: Record<string, string> = { provider }
    if (method) params.method = method
    if (accountId) params.accountId = accountId
    try { apply(await rpc<SignInFlow>('account.signIn.start', params)) } catch (reason) { setProblem(reasonText(reason, `${name}'s sign-in could not be started.`)) } finally { setBusy(false) }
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
  const showCodeBox = !!flow && (flow.needsCode || (!!flow.acceptsCode && pasting))

  if (phase === 'succeeded') {
    return <div className="provider-sign-in is-done" role="status" data-sign-in="succeeded"><Check size={14} aria-hidden="true" /><span>Signed in to {name}.</span></div>
  }

  if (phase === 'starting' || phase === 'waiting' || phase === 'verifying') {
    return <div className={`provider-sign-in${compact ? ' compact' : ''}`} data-sign-in={phase}>
      <p className="provider-sign-in-lead" role="status" aria-live="polite">
        {phase === 'starting' ? 'Preparing sign-in…'
          : phase === 'verifying' ? `Checking with ${name}…`
            : flow?.needsCode ? 'Approve Retinue in your browser, then paste the code the page shows.'
              : flow?.userCode ? 'Enter this code on the page that opened, then approve.'
                : flow?.opensBrowser ? 'Finish signing in in your browser. Retinue carries on by itself.' : 'Waiting for you to approve sign-in in your browser.'}
      </p>
      {url && phase === 'waiting' && <button type="button" className="ghost-button small provider-sign-in-link" onClick={() => void openSafeLink(url)}><ExternalLink size={13} aria-hidden="true" />{flow?.opensBrowser ? 'Browser didn’t open? Open sign-in page' : 'Open sign-in page'}</button>}
      {flow?.userCode && phase === 'waiting' && <div className="provider-sign-in-code">
        <span>Verification code</span>
        <code data-sign-in-code>{flow.userCode}</code>
        <button type="button" className="icon-button tiny" aria-label="Copy the code" title={copied ? 'Copied' : 'Copy the code'} onClick={() => void copyCode()}>{copied ? <Check size={13} /> : <Copy size={13} />}</button>
      </div>}
      {flow?.acceptsCode && !flow.needsCode && !pasting && phase === 'waiting' && <button type="button" className="queue-link" onClick={() => setPasting(true)}>The page showed a code?</button>}
      {showCodeBox && phase === 'waiting' && <form className="provider-sign-in-form" onSubmit={(event) => { event.preventDefault(); void submit() }}>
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
      {phase === 'failed' || phase === 'expired'
        ? <button type="button" className="primary-button small" disabled={busy} onClick={() => void start(lastMethod.current)}><LogIn size={13} aria-hidden="true" />Try again</button>
        : SIGN_IN_CHOICES[provider].map((choice, index) => <button key={choice.method || 'default'} type="button" className={index === 0 ? 'primary-button small' : 'secondary-button small'} disabled={busy} onClick={() => void start(choice.method)}><LogIn size={13} aria-hidden="true" />{choice.label}</button>)}
    </div>
    {OTHER_WAY[provider] && <button type="button" className="queue-link" disabled={busy} onClick={() => void start(OTHER_WAY[provider]!.method)}>{OTHER_WAY[provider]!.label}</button>}
    {!compact && !phase && <small className="sign-in-help-note">{SIGN_IN_NOTES[provider]}</small>}
    {problem && <small className="sign-in-help-problem" role="alert">{problem}</small>}
  </div>
}
