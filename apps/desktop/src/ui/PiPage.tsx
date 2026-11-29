// Settings > Coding agents > Pi (owner, 16 November 2026): Pi as an optional way to reach many model providers.
// Retinue keeps each provider's API key in Windows Credential Manager and hands it only to the Pi process it starts.
// Contract: docs/plans/vault-channels-pi.md, section C.
// Sign-in (owner, 29 November 2026): for providers Pi can sign in to with an account, Retinue opens Pi's own login in a
// terminal window. Pi keeps that credential in its own folder; Retinue only sees which providers are signed in.
import { platform as hostPlatform } from '../transport/platform'
import { secretStoreName } from './platformCopy'
import { useCallback, useEffect, useState } from 'react'
import { Check, ExternalLink, KeyRound, LogIn, LogOut, Trash2 } from 'lucide-react'
import { rpc } from '../tauri'
import { ConfirmDialog } from './BlobPage'
import { SettingsGroup } from './SettingsParts'
import { openSafeLink } from './openSafeLink'
import './accounts.css'
import './pi.css'

export type PiProvider = { id: string; name: string; keyEnv: string; hasKey: boolean; models: number | null; docsUrl: string | null; /** The words of Pi's account login, or null where Pi takes a key only. */ signIn?: string | null; signedIn?: boolean }
type SignInReply = { ok: boolean; command?: string; detail?: string | null }
/** How long the page keeps checking for a sign-in to finish. */
const SIGN_IN_WAIT_MS = 10 * 60_000
export type PiState = { installed: boolean; version: string | null; installHint?: string | null; providers: PiProvider[] }

const messageOf = (reason: unknown, fallback: string) => reason instanceof Error && reason.message ? reason.message : typeof reason === 'string' && reason ? reason : fallback

function ProviderRow({ provider, onChanged, waiting, onWait }: { provider: PiProvider; onChanged: () => void; waiting: boolean; onWait: (id: string | null) => void }) {
  const [editing, setEditing] = useState(false)
  const [key, setKey] = useState('')
  const [busy, setBusy] = useState(false)
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null)
  const [removing, setRemoving] = useState(false)
  const act = async (work: () => Promise<unknown>, fallback: string) => {
    setBusy(true); setNote(null)
    try { await work() } catch (reason) { setNote({ ok: false, text: messageOf(reason, fallback) }) } finally { setBusy(false) }
  }
  const save = () => act(async () => { await rpc('pi.key.set', { provider: provider.id, key: key.trim() }); setKey(''); setEditing(false); onChanged() }, 'That key could not be saved.')
  const signIn = () => act(async () => {
    const reply = await rpc<SignInReply>('pi.signin.start', { provider: provider.id })
    if (reply.ok) { onWait(provider.id); setNote({ ok: true, text: `Finish signing in to ${provider.signIn} in the window Pi opened.` }) }
    else setNote({ ok: false, text: `${reply.detail ?? 'Pi could not open a sign-in window.'}${reply.command ? ` ${reply.command}` : ''}` })
  }, 'Pi could not start signing in.')
  const signOut = () => act(async () => {
    const reply = await rpc<SignInReply>('pi.signin.logout', { provider: provider.id })
    if (!reply.ok) setNote({ ok: false, text: reply.detail ?? `Pi did not sign out of ${provider.name}.` })
    onChanged()
  }, 'Pi could not sign out.')
  useEffect(() => { if (provider.signedIn && waiting) { onWait(null); setNote({ ok: true, text: `Pi is signed in to ${provider.signIn}.` }) } }, [provider.signedIn, waiting, onWait, provider.signIn])
  const facts = [provider.signedIn ? `Signed in with ${provider.signIn}` : null, provider.hasKey ? 'Key saved' : null, (provider.hasKey || provider.signedIn) && provider.models !== null ? `${provider.models} model${provider.models === 1 ? '' : 's'}` : null].filter(Boolean)
  const test = () => act(async () => { const reply = await rpc<{ ok: boolean; detail: string | null }>('pi.key.test', { provider: provider.id }); setNote({ ok: reply.ok, text: reply.detail ?? (reply.ok ? 'The key works.' : 'The key did not work.') }) }, 'The key could not be tested.')
  return <div className="pi-row">
    <div className="pi-row-main">
      <KeyRound size={14} aria-hidden="true" />
      <span className="account-row-copy"><strong>{provider.name}</strong><small>{facts.length ? facts.join(' · ') : provider.signIn ? 'Not signed in · No key' : 'No key'}</small></span>
      {provider.docsUrl && <button type="button" className="icon-button" aria-label={`Where to get a ${provider.name} key`} title="Where to get a key" onClick={() => void openSafeLink(provider.docsUrl!)}><ExternalLink size={13} aria-hidden="true" /></button>}
      {provider.signIn && (provider.signedIn
        ? <button type="button" className="secondary-button small" disabled={busy} onClick={() => void signOut()}><LogOut size={13} aria-hidden="true" />Sign out</button>
        : <button type="button" className="secondary-button small" disabled={busy || waiting} title={`Sign in with ${provider.signIn} through Pi`} onClick={() => void signIn()}><LogIn size={13} aria-hidden="true" />{waiting ? 'Waiting…' : 'Sign in'}</button>)}
      {provider.hasKey && <button type="button" className="secondary-button small" disabled={busy} onClick={() => void test()}>Test</button>}
      <button type="button" className="secondary-button small" disabled={busy} aria-expanded={editing} onClick={() => setEditing((value) => !value)}>{provider.hasKey ? 'Replace' : 'Add key'}</button>
      {provider.hasKey && <button type="button" className="icon-button" aria-label={`Remove the ${provider.name} key`} title="Remove" disabled={busy} onClick={() => setRemoving(true)}><Trash2 size={14} aria-hidden="true" /></button>}
    </div>
    {editing && <form className="pi-key-form" autoComplete="off" onSubmit={(event) => { event.preventDefault(); if (key.trim()) void save() }}>
      <input className="text-input" type="password" autoComplete="new-password" spellCheck={false} value={key} placeholder={`${provider.name} API key`} aria-label={`${provider.name} API key`} autoFocus onChange={(event) => setKey(event.target.value)} />
      <button type="submit" className="primary-button small" disabled={busy || !key.trim()}>Save</button>
    </form>}
    {note && <p className={`pi-note ${note.ok ? 'ok' : 'error'}`} role={note.ok ? 'status' : 'alert'}>{note.ok && <Check size={13} aria-hidden="true" />}{note.text}</p>}
    {removing && <ConfirmDialog title={`Remove the ${provider.name} key?`} body="Employees using Pi with this provider stop working until you add a key again." confirmLabel="Remove" cancelLabel="Keep it" tone="warning"
      onConfirm={() => { setRemoving(false); void act(async () => { await rpc('pi.key.delete', { provider: provider.id }); onChanged() }, 'That key could not be removed.') }} onCancel={() => setRemoving(false)} />}
  </div>
}

