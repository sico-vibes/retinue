// Issue #15: the outbound task-list webhook. Retinue POSTs content-free task-list changes
// (`plan.updated`, `turn.started`, `turn.finished`) to an https address the owner runs, with a
// bearer token kept in the credential store. Off until the owner turns it on and confirms.
import { useEffect, useState } from 'react'
import { ShieldAlert } from 'lucide-react'
import { rpc } from '../tauri'
import { Button, LoadError, toast } from './parts'
import { platform as hostPlatform } from '../transport/platform'
import { secretStoreName } from './platformCopy'
import { RowSwitch, SettingsGroup, SettingsRow } from './SettingsParts'
import { useDialogAccessibility, useDialogEntered } from './dialogFocus'
import { usedAgo } from './agoText'

export type WebhookStatus = { enabled: boolean; url: string | null; hasToken: boolean; lastDeliveryAt: string | null; lastError: string | null; dropped: number }

export function normalizeWebhookStatus(raw: unknown): WebhookStatus | null {
  if (!raw || typeof raw !== 'object') return null
  const value = raw as Record<string, unknown>
  return {
    enabled: value.enabled === true,
    url: typeof value.url === 'string' && value.url.trim() ? value.url : null,
    hasToken: value.hasToken === true,
    lastDeliveryAt: typeof value.lastDeliveryAt === 'string' ? value.lastDeliveryAt : null,
    lastError: typeof value.lastError === 'string' && value.lastError.trim() ? value.lastError : null,
    dropped: typeof value.dropped === 'number' && Number.isFinite(value.dropped) ? value.dropped : 0,
  }
}

const message = (error: unknown, fallback: string) => error instanceof Error && error.message ? error.message : typeof error === 'object' && error && typeof (error as { message?: unknown }).message === 'string' ? String((error as { message: string }).message) : fallback

