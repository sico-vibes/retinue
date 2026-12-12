// 12 December 2026: opt-in, content-free telemetry. The queue is local; this
// page shows exactly what would be sent, lets the owner turn it on or off and
// clear it, and can reset the random install id. Nothing here leaves the
// machine until the owner turns the switch on.
import { useEffect, useState } from 'react'
import { rpc } from '../tauri'
import { ConfirmDialog } from './ConfirmDialog'
import { SettingsGroup, SettingsRow } from './SettingsParts'

export type TelemetryStatus = {
  enabled: boolean
  configured: boolean
  endpoint: string
  installId: string | null
  queued: number
  oldestAt: string | null
  lastAttemptAt: string | null
  backoffUntil: string | null
  lastError: string | null
  batch: { maxEvents: number; maxBytes: number }
  queueLimit: number
}

export type TelemetryEvent = {
  name: string
  outcome: 'ok' | 'error' | 'refused' | 'timeout'
  durationMs: number
  provider: string | null
  errorClass: string | null
  at: string
}

export type TelemetryEvents = { events: TelemetryEvent[]; count: number; bytes: number; total: number; maxEvents: number; maxBytes: number }

const text = (value: unknown) => typeof value === 'string' && value ? value : null
const number = (value: unknown) => typeof value === 'number' && Number.isFinite(value) ? value : 0

export function normalizeTelemetryStatus(raw: unknown): TelemetryStatus | null {
  if (!raw || typeof raw !== 'object') return null
  const item = raw as Record<string, unknown>
  if (typeof item.enabled !== 'boolean') return null
  const batch = item.batch && typeof item.batch === 'object' ? item.batch as Record<string, unknown> : {}
  return {
    enabled: item.enabled,
    configured: item.configured === true,
    endpoint: text(item.endpoint) ?? '',
    installId: text(item.installId),
    queued: number(item.queued),
    oldestAt: text(item.oldestAt),
    lastAttemptAt: text(item.lastAttemptAt),
    backoffUntil: text(item.backoffUntil),
    lastError: text(item.lastError),
    batch: { maxEvents: number(batch.maxEvents) || 200, maxBytes: number(batch.maxBytes) || 65536 },
    queueLimit: number(item.queueLimit) || 2000,
  }
}

export function normalizeTelemetryEvents(raw: unknown): TelemetryEvents {
  const empty = { events: [], count: 0, bytes: 0, total: 0, maxEvents: 200, maxBytes: 65536 }
  if (!raw || typeof raw !== 'object') return empty
  const item = raw as Record<string, unknown>
  const rows = Array.isArray(item.events) ? item.events : []
  const events: TelemetryEvent[] = rows.flatMap((value): TelemetryEvent[] => {
    if (!value || typeof value !== 'object') return []
    const event = value as Record<string, unknown>
    const outcome = event.outcome
    if (typeof event.name !== 'string' || !['ok', 'error', 'refused', 'timeout'].includes(String(outcome))) return []
    return [{ name: event.name, outcome: outcome as TelemetryEvent['outcome'], durationMs: number(event.durationMs), provider: text(event.provider), errorClass: text(event.errorClass), at: text(event.at) ?? '' }]
  })
  return { events, count: events.length, bytes: number(item.bytes), total: number(item.total) || events.length, maxEvents: number(item.maxEvents) || 200, maxBytes: number(item.maxBytes) || 65536 }
}

const millis = (ms: number) => ms >= 1000 ? `${(ms / 1000).toFixed(ms >= 10_000 ? 0 : 1)} s` : `${Math.round(ms)} ms`
const when = (at: string | null) => at ? new Date(at).toLocaleString() : 'never'