export function PiPage() {
  const [state, setState] = useState<PiState | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const load = useCallback(() => { void rpc<PiState>('pi.providers', {}).then(setState).catch((reason) => { setProblem(messageOf(reason, 'Pi could not be checked.')); setState({ installed: false, version: null, providers: [] }) }) }, [])
  useEffect(load, [load])
  const [waiting, setWaiting] = useState<string | null>(null)
  // While Pi's login window is open, check every few seconds whether it has finished.
  useEffect(() => {
    if (!waiting) return
    const poll = window.setInterval(load, 3000)
    const stop = window.setTimeout(() => setWaiting(null), SIGN_IN_WAIT_MS)
    return () => { window.clearInterval(poll); window.clearTimeout(stop) }
  }, [waiting, load])
  const withKeys = state?.providers.filter((provider) => provider.hasKey || provider.signedIn).length ?? 0
  const providers = [...(state?.providers ?? [])].sort((a, b) => Number(Boolean(b.signIn)) - Number(Boolean(a.signIn)))
  return <>
    <p className="settings-intro">Pi is an optional coding agent that reaches many model providers, with your own account or your own API keys. Retinue keeps the keys in {secretStoreName(hostPlatform().os)} and gives them only to the Pi it starts. When you sign in, Pi keeps that sign-in itself; using a subscription through Pi is subject to that provider’s terms.</p>
    {problem && <p className="new-project-error" role="alert">{problem}</p>}
    {state === null ? <p className="settings-empty">Checking for Pi…</p> : <>
      <SettingsGroup title="Pi">
        <div className="pi-status"><span className="account-row-copy"><strong>{state.installed ? `Pi ${state.version ?? ''}`.trim() : 'Pi isn’t installed'}</strong>
          <small>{state.installed ? (withKeys ? `${withKeys} provider${withKeys === 1 ? '' : 's'} ready. Choose Pi as an employee's coding agent to use it.` : 'Sign in or add a provider key below to start.') : 'Install it with npm, then come back here.'}</small></span>
          {!state.installed && <code className="pi-install">{state.installHint ?? 'npm install -g @earendil-works/pi-coding-agent'}</code>}
        </div>
      </SettingsGroup>
      <SettingsGroup title="Providers">
        {!state.providers.length && <p className="settings-empty">{state.installed ? 'Pi reported no providers.' : 'Providers appear once Pi is installed.'}</p>}
        {providers.map((provider) => <ProviderRow key={provider.id} provider={provider} onChanged={load} waiting={waiting === provider.id} onWait={setWaiting} />)}
      </SettingsGroup>
    </>}
  </>
}
