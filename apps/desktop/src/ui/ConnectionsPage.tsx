// Wave 14: the Retinue MCP. A Claude Code session (or another MCP client) started outside Retinue can see
// and drive the bots through `retinue-mcp.exe mcp-server`. The daemon owns the key and the endpoint file; this
// page only turns it on, picks the level, connects the coding agents on this computer (`ExternalClients`) and
// shows the command for any other MCP app. The key never reaches the UI.
import { useEffect, useState } from 'react'
import { Check, Copy, Crown, Eye, MessageSquare, ShieldAlert, Wrench } from 'lucide-react'
import { listenForDaemonEvents, rpc } from '../tauri'
import { useDialogAccessibility, useDialogEntered } from './dialogFocus'
import { SettingsGroup, SettingsRow } from './SettingsParts'
import { clientLabel } from './messageOrigin'
import { ExternalClients } from './ExternalClients'
import { ExternalWebhook } from './ExternalWebhook'
import './blobPage.css'

/** The level the radio choices offer; `owner` (13 December 2026) has its own switch and confirmation. */
export type BaseTier = 'viewer' | 'chat' | 'operator'
export type ExternalTier = BaseTier | 'owner'
export type ExternalStatus = {
  enabled: boolean
  tier: ExternalTier
  endpointPath: string | null
  bridgePath: string | null
  command: string | null
  lastCallAt: string | null
  lastClient: string | null
  /** Whether update_bot and create_bot may set a bot to Full access (owner's switch, off by default). */
  allowFullAccess: boolean
  /** The owner level (13 December 2026): agents may reach every app action but the excluded ones. */
  ownerLevel: boolean
}

/** The owner's opt-out from the deletion card; only applies to a conversation on Full access. */
export const ALLOW_DELETION_SETTING = 'mcp.allowDeletionWithoutAsking'

const TIERS: Array<{ value: BaseTier; name: string; sentence: string; Icon: typeof Eye }> = [
  { value: 'viewer', name: 'View', sentence: 'Sees your employees, projects, conversations and how long turns take. Changes nothing.', Icon: Eye },
  { value: 'chat', name: 'Chat', sentence: 'Also messages, steers and stops employees, and starts conversations.', Icon: MessageSquare },
  { value: 'operator', name: 'Operator', sentence: 'Also creates and edits employees, answers approvals and starts work in a new git worktree.', Icon: Wrench },
]

export type UsageTool = { tool: string; calls: number; errors: number; failureRate: number; avgMs: number; maxMs: number }
export type ExternalUsage = { localOnly: true; days: number; calls: number; failures: number; failureRate: number; tools: UsageTool[]; slowest: UsageTool[]; lastAt: string | null }

const text = (value: unknown) => typeof value === 'string' && value ? value : null

/** Accepts only a well-formed, local-only summary from the daemon. */
export function normalizeExternalUsage(raw: unknown): ExternalUsage | null {
  if (!raw || typeof raw !== 'object') return null
  const item = raw as Record<string, unknown>
  if (item.localOnly !== true || typeof item.calls !== 'number' || !Array.isArray(item.tools)) return null
  const row = (value: unknown): UsageTool | null => {
    if (!value || typeof value !== 'object') return null
    const tool = value as Record<string, unknown>
    if (typeof tool.tool !== 'string' || typeof tool.calls !== 'number') return null
    return { tool: tool.tool, calls: tool.calls, errors: Number(tool.errors ?? 0), failureRate: Number(tool.failureRate ?? 0), avgMs: Number(tool.avgMs ?? 0), maxMs: Number(tool.maxMs ?? 0) }
  }
  const tools = item.tools.map(row).filter((value): value is UsageTool => value !== null)
  const slowest = Array.isArray(item.slowest) ? item.slowest.map(row).filter((value): value is UsageTool => value !== null) : []
  return { localOnly: true, days: Number(item.days ?? 30), calls: item.calls, failures: Number(item.failures ?? 0), failureRate: Number(item.failureRate ?? 0), tools, slowest, lastAt: text(item.lastAt) }
}

const percent = (rate: number) => `${Math.round(rate * 100)}%`
const millis = (ms: number) => ms >= 1000 ? `${(ms / 1000).toFixed(ms >= 10_000 ? 0 : 1)} s` : `${Math.round(ms)} ms`

