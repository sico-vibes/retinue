// Phase 5: Settings > Secrets, and the secure form when a bot asks for one. Values go to the Windows
// Credential Manager or a one-use file through the daemon. There is no way to read one back here.
import { platform as hostPlatform } from '../transport/platform'
import { secretStoreFallbackNote, secretStoreName } from './platformCopy'
import { useCallback, useEffect, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { KeyRound, Trash2 } from 'lucide-react'
import { listenForDaemonEvents, rpc } from '../tauri'
import { ConfirmDialog } from './ConfirmDialog'
import { useDialogAccessibility, useDialogEntered } from './dialogFocus'
import { Button, LoadError } from './parts'
import { LoadingBlock } from './Skeleton'
import { SettingsGroup } from './SettingsParts'
import { useEntityNoun } from './vocabulary'
import './accounts.css'
import { EmptyState } from './EmptyState'
import { reasonText } from './errorCopy'
import { secondsLeft } from './expiry'
export { secondsLeft } from './expiry'


export type SecretRow = { name: string; updatedAt: string | null; usedBy: string[] }
export type SecretRequest = { id: string; sessionId: string; name: string; reason: string; botName: string; expiresAt: string | null }

/** Why this name can't be used, or null. The daemon checks again. */
export function secretNameProblem(name: string): string | null {
  if (!name) return 'Give it a name.'
  if (name.length > 64) return 'A name is at most 64 characters.'
  return /^[A-Za-z0-9_.-]+$/.test(name) ? null : 'Use letters, numbers, dots, dashes and underscores.'
}

export function SecretsPage() {
  const nouns = useEntityNoun({ plural: true })
  const [secrets, setSecrets] = useState<SecretRow[] | null>(null)
  const [loadFailed, setLoadFailed] = useState(false)
  const [name, setName] = useState('')
  const [value, setValue] = useState('')
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const [removing, setRemoving] = useState<SecretRow | null>(null)
  const load = useCallback(() => { void rpc<{ secrets?: SecretRow[] }>('secret.list', {}).then((reply) => { setSecrets(reply?.secrets ?? []); setLoadFailed(false) }).catch(() => setLoadFailed(true)) }, [])
  useEffect(load, [load])
  const nameProblem = name ? secretNameProblem(name) : null
  const replacing = !!secrets?.some((item) => item.name === name)
  const save = async () => {
    setBusy(true); setProblem(null)
    try { await rpc('secret.set', { name, value, confirm: true }); setName(''); setValue(''); load() } catch (reason) { setProblem(reasonText(reason, 'That secret could not be saved.')) } finally { setBusy(false) }
  }
  return <>
    <p className="settings-intro">Values stay in {secretStoreName(hostPlatform().os)}, not plain text.{secretStoreFallbackNote(hostPlatform().os)} A coding agent can read its own environment, so only give a secret to {nouns} you trust.</p>
    <SettingsGroup title="Saved">
      {loadFailed && <LoadError title="Your secrets did not load" detail="They are safe. Retinue could not read the list just now." onRetry={load} />}
      {!secrets && !loadFailed && <LoadingBlock label="Loading secrets…" lines={2} />}
      {secrets?.length === 0 && <EmptyState icon={KeyRound}>No secrets yet.</EmptyState>}
      {secrets?.map((secret) => <div key={secret.name} className="secret-row" data-setting="secrets">
        <KeyRound size={14} aria-hidden="true" />
        <span className="account-row-copy"><strong>{secret.name}</strong><small>{secret.usedBy.length ? `Used by ${secret.usedBy.join(', ')}` : 'Not in use'}</small></span>
        <button type="button" className="icon-button" aria-label={`Delete ${secret.name}`} title="Delete" onClick={() => setRemoving(secret)}><Trash2 size={14} aria-hidden="true" /></button>
      </div>)}
      <form className="secret-form" data-setting="secrets" autoComplete="off" onSubmit={(event) => { event.preventDefault(); if (name && value && !nameProblem) void save() }}>
        <input className="text-input" value={name} maxLength={64} spellCheck={false} placeholder="GITHUB_TOKEN" aria-label="Secret name" aria-invalid={!!nameProblem} onChange={(event) => setName(event.target.value)} />
        <input className="text-input" type="password" value={value} autoComplete="new-password" placeholder="Value" aria-label="Secret value" onChange={(event) => setValue(event.target.value)} />
        <Button size="s" type="submit" busy={busy} disabled={!name || !value || !!nameProblem}>{replacing ? 'Replace' : 'Save'}</Button>
      </form>
      {(nameProblem || problem) && <p className="settings-row-problem" role="alert">{nameProblem ?? problem}</p>}
    </SettingsGroup>
    {removing && <ConfirmDialog title={`Delete ${removing.name}?`} body={`It's removed from ${hostPlatform().os === 'windows' ? 'the Windows Credential Manager' : secretStoreName(hostPlatform().os)}, and it can't be read back.`} confirmLabel="Delete" cancelLabel="Keep it" tone="warning"
      onConfirm={() => { const target = removing; setRemoving(null); setProblem(null); void rpc('secret.delete', { name: target.name, confirm: true }).then(load).catch((reason) => setProblem(reasonText(reason, 'That secret could not be deleted.'))) }}
      onCancel={() => setRemoving(null)} />}
  </>
}

/** Seconds left to answer, or null when the daemon gave no limit. */

function SecretRequestDialog({ request, onDone }: { request: SecretRequest; onDone: () => void }) {
  const entered = useDialogEntered()
  const [value, setValue] = useState('')
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const { ref } = useDialogAccessibility(() => undefined, () => false)
  const input = useRef<HTMLInputElement>(null)
  useEffect(() => { input.current?.focus() }, [])
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => { const timer = window.setInterval(() => setNow(Date.now()), 1000); return () => window.clearInterval(timer) }, [])
  const left = secondsLeft(request.expiresAt, now)
  const send = async (method: 'secret.request.answer' | 'secret.request.decline') => {
    setBusy(true); setProblem(null)
    try {
      await rpc(method, method === 'secret.request.answer' ? { id: request.id, value } : { id: request.id })
      setValue('')
      onDone()
    } catch (reason) { setProblem(reasonText(reason, 'That could not be done.')); setBusy(false) }
  }
  return createPortal(<div className={`sheet-backdrop blob-dialog-backdrop ${entered ? 'is-entered' : ''}`}>
    <form ref={ref as unknown as React.RefObject<HTMLFormElement>} className="blob-dialog secret-request" role="dialog" aria-modal="true" aria-labelledby="secret-request-title" tabIndex={-1} autoComplete="off" onSubmit={(event) => { event.preventDefault(); if (value) void send('secret.request.answer') }}>
      <h2 id="secret-request-title">{request.botName} is asking for {request.name}</h2>
      <p className="secret-reason">{request.reason}</p>
      {left !== null && <small className="project-settings-note" role="timer">{left > 0 ? `Answer within ${left} second${left === 1 ? '' : 's'}. The employee is waiting.` : 'This request has run out of time.'}</small>}
      <label className="new-project-field"><span>{request.name}</span>
        <input ref={input} className="text-input" type="password" value={value} autoComplete="new-password" onChange={(event) => setValue(event.target.value)} />
        <small className="project-settings-note">For this turn only. It goes to a private file that's deleted when the turn ends, and it isn't saved in the conversation. {request.botName} can read it, so what happens to it after that is up to the employee.</small>
      </label>
      {problem && <p className="new-project-error" role="alert">{problem}</p>}
      <div className="blob-dialog-actions">
        <button type="button" className="secondary-button" disabled={busy} onClick={() => void send('secret.request.decline')}>Decline</button>
        <button type="submit" className="primary-button" disabled={busy || !value || left === 0}>Give it for this turn</button>
      </div>
    </form>
  </div>, document.body)
}

/** Mounted in the full app and the companion. Shows the oldest waiting request. */
export function SecretRequests({ active = true }: { active?: boolean }) {
  const [requests, setRequests] = useState<SecretRequest[]>([])
  const load = useCallback(() => { void rpc<{ requests?: SecretRequest[] }>('secret.request.list', {}).then((reply) => setRequests(reply?.requests ?? [])).catch(() => undefined) }, [])
  useEffect(() => {
    if (!active) return
    load()
    let live = true
    let stop: (() => void) | null = null
    void listenForDaemonEvents((event) => { if (event.type === 'secret.request.changed') load() }).then((unlisten) => { if (live) stop = unlisten; else unlisten() }).catch(() => undefined)
    return () => { live = false; stop?.() }
  }, [active, load])
  const first = requests[0]
  return first ? <SecretRequestDialog key={first.id} request={first} onDone={load} /> : null
}