/** Settings › Privacy & security › Telemetry. */
export function TelemetryPage({ connected }: { connected: boolean }) {
  const [status, setStatus] = useState<TelemetryStatus | null>(null)
  const [events, setEvents] = useState<TelemetryEvents>({ events: [], count: 0, bytes: 0, total: 0, maxEvents: 200, maxBytes: 65536 })
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [confirmOn, setConfirmOn] = useState(false)
  const refresh = async () => {
    const [rawStatus, rawEvents] = await Promise.all([rpc<unknown>('telemetry.status', {}), rpc<unknown>('telemetry.events', {})])
    setStatus(normalizeTelemetryStatus(rawStatus))
    setEvents(normalizeTelemetryEvents(rawEvents))
  }
  useEffect(() => {
    if (!connected) { setStatus(null); return }
    let active = true
    refresh().catch(() => { if (active) setProblem('The telemetry settings could not be read.') })
    return () => { active = false }
  }, [connected])
  const run = async (method: string, params: Record<string, unknown>, done: string) => {
    setBusy(true); setProblem(null); setNotice(null)
    try {
      await rpc(method, params)
      await refresh()
      setNotice(done)
    } catch (reason) {
      setProblem(reason instanceof Error && reason.message ? reason.message : 'That could not be changed.')
    } finally {
      setBusy(false)
    }
  }
  const on = !!status?.enabled
  const canSwitch = connected && !!status?.configured && !busy
  return <>
    <p className="settings-intro">Experimental. Telemetry exists only to help debug and troubleshoot Retinue during development. It is off unless you turn it on, it never sends message text, prompts, file paths or names, and it will be removed before the official release.</p>
    <SettingsGroup title="Usage data">
      <SettingsRow label="Send anonymous usage data" hint="Tool and method names, outcomes, error codes and timings. Never prompts, files, paths, project or bot names, or credentials.">
        <button type="button" className={`toggle ${on ? 'on' : ''}`} role="switch" aria-label="Send anonymous usage data" aria-checked={on} disabled={!canSwitch || !status} onClick={() => on ? void run('telemetry.setEnabled', { enabled: false }, 'Telemetry is off. The queue is empty.') : setConfirmOn(true)}><i /></button>
      </SettingsRow>
      {status && !status.configured && <SettingsRow label="This build cannot send" detail="It was not built with a telemetry key. Install a build made with the key, then turn this on." />}
      {status && <SettingsRow label="Install id" detail={status.installId ?? 'Not made yet'} hint="A random id with no account behind it. Resetting makes a new one; queued events go under the new id.">
        <button type="button" className="secondary-button small" disabled={busy} onClick={() => void run('telemetry.resetInstallId', {}, 'A new install id was made.')}>Reset install id</button>
      </SettingsRow>}
      {status && <SettingsRow label="Queue" detail={`${status.queued} event${status.queued === 1 ? '' : 's'} waiting, at most ${status.queueLimit}. A batch carries at most ${status.batch.maxEvents} events and ${Math.round(status.batch.maxBytes / 1024)} KB.`} hint={status.backoffUntil ? `Waiting until ${when(status.backoffUntil)}${status.lastError ? ` after ${status.lastError}` : ''}.` : `Last attempt: ${when(status.lastAttemptAt)}.`} />}
      <SettingsRow stacked label="Exactly what would be sent">
        {events.events.length === 0
          ? <p className="settings-row-note">{on ? 'Nothing is waiting to be sent.' : 'Telemetry is off, so nothing is waiting.'}</p>
          : <>
              <table className="mcp-usage-table">
                <thead><tr><th>Event</th><th>Outcome</th><th>Duration</th><th>Agent</th><th>Error</th><th>At</th></tr></thead>
                <tbody>{events.events.map((event, index) => <tr key={`${event.at}-${event.name}-${index}`}>
                  <td>{event.name}</td><td>{event.outcome}</td><td>{millis(event.durationMs)}</td><td>{event.provider ?? '-'}</td><td>{event.errorClass ?? '-'}</td><td>{when(event.at)}</td>
                </tr>)}</tbody>
              </table>
              <p className="settings-row-note">Showing the oldest {events.count} of {events.total} waiting; {events.bytes} bytes. The batch cap is {events.maxEvents} events and {Math.round(events.maxBytes / 1024)} KB.</p>
            </>}
      </SettingsRow>
      <SettingsRow label="Clear the queue" hint="Removes every waiting event. Turning the switch off also clears it.">
        <button type="button" className="secondary-button small" disabled={busy || events.total === 0} onClick={() => void run('telemetry.clear', {}, 'The telemetry queue is empty.')}>Clear</button>
      </SettingsRow>
    </SettingsGroup>
    <p className="settings-row-note">Sent to {status?.endpoint ?? 'the endpoint'}. Nothing else leaves this computer; the diagnostics bundle keeps the local log and never the install id.</p>
    {notice && <p className="backup-done settings-row-note" role="status">{notice}</p>}
    {problem && <p className="memory-problem settings-row-note" role="alert">{problem}</p>}
    {confirmOn && <ConfirmDialog
      title="Send anonymous usage data?"
      body="Retinue will send counts and codes to the endpoint on this page: event names, outcomes, durations, error codes and which coding agent was involved. It never sends prompts, replies, tool output, file paths, project or bot names, account names, tokens or environment values. You can see every waiting event and clear the queue here, and turning the switch off stops it and clears the queue."
      confirmLabel="Turn on telemetry"
      cancelLabel="Keep it off"
      onConfirm={() => { setConfirmOn(false); void run('telemetry.setEnabled', { enabled: true, confirm: true }, 'Telemetry is on.') }}
      onCancel={() => setConfirmOn(false)}
    />}
  </>
}
