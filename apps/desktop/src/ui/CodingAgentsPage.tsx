// Settings > Coding agents (22 December 2026): one list, one row for each agent, where Agents, Accounts and Providers
// used to tell the same story three times. A row says who it is signed in as and how many employees use it, or the one
// thing it needs. Opening it shows its accounts, its models and the rest.
import { useState, type FormEvent } from 'react'
import { ChevronDown, Plus, RefreshCw } from 'lucide-react'
import type { Agent, Runtime } from '../types'
import { labelize } from '../types'
import { rpc } from '../tauri'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentLook } from '../blob/look'
import { AgentAccounts, CustomModels } from './AccountsPage'
import { agentColorHex } from './agentColor'
import { AgentInstallDialog } from './AgentInstall'
import { ConfirmDialog } from './ConfirmDialog'
import { reasonText } from './errorCopy'
import { HarnessUpdatesNotice } from './HarnessUpdatesNotice'
import { runtimeAuthSummary } from './launchChecks'
import { ModelVisibilityCount, ModelVisibilitySettings } from './ModelVisibilitySettings'
import { Button, LoadError, toast } from './parts'
import { providerBrand, ProviderLogo } from './providerBrand'
import { installable, OtherAgents, useProviderList } from './ProvidersPage'
import { discoveryResultText, runtimeProbeDetail, scanTime, type DiscoveryStatus } from './runtimeDiscovery'
import { ScanRecovery } from './ScanRecovery'
import { Select } from './Select'
import { RowCopy, RowSwitch, SettingsGroup, SettingsRow } from './SettingsParts'
import { needsSignIn, SignInHelp } from './SignInHelp'
import { useEntityNoun } from './vocabulary'

/** Always on as providers; one installed copy can still be turned off. */
const MAIN_PROVIDERS = ['claude', 'codex', 'opencode']
export function providerDisplayName(provider: string | undefined) {
  return providerBrand(provider ?? '').name || labelize(provider, 'Coding agent')
}
export type LauncherRow = Record<string, unknown>

