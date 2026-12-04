// "Sign in again" / "Install" for a coding agent. Sign-in runs inside the app for
// every agent (owner, 4 December 2026): the daemon starts the agent's own login
// with no window. Install, and OpenCode's providers that take only an API key,
// open a terminal running the agent's own command (a fixed table in the native
// shell; nothing typed here reaches the command), then let the user say they are
// done so the app checks again.
import { useState } from 'react'
import { Download, KeyRound, LogIn, RefreshCw } from 'lucide-react'
import { rpc, runtimeTerminal } from '../tauri'
import { providerBrand } from './providerBrand'
import { ProviderSignIn, inAppSignInProvider } from './ProviderSignIn'
import './signInHelp.css'
import { reasonText } from './errorCopy'

export type SignInProvider = 'claude' | 'codex' | 'opencode'

export function signInProvider(provider: string | null | undefined): SignInProvider | null {
  const key = String(provider ?? '').toLowerCase()
  return key === 'claude' || key === 'codex' || key === 'opencode' ? key : null
}

/** A runtime whose sign-in failed during a turn, or that discovery found signed out. */
export function needsSignIn(runtime: { authState?: string } | null | undefined): boolean {
  const state = String(runtime?.authState ?? '').toLowerCase()
  return state === 'sign_in_failed' || state === 'unauthenticated' || state === 'signed_out'
}


export function SignInHelp({ provider, runtimeId, mode = 'login', compact = false, onChecked }: {
  provider: string | null | undefined
  /** The runtime to clear and check again once the user has signed in. */
  runtimeId?: string | null
  mode?: 'login' | 'install'
  compact?: boolean
  onChecked?: () => void
}) {
  // Every coding agent signs in inside the app (owner, 3 and 4 December 2026).
  const inApp = mode === 'login' ? inAppSignInProvider(provider) : null
  if (inApp === 'opencode') {
    // OpenCode's ChatGPT and Copilot sign-ins run here; a provider that takes only an API key
    // keeps the terminal, because a key never goes on a command line.
    return <div className="sign-in-help-choices">
      <ProviderSignIn provider="opencode" compact={compact} onSignedIn={onChecked} />
      <TerminalSignInHelp provider="opencode" runtimeId={runtimeId} mode="key" compact={compact} onChecked={onChecked} />
    </div>
  }
  if (inApp) return <ProviderSignIn provider={inApp} compact={compact} onSignedIn={onChecked} />
  return <TerminalSignInHelp provider={provider} runtimeId={runtimeId} mode={mode} compact={compact} onChecked={onChecked} />
}

function TerminalSignInHelp({ provider, runtimeId, mode = 'login', compact = false, onChecked }: {
  provider: string | null | undefined
  runtimeId?: string | null
  /** `key`: OpenCode's sign-in for a provider that takes only an API key. */
  mode?: 'login' | 'install' | 'key'
  compact?: boolean
  onChecked?: () => void
}) {
  const key = signInProvider(provider)
  const [opened, setOpened] = useState(false)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  if (!key) return null
  const name = providerBrand(key).name
  const open = async () => {
    setBusy(true)
    setProblem(null)
    try { await runtimeTerminal(key, mode === 'install' ? 'install' : 'login'); setOpened(true) } catch (reason) { setProblem(reasonText(reason, 'The terminal could not be opened.')) } finally { setBusy(false) }
  }
  const check = async () => {
    setBusy(true)
    setProblem(null)
    try {
      if (runtimeId) await rpc('runtime.auth.clear', { runtimeId })
      else await rpc('runtime.refresh')
      onChecked?.()
    } catch (reason) { setProblem(reasonText(reason, 'The terminal could not be opened.')) } finally { setBusy(false) }
  }
  return <div className={`sign-in-help${compact ? ' compact' : ''}`}>
    <div className="sign-in-help-actions">
      <button type="button" className={opened || mode === 'key' ? 'secondary-button small' : 'primary-button small'} disabled={busy} onClick={() => void open()}>
        {mode === 'install' ? <Download size={13} aria-hidden="true" /> : mode === 'key' ? <KeyRound size={13} aria-hidden="true" /> : <LogIn size={13} aria-hidden="true" />}
        {mode === 'install' ? `Install ${name}` : opened ? 'Open the terminal again' : mode === 'key' ? 'Use an API key' : `Sign in to ${name}`}
      </button>
      {opened && <button type="button" className="primary-button small" disabled={busy} onClick={() => void check()}><RefreshCw size={13} aria-hidden="true" />{mode === 'install' ? 'Done — check again' : 'I’ve signed in — check again'}</button>}
    </div>
    {!compact && !opened && <small className="sign-in-help-note">{mode === 'install'
      ? `Opens a terminal that installs ${name}, then starts its sign-in.`
      : mode === 'key' ? 'For Anthropic, OpenCode Go and other providers that take an API key: opens a terminal running OpenCode’s sign-in, so the key never passes through Retinue.'
      : key === 'claude' ? 'Opens a terminal with Claude Code. Type /login there and follow the browser.' : `Opens a terminal running ${name}’s sign-in. Follow the browser, then come back.`}</small>}
    {problem && <small className="sign-in-help-problem" role="alert">{problem}</small>}
  </div>
}