export function ExternalWebhook({ connected }: { connected: boolean }) {
  const [status, setStatus] = useState<WebhookStatus | null>(null)
  const [url, setUrl] = useState('')
  const [token, setToken] = useState('')
  const [busy, setBusy] = useState(false)
  const [consent, setConsent] = useState(false)
  const [loadFailed, setLoadFailed] = useState(false)
  const [tries, setTries] = useState(0)
  const [problem, setProblem] = useState<string | null>(null)

  useEffect(() => {
    if (!connected) return
    let active = true
    rpc<unknown>('external.webhook.status', {}).then((next) => {
      if (!active) return
      const value = normalizeWebhookStatus(next)
      setStatus(value); setLoadFailed(false)
      setUrl(value?.url ?? '')
    }).catch(() => { if (active) setLoadFailed(true) })
    return () => { active = false }
  }, [connected, tries])

  const apply = async (method: 'external.webhook.set' | 'external.webhook.clear', params: Record<string, unknown>, done: string) => {
    setBusy(true); setProblem(null)
    try {
      const next = normalizeWebhookStatus(await rpc<unknown>(method, params))
      setStatus(next)
      setUrl(next?.url ?? '')
      setToken('')
      toast(done)
      return true
    } catch (error) {
      setProblem(message(error, 'The webhook could not be changed.'))
      return false
    } finally { setBusy(false) }
  }

  if (!status) return loadFailed ? <SettingsGroup title="Send task lists to a dashboard"><LoadError title="The dashboard settings did not load" detail="Nothing was changed. Retinue could not read them just now." onRetry={() => setTries((count) => count + 1)} /></SettingsGroup> : null
  const trimmedUrl = url.trim()
  const urlChanged = trimmedUrl !== (status.url ?? '')
  const ready = (!!trimmedUrl || !!status.url) && (status.hasToken || !!token.trim())
  const save = () => void apply('external.webhook.set', { ...(urlChanged && trimmedUrl ? { url: trimmedUrl } : {}), ...(token.trim() ? { token: token.trim() } : {}) }, 'Saved.')
  const turnOn = async () => {
    const ok = await apply('external.webhook.set', { enabled: true, confirm: true, ...(urlChanged && trimmedUrl ? { url: trimmedUrl } : {}), ...(token.trim() ? { token: token.trim() } : {}) }, 'On. Task-list changes now go to your dashboard.')
    if (ok) setConsent(false)
  }
  const delivered = status.lastDeliveryAt ? usedAgo(status.lastDeliveryAt) : null

  return <>
    <SettingsGroup title="Send task lists to a dashboard">
      <SettingsRow settingKey="external.webhook.enabled" hint={!status.enabled && !ready ? 'Add the https address and the token first.' : "Posts each employee's task list when it changes, and when a turn starts or ends. Never message text, tool output, paths or thinking."}>
        <RowSwitch label="Send task-list changes to a dashboard" checked={status.enabled} disabled={!connected || busy || (!status.enabled && !ready)} ask={(next) => { if (next) setConsent(true); return next }} onSave={() => apply('external.webhook.set', { enabled: false }, 'Off. Nothing more is sent.')} />
      </SettingsRow>
      <SettingsRow stacked settingKey="external.webhook.url" hint="An https address your dashboard listens on.">
        <input className="text-input" type="url" inputMode="url" spellCheck={false} autoComplete="off" placeholder="https://dashboard.example.com/retinue" value={url} disabled={busy} onChange={(event) => setUrl(event.target.value)} aria-label="Webhook address" />
      </SettingsRow>
      <SettingsRow stacked settingKey="external.webhook.token" hint={status.hasToken ? `A token is saved in ${secretStoreName(hostPlatform().os)}. Type a new one to replace it.` : `Sent as the Authorization header. Kept in ${secretStoreName(hostPlatform().os)}, never shown again.`}>
        <input className="text-input" type="password" spellCheck={false} autoComplete="new-password" placeholder={status.hasToken ? 'Saved' : '8 or more characters'} value={token} disabled={busy} onChange={(event) => setToken(event.target.value)} aria-label="Webhook bearer token" />
      </SettingsRow>
      <SettingsRow settingKey="external.webhook.last" detail={status.lastError ? `Failed: ${status.lastError}` : delivered ? `Delivered ${delivered}` : 'Nothing sent yet'}>
        <span className="task-webhook-actions">
          <Button size="s" disabled={busy || (!urlChanged && !token.trim())} onClick={save}>Save</Button>
          <Button size="s" disabled={busy || (!status.url && !status.hasToken)} onClick={() => void apply('external.webhook.clear', {}, 'Cleared. The address and token are gone.')}>Clear</Button>
        </span>
      </SettingsRow>
      {status.dropped > 0 && <p className="settings-row-note">{status.dropped} {status.dropped === 1 ? 'change was' : 'changes were'} dropped because the dashboard could not be reached.</p>}
      {problem && <p className="settings-row-problem" role="alert">{problem}</p>}
    </SettingsGroup>
    {consent && <WebhookConsentDialog busy={busy} url={trimmedUrl || status.url || ''} onCancel={() => setConsent(false)} onConfirm={() => void turnOn()} />}
  </>
}

function WebhookConsentDialog({ busy, url, onCancel, onConfirm }: { busy: boolean; url: string; onCancel: () => void; onConfirm: () => void }) {
  const entered = useDialogEntered()
  const { ref, close } = useDialogAccessibility(onCancel, () => !busy)
  let host = url
  try { host = new URL(url).host } catch { /* shown as typed */ }
  return <div className={`sheet-backdrop blob-dialog-backdrop ${entered ? 'is-entered' : ''}`}>
    <section ref={ref} className="blob-dialog connect-consent" role="dialog" aria-modal="true" aria-labelledby="webhook-consent-title" tabIndex={-1}>
      <h2 id="webhook-consent-title"><ShieldAlert size={18} aria-hidden="true" />Send task lists to {host || 'this address'}?</h2>
      <p>Each time an employee's task list changes, or a turn starts or ends, Retinue posts it to this address: the employee's name, the conversation and turn ids, the coding agent and model, and each step's text and status. Step text is written by the coding agent and can mention what it is working on. Message text, tool output, file paths and thinking are never sent.</p>
      <div className="blob-dialog-actions">
        <button type="button" className="secondary-button" disabled={busy} onClick={close}>Cancel</button>
        <Button tone="primary" data-dialog-initial-focus="" busy={busy} onClick={onConfirm}>Turn on</Button>
      </div>
    </section>
  </div>
}