export function CodingAgentsPage({ runtimes, agents, scanStatus, disabled, onDisabledChange, modeFor, onRefresh, onOpenAgent, onSaveModels, openRuntime = null, openAll = false, workflows, onWorkflowsChange, launchers, launchersFailed, onLaunchersChanged }: {
  runtimes: Runtime[]
  agents: Agent[]
  scanStatus: DiscoveryStatus
  /** The stored `runtimes.disabled` list: ids of copies and of whole providers. */
  disabled: readonly string[]
  onDisabledChange: (next: string[]) => unknown
  modeFor: (agent: Agent) => string
  onRefresh: () => void | Promise<void>
  onOpenAgent: (agentId: string) => void
  onSaveModels: (value: string) => Promise<unknown>
  openRuntime?: string | null
  /** A link that used to go to Accounts or Providers: what it pointed at is inside the rows. */
  openAll?: boolean
  workflows: boolean
  onWorkflowsChange: (next: boolean) => unknown
  launchers: LauncherRow[]
  launchersFailed: boolean
  onLaunchersChanged: () => Promise<void>
}) {
  const noun = useEntityNoun()
  const nouns = useEntityNoun({ plural: true })
  const Nouns = useEntityNoun({ plural: true, capital: true })
  const [open, setOpen] = useState<Record<string, boolean>>(() => openRuntime ? { [openRuntime]: true } : {})
  const providers = useProviderList()
  const [installing, setInstalling] = useState<{ provider: string; found: boolean } | null>(null)
  const top = agents.filter((agent) => !agent.parentAgentId)
  /** An optional agent switched off with nobody on it has no row of its own copy: it sits with the ones not in use (owner, 22 November 2026). */
  const providerOff = (runtime: Runtime) => !!runtime.provider && !MAIN_PROVIDERS.includes(runtime.provider) && disabled.includes(runtime.provider) && !top.some((agent) => agent.runtimeId === runtime.id)
  const runtimeOff = (runtime: Runtime) => disabled.includes(runtime.id) || (!!runtime.provider && disabled.includes(runtime.provider)) || runtime.status === 'disabled'
  // The provider's id when it is the only copy, so the daemon skips looking for it at startup; else this copy's id.
  const setRuntimeOff = (runtime: Runtime, off: boolean) => {
    const only = runtimes.filter((item) => item.provider === runtime.provider).length <= 1
    const key = only && runtime.provider && !MAIN_PROVIDERS.includes(runtime.provider) ? runtime.provider : runtime.id
    return onDisabledChange(off ? [...new Set([...disabled, key])] : disabled.filter((item) => item !== runtime.id && item !== runtime.provider))
  }
  // Only when it really has a line further down: a list that did not come leaves the row where it is.
  const listed = (runtime: Runtime) => !providers.rows || providers.rows.some((row) => row.provider === runtime.provider)
  const shown = runtimes.filter((runtime) => !(providerOff(runtime) && listed(runtime)))
  const others = (providers.rows ?? []).filter((row) => !shown.some((runtime) => runtime.provider === row.provider))
  const orphans = top.filter((agent) => !runtimes.some((runtime) => runtime.id === agent.runtimeId))

  return <>
    <SettingsGroup title="Coding agents" quiet className="coding-agents" action={<>
      {(scanStatus.scanning || scanStatus.completedAt !== null) && <p className="settings-scan-status" role="status" data-failed={!!scanStatus.failure}>
        {scanStatus.scanning && <span>Scanning…{scanStatus.failure ? ' ' : ''}</span>}
        {scanStatus.failure ? <span>{scanStatus.failure.step}: {scanStatus.failure.message} <time dateTime={new Date(scanStatus.failure.at).toISOString()} title={new Date(scanStatus.failure.at).toLocaleString()}>{scanTime(scanStatus.failure.at)}</time>{scanStatus.retrying ? ' · Retrying automatically' : ''}</span> : !scanStatus.scanning && <span>{discoveryResultText(scanStatus)} · <time dateTime={new Date(scanStatus.completedAt!).toISOString()} title={new Date(scanStatus.completedAt!).toLocaleString()}>{scanTime(scanStatus.completedAt!)}</time></span>}
      </p>}
      <button type="button" className="ghost-button small" onClick={() => void onRefresh()} disabled={scanStatus.scanning} aria-busy={scanStatus.scanning}><RefreshCw size={14} className={scanStatus.scanning ? 'spinning' : ''} aria-hidden="true" />{scanStatus.scanning ? 'Scanning…' : 'Scan again'}</button>
    </>}>
      {runtimes.length === 0 && !scanStatus.scanning && <ScanRecovery runtimes={runtimes} scanning={scanStatus.scanning} error={scanStatus.failure ? scanStatus.failure.message : null} onScan={() => void onRefresh()} />}
      {shown.map((runtime) => {
        const isOpen = open[runtime.id] ?? openAll
        const name = providerDisplayName(runtime.provider)
        const probe = runtimeProbeDetail(runtime)
        const owned = top.filter((agent) => agent.runtimeId === runtime.id)
        const off = runtimeOff(runtime)
        const state = off ? 'Turned off' : runtimeAuthSummary(runtime).label
        return <div className={`runtime-entry${isOpen ? ' open' : ''}${off ? ' is-off' : ''}`} key={runtime.id} data-setting="runtimes">
          <button type="button" className="settings-row runtime-entry-head" aria-expanded={isOpen} onClick={() => setOpen((current) => ({ ...current, [runtime.id]: !isOpen }))}>
            <ProviderLogo provider={runtime.provider} size={24} />
            <span className="settings-row-copy"><strong>{name}</strong><small>{[state, owned.length === 1 ? `1 ${noun}` : `${owned.length} ${nouns}`, runtime.version].filter(Boolean).join(' · ')}</small><ModelVisibilityCount runtime={runtime} />{probe && <small className="runtime-probe-error">{probe.step}: {probe.message}</small>}</span>
            <ChevronDown size={16} className="row-chevron" aria-hidden="true" />
          </button>
          {needsSignIn(runtime) && <div className="runtime-sign-in" data-provider={runtime.provider}><SignInHelp provider={runtime.provider} runtimeId={runtime.id} onChecked={() => void onRefresh()} /></div>}
          {isOpen && <div className="runtime-entry-body">
            <section aria-label={`${name} accounts`}><h4>Accounts</h4><AgentAccounts runtime={runtime} /></section>
            <div data-setting="models.hidden"><ModelVisibilitySettings runtime={runtime} saving={false} onSave={onSaveModels} />{runtime.provider && <CustomModels provider={runtime.provider} />}</div>
            <section aria-label={`${name} advanced`}><h4>Advanced</h4>
              <SettingsRow settingKey="runtimes.disabled" hint={off ? 'Off: Retinue does not check it, count its usage or offer it.' : 'Off hides it, skips it at startup and leaves it out of usage.'}><RowSwitch label={`Use ${name}`} checked={!off} onSave={(on) => setRuntimeOff(runtime, !on)} /></SettingsRow>
              {runtime.provider && installable(runtime.provider) && <SettingsRow label="Version" hint="An update runs without a terminal and shows what it will download first." detail={runtime.version ?? 'Unknown'}><Button size="s" aria-label={`Update ${name}`} onClick={() => setInstalling({ provider: runtime.provider, found: true })}>Update…</Button></SettingsRow>}
              <dl className="settings-facts">
                <div><dt>Status</dt><dd>{labelize(runtime.status, 'Unknown')}</dd></div>
                <div><dt>Protocol</dt><dd>{labelize(runtime.protocolFamily, 'Unknown')}</dd></div>
                <div><dt>Executable</dt><dd className="mono">{runtime.executablePath ?? 'Unknown'}</dd></div>
              </dl>
              {probe && <p className="runtime-recovery-guidance" role="note">{runtime.probeStep === 'Sign-in check' ? <>Check this provider&apos;s CLI sign-in, then choose <strong>Scan again</strong> above. The protocol check passed.</> : <>Update or repair this CLI, then choose <strong>Scan again</strong> above.</>}</p>}
            </section>
            {!!runtime.notices?.length && <section aria-label={`Notes from ${name}`}><h4>Notes from {name}</h4><ul className="runtime-notes">{runtime.notices.map((note) => <li key={`${note.code}:${note.text}`}>{note.text}{note.lastSeenAt && <time dateTime={note.lastSeenAt} title={new Date(note.lastSeenAt).toLocaleString()}>{scanTime(Date.parse(note.lastSeenAt))}</time>}</li>)}</ul></section>}
            <section aria-label={`${Nouns} on ${name}`}><h4>{Nouns}</h4>{owned.length === 0 ? <p className="settings-empty">No {nouns} use this agent yet.</p> : owned.map((agent) => <EmployeeLink key={agent.id} agent={agent} mode={modeFor(agent)} onOpen={() => onOpenAgent(agent.id)} />)}</section>
          </div>}
        </div>
      })}
      <OtherAgents rows={others} failed={providers.failed} load={providers.load} disabled={disabled} onChange={onDisabledChange} onInstall={(row) => setInstalling({ provider: row.provider, found: row.found })} />
      {orphans.length > 0 && <div className="runtime-entry open">
        <div className="settings-row"><RowCopy label={`${Nouns} without a detected agent`} hint="Their command line tool was not found on this device." /></div>
        <div className="runtime-entry-body">{orphans.map((agent) => <EmployeeLink key={agent.id} agent={agent} mode={modeFor(agent)} onOpen={() => onOpenAgent(agent.id)} />)}</div>
      </div>}
    </SettingsGroup>
    {installing && <AgentInstallDialog provider={installing.provider} found={installing.found} onClose={() => setInstalling(null)} onChanged={providers.load} />}
    <HarnessUpdatesNotice runtimes={runtimes} onRefresh={onRefresh} />
    <SettingsGroup title="Claude Code">
      <SettingsRow settingKey="claude.enableWorkflows" hint="New Claude Code sessions ask for workflows, which also makes the Ultracode effort available. Retinue doesn't edit Claude's config."><RowSwitch label="Claude dynamic workflows" checked={workflows} onSave={onWorkflowsChange} /></SettingsRow>
    </SettingsGroup>
    <Launchers rows={launchers} failed={launchersFailed} onChanged={onLaunchersChanged} />
  </>
}

