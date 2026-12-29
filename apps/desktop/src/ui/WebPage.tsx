// Settings > Connections > Retinue Web (owner, 28 November 2026; AGENTS.md "Retinue Web"): the main window in a
// browser on this computer. Off until the owner turns it on; a one-time link signs a browser in; every signed-in
// browser is listed here and can be signed out at once. A browser tab cannot manage this page (`web.*` is refused
// there), so in Retinue Web it only says where to go.
import { useCallback, useEffect, useState } from 'react'
import { Globe, LogOut } from 'lucide-react'
import { rpc } from '../tauri'
import { usePlatform } from '../transport/platform'
import { Button, LoadError } from './parts'
import { RowSwitch, SettingsGroup, SettingsRow } from './SettingsParts'
import { LoadingBlock } from './Skeleton'
import { EmptyState } from './EmptyState'
import { openSafeLink } from './openSafeLink'
import './accounts.css'
import './pi.css'

export type WebStatus = { enabled: boolean; port: number; configuredPort: number; url: string | null; folder: string | null; error: string | null }
export type WebSessionRow = { id: string; name: string; createdAt: string; lastSeenAt: string | null }

const messageOf = (reason: unknown, fallback: string) => {
  const text = reason instanceof Error ? reason.message : typeof reason === 'string' ? reason : ''
  return text.replace(/^[a-z_]+: /, '') || fallback
}
const when = (value: string | null) => {
  if (!value) return 'never'
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })
}

export function WebPage() {
  const platform = usePlatform()
  const [status, setStatus] = useState<WebStatus | null>(null)
  const [sessions, setSessions] = useState<WebSessionRow[]>([])
  const [port, setPort] = useState('')
  const [busy, setBusy] = useState(false)
  const [loadFailed, setLoadFailed] = useState<string | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const inBrowser = platform.kind === 'browser'

  const load = useCallback(async () => {
    try {
      const [next, list] = await Promise.all([rpc<WebStatus>('web.status'), rpc<{ sessions: WebSessionRow[] }>('web.sessions.list')])
      setStatus(next)
      setSessions(list.sessions ?? [])
      const shown = next.configuredPort ?? next.port
      setPort(shown ? String(shown) : '')
      setLoadFailed(null)
    } catch (reason) {
      setLoadFailed(messageOf(reason, 'Retinue Web could not be checked.'))
    }
  }, [])
  useEffect(() => { if (!inBrowser) void load() }, [inBrowser, load])

  const act = async (work: () => Promise<unknown>, fallback: string) => {
    setBusy(true); setProblem(null)
    try { await work(); return true } catch (reason) { setProblem(messageOf(reason, fallback)); return false } finally { setBusy(false); void load() }
  }
  const turn = (on: boolean) => act(() => rpc(on ? 'web.enable' : 'web.disable'), on ? 'Retinue Web could not be turned on.' : 'Retinue Web could not be turned off.')
  const savePort = () => act(() => rpc('web.setPort', { port: Number(port) }), 'That port could not be saved.')
  const openInBrowser = () => act(async () => {
    const link = await rpc<{ url: string }>('web.signinLink')
    await openSafeLink(link.url)
  }, 'A sign-in link could not be made.')
  const revoke = (id: string) => act(() => rpc('web.sessions.revoke', { sessionId: id }), 'That browser could not be signed out.')

  if (inBrowser) return <>
    <p className="settings-intro">You are using Retinue Web. Turning it on or off, signing in another browser and signing browsers out happen in the Retinue desktop app, under Settings → Web.</p>
  </>

  const portValid = /^\d{4,5}$/.test(port) && Number(port) >= 1024 && Number(port) <= 65535
  return <>
    <p className="settings-intro">Use Retinue in a browser on this computer, with the same window as the app. It works only on this computer and only while the Retinue app is running.</p>
    {status === null ? loadFailed !== null ? <LoadError title="Retinue Web did not load" detail={loadFailed} onRetry={() => void load()} /> : <LoadingBlock label="Checking Retinue Web…" lines={3} /> : <>
      <SettingsGroup title="Retinue Web" quiet>
        {problem && <p className="settings-row-problem" role="alert">{problem}</p>}
        <SettingsRow settingKey="web.enabled" label="Use Retinue in a browser" hint={status.enabled ? `On at ${status.url ?? `http://127.0.0.1:${status.port}/`}` : 'Off. Nothing listens until you turn it on.'}>
          <RowSwitch label="Retinue Web" checked={status.enabled} disabled={busy} onSave={turn} />
        </SettingsRow>
        {status.error && <p className="settings-row-problem" role="alert">{status.error}</p>}
        <SettingsRow settingKey="web.port" hint={status.enabled ? 'Turn Retinue Web off to change its port.' : 'The address is http://127.0.0.1 and this port.'}>
          <form className="web-port-form" onSubmit={(event) => { event.preventDefault(); if (portValid && Number(port) !== status.configuredPort) void savePort() }}>
            <input className="text-input" inputMode="numeric" aria-label="Retinue Web port" value={port} disabled={busy || status.enabled} onChange={(event) => setPort(event.target.value.replace(/[^0-9]/g, '').slice(0, 5))} />
            {!status.enabled && Number(port) !== status.configuredPort && <Button size="s" type="submit" disabled={busy || !portValid}>Save</Button>}
          </form>
        </SettingsRow>
        <SettingsRow settingKey="web.open" hint="Opens your browser with a sign-in link. Each link works once, for five minutes.">
          <Button size="s" tone="primary" icon={<Globe size={14} aria-hidden="true" />} disabled={busy || !status.enabled} onClick={() => void openInBrowser()}>Open in browser</Button>
        </SettingsRow>
        {!status.folder && status.enabled && <p className="settings-empty">The web app files are not installed with this build, so the browser shows a placeholder page.</p>}
      </SettingsGroup>
      <SettingsGroup title="Signed-in browsers">
        {!sessions.length && <EmptyState icon={Globe}>No browser is signed in.</EmptyState>}
        {sessions.map((session) => <div key={session.id} className="pi-row" data-setting="web.sessions"><div className="pi-row-main">
          <Globe size={14} aria-hidden="true" />
          <span className="account-row-copy"><strong>{session.name || 'Browser'}</strong><small>Signed in {when(session.createdAt)} · last used {when(session.lastSeenAt)}</small></span>
          <Button size="s" icon={<LogOut size={14} aria-hidden="true" />} disabled={busy} onClick={() => void revoke(session.id)}>Sign out</Button>
        </div></div>)}
      </SettingsGroup>
      <p className="settings-page-note">A browser tab never shows a vault value and never starts control of your computer. Dictation, file dialogs and updates stay in the app for now.</p>
    </>}
  </>
}