/** Accepts only a well-formed status from the daemon. */
export function normalizeExternalStatus(raw: unknown): ExternalStatus | null {
  if (!raw || typeof raw !== 'object') return null
  const item = raw as Record<string, unknown>
  if (typeof item.enabled !== 'boolean') return null
  const owner = item.tier === 'owner' || item.ownerLevel === true
  const tier: ExternalTier = owner ? 'owner' : TIERS.some((choice) => choice.value === item.tier) ? item.tier as BaseTier : 'chat'
  return { enabled: item.enabled, tier, endpointPath: text(item.endpointPath), bridgePath: text(item.bridgePath), command: text(item.command), lastCallAt: text(item.lastCallAt), lastClient: text(item.lastClient), allowFullAccess: item.enabled && item.allowFullAccess === true, ownerLevel: item.enabled && owner }
}

/** "just now", "5 min ago", "3 h ago", or the date. */
export function usedAgo(at: string | null, now = Date.now()): string | null {
  if (!at) return null
  const time = new Date(at).getTime()
  if (Number.isNaN(time)) return null
  const minutes = Math.floor((now - time) / 60_000)
  if (minutes < 1) return 'just now'
  if (minutes < 60) return `${minutes} min ago`
  if (minutes < 24 * 60) return `${Math.floor(minutes / 60)} h ago`
  return new Date(time).toLocaleDateString()
}

function TierChoices({ value, disabled, onPick }: { value: BaseTier; disabled?: boolean; onPick: (tier: BaseTier) => void }) {
  return <div className="approval-choices" role="radiogroup" aria-label="What outside sessions may do">
    {TIERS.map((choice) => <button
      key={choice.value}
      type="button"
      role="radio"
      aria-checked={value === choice.value}
      disabled={disabled}
      className={`approval-choice${value === choice.value ? ' on' : ''}${choice.value === 'operator' ? ' warning' : ''}`}
      onClick={() => onPick(choice.value)}
    >
      <span className="approval-choice-icon" aria-hidden="true"><choice.Icon size={16} /></span>
      <span className="approval-choice-copy">
        <span className="approval-choice-name">{choice.name}</span>
        <span className="approval-choice-sentence">{choice.sentence}</span>
      </span>
    </button>)}
  </div>
}