/** An agent started from a fixed program with fixed arguments. */
function Launchers({ rows, failed, onChanged }: { rows: LauncherRow[]; failed: boolean; onChanged: () => Promise<void> }) {
  const [adding, setAdding] = useState(false)
  const [removing, setRemoving] = useState<{ id: string; name: string } | null>(null)
  const [draft, setDraft] = useState({ name: '', provider: 'codex', protocol: 'codex_app_server', path: '', args: '[]' })
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const save = async (event: FormEvent) => {
    event.preventDefault()
    let args: unknown
    try { args = JSON.parse(draft.args) } catch { args = null }
    if (!Array.isArray(args) || !args.every((arg) => typeof arg === 'string')) { setProblem('Fixed arguments must be a valid JSON array of strings.'); return }
    setBusy(true); setProblem(null)
    try {
      await rpc('runtime.profile.save', { profile: { name: draft.name, provider: draft.provider, protocolFamily: draft.protocol, executablePath: draft.path, args, workingDirectoryPolicy: 'per_session' } })
      setDraft((current) => ({ ...current, name: '', path: '', args: '[]' })); setAdding(false)
      toast('Launcher saved')
      await onChanged()
    } catch (reason) { setProblem(reasonText(reason, 'The launcher could not be saved.')) } finally { setBusy(false) }
  }
  return <SettingsGroup title="Custom launchers">
    {failed && <LoadError title="Custom launchers did not load" detail="Your launchers are safe. Retinue could not read them just now." onRetry={() => void onChanged()} />}
    {rows.map((profile, index) => <div className="settings-row" key={String(profile.id ?? index)}>
      <span className="settings-row-copy"><strong>{String(profile.name ?? profile.provider ?? 'Launcher')}</strong><small className="mono">{String(profile.executablePath ?? 'Executable unavailable')}</small></span>
      {typeof profile.id === 'string' && <button type="button" className="ghost-button small" onClick={() => setRemoving({ id: profile.id as string, name: String(profile.name ?? 'this launcher') })}>Remove</button>}
    </div>)}
    {!adding && !failed && <div className="settings-row" data-setting="launchers">
      <RowCopy label={rows.length === 0 ? 'No custom launchers' : 'Add another launcher'} hint="Run an agent from a specific executable with fixed arguments." />
      <button type="button" className="secondary-button small" onClick={() => setAdding(true)}><Plus size={14} aria-hidden="true" />Add launcher</button>
    </div>}
    {adding && <form className="settings-form" data-setting="launchers" onSubmit={(event) => void save(event)}>
      <label className="settings-field"><span>Name</span><input className="text-input" aria-label="Profile name" value={draft.name} onChange={(event) => setDraft({ ...draft, name: event.target.value })} required /></label>
      <div className="settings-field-pair">
        <div className="settings-field"><span>Agent</span><Select ariaLabel="Profile provider" variant="field" align="left" value={draft.provider} onChange={(provider) => setDraft({ ...draft, provider, protocol: provider === 'claude' ? 'claude_stream' : provider === 'opencode' ? 'acp' : 'codex_app_server' })} options={['claude', 'codex', 'opencode'].map((provider) => ({ value: provider, label: providerBrand(provider).name, provider }))} /></div>
        <div className="settings-field"><span>Protocol</span><Select ariaLabel="Profile protocol" variant="field" align="left" value={draft.protocol} onChange={(protocol) => setDraft({ ...draft, protocol })} options={[{ value: 'claude_stream', label: 'Claude stream' }, { value: 'codex_app_server', label: 'Codex app-server' }, { value: 'acp', label: 'ACP' }]} /></div>
      </div>
      <label className="settings-field"><span>Executable path</span><input className="text-input mono" aria-label="Profile executable" value={draft.path} onChange={(event) => setDraft({ ...draft, path: event.target.value })} required /></label>
      <label className="settings-field"><span>Fixed arguments <small>JSON array</small></span><input className="text-input mono" aria-label="Profile arguments" value={draft.args} onChange={(event) => setDraft({ ...draft, args: event.target.value })} spellCheck={false} /></label>
      {problem && <p className="settings-row-problem" role="alert">{problem}</p>}
      <div className="settings-form-actions"><button type="button" className="ghost-button small" onClick={() => setAdding(false)}>Cancel</button><button className="primary-button small" disabled={busy}>Save launcher</button></div>
    </form>}
    {removing && <ConfirmDialog title={`Remove ${removing.name}?`} body="This removes the custom launcher profile from Retinue. It does not uninstall the coding agent." confirmLabel="Remove" cancelLabel="Keep launcher" holdToConfirm successTitle="Launcher removed" successBody="The custom launcher profile was removed from Retinue." onConfirm={async () => { await rpc('runtime.profile.delete', { profileId: removing.id }); await onChanged() }} onComplete={() => setRemoving(null)} onCancel={() => setRemoving(null)} />}
  </SettingsGroup>
}

function EmployeeLink({ agent, mode, onOpen }: { agent: Agent; mode: string; onOpen: () => void }) {
  return <div className="blob-link">
    {/* The employee's own picture, not a colour dot (owner, 29 November 2026). */}
    <BlobCanvas decorative color={agentColorHex(agent.color)} size={28} mini mood="idle" look={agentLook(agent)} label={agent.name} />
    <span className="settings-row-copy"><strong>{agent.name}</strong><small>{approvalLabel(mode)}</small></span>
    <button type="button" className="ghost-button small" aria-label={`Open ${agent.name}`} onClick={onOpen}>Open</button>
  </div>
}

function approvalLabel(mode: string) {
  if (mode === 'bypass') return 'Bypass approvals'
  if (mode === 'auto') return 'Auto-approve'
  if (mode === 'accept_edits') return 'Auto-accept edits'
  return 'Ask before acting'
}