/** Settings › Connections: the Retinue MCP switch, its level and the connect command. */
export function ConnectionsPage({ connected }: { connected: boolean }) {
  const [status, setStatus] = useState<ExternalStatus | null>(null)
  const [consent, setConsent] = useState<BaseTier | null>(null)
  const [fullConsent, setFullConsent] = useState(false)
  const [ownerConsent, setOwnerConsent] = useState(false)
  const [deleteWithoutAsking, setDeleteWithoutAsking] = useState(false)
  const [busy, setBusy] = useState(false)
  const [notice, setNotice] = useState<string | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const [copied, setCopied] = useState(false)
  const [usage, setUsage] = useState<ExternalUsage | null>(null)
  const [, setTick] = useState(0)
  useEffect(() => {
    if (!connected) return
    let active = true
    let off: (() => void) | null = null
    rpc<unknown>('external.status', {}).then((next) => { if (active) setStatus(normalizeExternalStatus(next)) }).catch(() => { if (active) setProblem('The connection settings could not be read.') })
    void listenForDaemonEvents((event) => {
      if (event.type !== 'external.changed') return
      const next = normalizeExternalStatus(event.payload)
      if (next) setStatus(next)
    }).then((unlisten) => { if (active) off = unlisten; else unlisten() })
    // Keeps "Last used" fresh while the page is open.
    const timer = window.setInterval(() => setTick((tick) => tick + 1), 30_000)
    return () => { active = false; off?.(); window.clearInterval(timer) }
  }, [connected])
  // The deletion opt-out is an ordinary setting the window writes; agents are refused it.
  useEffect(() => {
    if (!connected) return
    let active = true
    rpc<Record<string, unknown>>('settings.get').then((settings) => { if (active) setDeleteWithoutAsking(settings?.[ALLOW_DELETION_SETTING] === true) }).catch(() => undefined)
    return () => { active = false }
  }, [connected])
  // The usage summary is read locally and refreshed when the MCP is used. It
  // stays visible after the switch is turned off: past calls are still history.
  useEffect(() => {
    if (!connected) { setUsage(null); return }
    let active = true
    rpc<unknown>('external.usage', { days: 30 })
      .then((raw) => { if (active) setUsage(normalizeExternalUsage(raw)) })
      // A summary that cannot be read is not an error the page needs to shout
      // about; the MCP itself still works and the other rows are the answer.
      .catch(() => { if (active) setUsage(null) })
    return () => { active = false }
  }, [connected, status?.lastCallAt])
  const run = async (method: string, params: Record<string, unknown>, done?: string) => {
    setProblem(null); setNotice(null); setBusy(true)
    try {
      // The write methods answer with the status, either bare or as `{ status }`.
      const result = await rpc<unknown>(method, params)
      const next = normalizeExternalStatus((result as { status?: unknown } | null)?.status ?? result)
      if (next) setStatus(next)
      if (done) setNotice(done)
      return true
    } catch (reason) {
      setProblem(reason instanceof Error && reason.message ? reason.message : 'That could not be changed.')
      return false
    } finally { setBusy(false) }
  }
  const grantOwner = async () => { if (await run('external.setTier', { tier: 'owner', confirm: true }, 'Outside sessions now have the owner level.')) setOwnerConsent(false) }
  const setDeletion = async (value: boolean) => {
    setProblem(null); setNotice(null); setBusy(true)
    try {
      await rpc('settings.set', { key: ALLOW_DELETION_SETTING, value })
      setDeleteWithoutAsking(value)
      setNotice(value ? 'Agents on Full access can now delete for good without asking.' : 'Permanent deletions ask you again.')
    } catch (reason) {
      setProblem(reason instanceof Error && reason.message ? reason.message : 'That could not be changed.')
    } finally { setBusy(false) }
  }
  const enable = async (tier: BaseTier) => { if (await run('external.enable', { tier, confirm: true })) setConsent(null) }
  const allowFull = async () => { if (await run('external.setFullAccess', { allow: true, confirm: true }, 'Outside sessions can now give employees Full access.')) setFullConsent(false) }
  const copy = async () => {
    if (!status?.command) return
    try { await navigator.clipboard.writeText(status.command); setCopied(true); window.setTimeout(() => setCopied(false), 1600) } catch { setProblem('The command could not be copied. Select it and copy it yourself.') }
  }
  const on = !!status?.enabled
  const ago = usedAgo(status?.lastCallAt ?? null)
  return <>
    <p className="settings-intro">Let your coding agents, such as Claude Code and Codex, work with your employees. They use Retinue's own key, never your sign-ins.</p>
    <SettingsGroup title="Access">
      <SettingsRow label="Let outside sessions use Retinue" hint="Sessions you connect can do what the level below allows. Turning this off cuts them off at once.">
        <button type="button" className={`toggle ${on ? 'on' : ''}`} role="switch" aria-label="Let outside sessions use Retinue" aria-checked={on} disabled={!connected || busy || !status} onClick={() => on ? void run('external.disable', {}, 'Off. Connected sessions can no longer reach Retinue.') : setConsent(status && status.tier !== 'owner' ? status.tier : 'chat')}><i /></button>
      </SettingsRow>
      {on && status && <>
        <SettingsRow stacked label="What they may do">
          {/* The owner level includes Operator, so Operator reads as chosen; picking a lower level lowers it. */}
          <TierChoices value={status.tier === 'owner' ? 'operator' : status.tier} disabled={busy} onPick={(tier) => { if (tier !== status.tier) void run('external.setTier', { tier }) }} />
        </SettingsRow>
        {/* 13 December 2026: the owner level, everything the window can do but the excluded actions. */}
        {(status.tier === 'operator' || status.tier === 'owner') && <SettingsRow label="Let them run the whole app" hint="The owner level: settings, installs, chat apps, Remote and backups too. Your vault, control of your computer, secret values and their own access stay out of reach.">
          <button type="button" className={`toggle ${status.ownerLevel ? 'on' : ''}`} role="switch" aria-label="Give outside sessions the owner level" aria-checked={status.ownerLevel} disabled={busy} onClick={() => status.ownerLevel ? void run('external.setTier', { tier: 'operator' }, 'Outside sessions are back to Operator.') : setOwnerConsent(true)}><i /></button>
        </SettingsRow>}
        {status.ownerLevel && <SettingsRow label="Allow permanent deletion without asking" hint="Off: deleting a conversation, project or employee for good always asks you on a card. On: an agent in a conversation on Full access deletes without the card.">
          <button type="button" className={`toggle ${deleteWithoutAsking ? 'on' : ''}`} role="switch" aria-label="Allow permanent deletion without asking" aria-checked={deleteWithoutAsking} disabled={busy} onClick={() => void setDeletion(!deleteWithoutAsking)}><i /></button>
        </SettingsRow>}
        {/* 30 October 2026: an Operator session may edit bots; giving one Full access stays behind this switch. */}
        {(status.tier === 'operator' || status.tier === 'owner') && <SettingsRow label="Let them give employees Full access" hint="An employee on Full access runs commands and edits files without asking you. Turning the MCP off turns this off too.">
          <button type="button" className={`toggle ${status.allowFullAccess ? 'on' : ''}`} role="switch" aria-label="Let outside sessions give employees Full access" aria-checked={status.allowFullAccess} disabled={busy} onClick={() => status.allowFullAccess ? void run('external.setFullAccess', { allow: false }, 'Outside sessions can no longer give employees Full access.') : setFullConsent(true)}><i /></button>
        </SettingsRow>}
        <SettingsRow label="Last used" detail={ago ? `${ago}, by ${clientLabel(status.lastClient)}` : 'Not used yet'} />
        <SettingsRow label="Reset access" hint="Makes a new key. A connected session picks it up on its next call; anything holding the old key stops working.">
          <button type="button" className="secondary-button small" disabled={busy} onClick={() => void run('external.rotate', {}, 'Access reset. The old key no longer works.')}>Reset access</button>
        </SettingsRow>
      </>}
    </SettingsGroup>
    {status && <ExternalClients enabled={on} onNotice={setNotice} onProblem={setProblem} />}
    {usage && <SettingsGroup title="Usage on this computer">
      <SettingsRow label={`${usage.calls} calls in the last ${usage.days} days`} detail={`${usage.failures} failed (${percent(usage.failureRate)})${usage.lastAt ? ` · last ${usedAgo(usage.lastAt)}` : ''}`} />
      <SettingsRow stacked label="Slowest tools">
        {usage.slowest.length === 0
          ? <p className="settings-row-note">No calls recorded yet.</p>
          : <table className="mcp-usage-table">
              <thead><tr><th>Tool</th><th>Calls</th><th>Failed</th><th>Failure rate</th><th>Average</th><th>Slowest</th></tr></thead>
              <tbody>{usage.slowest.map((row) => <tr key={row.tool}>
                <td>{row.tool}</td><td>{row.calls}</td><td>{row.errors}</td><td>{percent(row.failureRate)}</td><td>{millis(row.avgMs)}</td><td>{millis(row.maxMs)}</td>
              </tr>)}</tbody>
            </table>}
      </SettingsRow>
      <p className="settings-row-note">Recorded in Retinue's own database on this computer: tool names, outcomes, durations and conversation ids only. This summary is never uploaded.</p>
    </SettingsGroup>}
    {on && status && <SettingsGroup title="Other apps">
      <SettingsRow stacked label="Connect another app" detail={status.command ? 'For an MCP app not listed above, run this once in a terminal, or put the same program and arguments in that app’s MCP settings.' : 'The connection program is still being prepared. Check again in a moment.'}>
        {status.command && <div className="connect-command">
          <code>{status.command}</code>
          <button type="button" className="icon-button tiny connect-command-copy" onClick={() => void copy()} aria-label={copied ? 'Copied' : 'Copy the connect command'} title={copied ? 'Copied' : 'Copy'}>{copied ? <Check size={13} /> : <Copy size={13} />}</button>
        </div>}
      </SettingsRow>
    </SettingsGroup>}
    {/* Issue #15: task lists pushed to a dashboard the owner runs. */}
    <ExternalWebhook connected={connected} />
    {notice && <p className="backup-done settings-row-note" role="status">{notice}</p>}
    {problem && <p className="memory-problem settings-row-note" role="alert">{problem}</p>}
    {consent && <ConnectConsentDialog tier={consent} busy={busy} onPick={setConsent} onCancel={() => setConsent(null)} onConfirm={() => void enable(consent)} />}
    {ownerConsent && <OwnerLevelConsentDialog busy={busy} onCancel={() => setOwnerConsent(false)} onConfirm={() => void grantOwner()} />}
    {fullConsent && <FullAccessConsentDialog busy={busy} onCancel={() => setFullConsent(false)} onConfirm={() => void allowFull()} />}
  </>
}

function FullAccessConsentDialog({ busy, onCancel, onConfirm }: { busy: boolean; onCancel: () => void; onConfirm: () => void }) {
  const entered = useDialogEntered()
  const { ref, close } = useDialogAccessibility(onCancel, () => !busy)
  return <div className={`sheet-backdrop blob-dialog-backdrop ${entered ? 'is-entered' : ''}`}>
    <section ref={ref} className="blob-dialog connect-consent full-access-consent" role="dialog" aria-modal="true" aria-labelledby="full-access-consent-title" tabIndex={-1}>
      <h2 id="full-access-consent-title"><ShieldAlert size={18} aria-hidden="true" />Let outside sessions give employees Full access?</h2>
      <p>A connected session such as Claude Code could then switch any unlocked employee to Full access, and that employee would run commands and edit files without asking you. Lock an employee to keep its settings as they are. Turning the MCP off turns this off too.</p>
      <div className="blob-dialog-actions">
        <button type="button" className="secondary-button" data-dialog-initial-focus="" disabled={busy} onClick={close}>Cancel</button>
        <button type="button" className="secondary-button danger-button" disabled={busy} onClick={onConfirm}>{busy ? 'Allowing…' : 'Allow Full access'}</button>
      </div>
    </section>
  </div>
}

function OwnerLevelConsentDialog({ busy, onCancel, onConfirm }: { busy: boolean; onCancel: () => void; onConfirm: () => void }) {
  const entered = useDialogEntered()
  const { ref, close } = useDialogAccessibility(onCancel, () => !busy)
  return <div className={`sheet-backdrop blob-dialog-backdrop ${entered ? 'is-entered' : ''}`}>
    <section ref={ref} className="blob-dialog connect-consent owner-level-consent" role="dialog" aria-modal="true" aria-labelledby="owner-level-consent-title" tabIndex={-1}>
      <h2 id="owner-level-consent-title"><Crown size={18} aria-hidden="true" />Give outside sessions the owner level?</h2>
      <p>A connected session, and the CEO or an employee using the Retinue MCP, could then do almost anything you can do in this window: change settings, install and update coding agents, connect chat apps, turn on Remote, and manage backups. Every call is listed under Usage.</p>
      <p>These stay yours: the vault and its values, control of your computer, secret values, and the agents' own access. Deleting anything for good still asks you on a card unless you turn that off.</p>
      <p>An agent can be misled by a web page or a file it reads. Give this level only to sessions you trust.</p>
      <div className="blob-dialog-actions">
        <button type="button" className="secondary-button" data-dialog-initial-focus="" disabled={busy} onClick={close}>Cancel</button>
        <button type="button" className="secondary-button danger-button" disabled={busy} onClick={onConfirm}>{busy ? 'Giving…' : 'Give the owner level'}</button>
      </div>
    </section>
  </div>
}

function ConnectConsentDialog({ tier, busy, onPick, onCancel, onConfirm }: { tier: BaseTier; busy: boolean; onPick: (tier: BaseTier) => void; onCancel: () => void; onConfirm: () => void }) {
  const entered = useDialogEntered()
  const { ref, close } = useDialogAccessibility(onCancel, () => !busy)
  return <div className={`sheet-backdrop blob-dialog-backdrop ${entered ? 'is-entered' : ''}`}>
    <section ref={ref} className="blob-dialog connect-consent" role="dialog" aria-modal="true" aria-labelledby="connect-consent-title" tabIndex={-1}>
      <h2 id="connect-consent-title">Let outside sessions use Retinue?</h2>
      <p>Any MCP client you connect on this computer, such as Claude Code, can use your employees at the level you pick. Messages it sends show who sent them. It never gets your coding agents’ sign-ins or Retinue’ own key, and it cannot reach Retinue from another device.</p>
      <TierChoices value={tier} disabled={busy} onPick={onPick} />
      <div className="blob-dialog-actions">
        <button type="button" className="secondary-button" disabled={busy} onClick={close}>Cancel</button>
        <button type="button" className="primary-button" data-dialog-initial-focus="" disabled={busy} onClick={onConfirm}>{busy ? 'Turning on…' : 'Turn on'}</button>
      </div>
    </section>
  </div>
}
