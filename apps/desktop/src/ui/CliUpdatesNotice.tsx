// One update control in the top-right header (owner, 12 December 2026, after
// Antigravity's "Restart to Update" pill and T3 Code's update control). It mirrors
// T3's one control with a status and a popover (apps/web/src/components/sidebar/
// SidebarUpdatePill.tsx) and VS Code's single title-bar update indicator whose
// restart asks first (microsoft/vscode PR #318825). A single pill shows the app's
// tile, the coding agents' logos, a count and the state (Update, Updating, Update
// failed, Updated). It opens one popover holding the app update (Restart to
// update) and each agent ("Codex 0.130.0 → 0.133.1"), per-row Update, Update all,
// live progress, blocked reasons in the daemon's own words, and Settings. The
// daemon owns the agent check and installs (`runtime.updates.*` and
// `runtime.install.*`); the shell owns the app update. This only shows what they report.
import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type RefObject } from 'react'
import { createPortal } from 'react-dom'
import { ArrowUp, Check, ChevronDown, Download, RotateCw, Settings, TriangleAlert, X } from 'lucide-react'
import { listenForDaemonEvents, rpc } from '../tauri'
import { useDialogAccessibility } from './dialogFocus'
import { useUpdatePhase, UpdateBar, useCompactUpdateBadge, type UpdateOutcome, UPDATED_NOTICE_MS } from './updatePhase'
import { UpdateDialog } from './UpdateDialog'
import { ProgressPulse, type LiveProgress } from './AgentInstall'
import { BADGE_INSTALL_LABEL, BADGE_RESTARTING_LABEL, describeUpdatePhase, INSTALLED_REOPEN_MESSAGE, UPDATE_INCOMPLETE_MESSAGE } from '../updatesContract'
import { usePlatform } from '../transport/platform'
import { updateReopens } from './platformCopy'
import { ProviderLogo } from './providerBrand'
import retinueTileDark from '../assets/brand/retinue-tile-dark.png'
import retinueTileLight from '../assets/brand/retinue-tile-light.png'
import './cliUpdates.css'

export interface CliUpdate {
  provider: string
  displayName: string
  installedVersion: string | null
  latestVersion: string
  mode: 'adopt' | 'manage' | string
  canUpdate: boolean
  blocked: null | 'running_turn' | 'needs_consent' | 'no_source' | 'unsupported' | string
  /** Why a blocked row cannot update here, in the daemon's own sentence. */
  reason?: string | null
  /** The download host a first update from would be allowed for, when that OK is all that is missing. */
  consentHost?: string | null
}

interface CliUpdatesReply { checkedAt: string | null; updates: CliUpdate[] }
interface InstallAllReply { started?: string[]; skipped?: { provider: string; reason: string }[]; joined?: boolean }
interface InstallPlanReply { plan?: { version?: string | null; digestPrefix?: string | null; supported?: boolean; mode?: string; runsTurn?: boolean; reason?: string | null } }
/** `line` is the installer's own latest output line, as the daemon samples it once a second. */
type RowRun = { phase: 'queued' | 'downloading' | 'checking' | 'installing' | 'done' | 'failed' | 'skipped'; bytesDone?: number; bytesTotal?: number; reason?: string; line?: string | null } & LiveProgress

export const CLI_UPDATES_DISMISSED_KEY = 'retinue.cliUpdates.dismissed'

const isActivePhase = (phase: RowRun['phase']) => phase === 'queued' || phase === 'downloading' || phase === 'checking' || phase === 'installing'

function isCompanionWindow() {
  try { return new URLSearchParams(window.location.search).has('companion') } catch { return false }
}

type AppUpdateBridge = {
  updatesInstall?: () => Promise<void>
  updatesCheck?: () => Promise<unknown>
  listenForUpdateOutcome?: (handler: (outcome: UpdateOutcome) => void) => Promise<() => void>
}

/** The shell's updater bridge is optional, so tests and the preview can omit it. */
async function appUpdateBridge(): Promise<AppUpdateBridge> {
  try { return (await import('../tauri')) as AppUpdateBridge } catch { return {} }
}

/** The notice stays away once dismissed, until a version it has not shown appears. */
export function updatesKey(updates: readonly Pick<CliUpdate, 'provider' | 'latestVersion'>[]): string {
  return updates.map((update) => `${update.provider}@${update.latestVersion}`).sort().join(',')
}
function readDismissed(): string | null { try { return localStorage.getItem(CLI_UPDATES_DISMISSED_KEY) } catch { return null } }
function writeDismissed(value: string) { try { localStorage.setItem(CLI_UPDATES_DISMISSED_KEY, value) } catch { /* preference only */ } }

export function blockedReason(update: Pick<CliUpdate, 'blocked' | 'displayName'> & { reason?: string | null }): string | null {
  if (update.blocked === 'running_turn') return update.reason || 'Waits for its current turn'
  if (update.blocked === 'needs_consent') return update.reason || 'First update from this source asks once'
  // The daemon's own sentence says why (a system-wide copy, a WinGet copy, an installer it cannot name).
  if (update.blocked === 'unsupported') return update.reason || 'Retinue cannot update this copy'
  if (update.blocked === 'no_source') return update.reason || 'Update it from its own site'
  if (update.blocked) return update.reason || null
  return null
}

/** Whether "Update all" will run it now: an update the daemon will skip is not counted. */
export const installable = (update: Pick<CliUpdate, 'canUpdate' | 'blocked'>) => update.canUpdate && !update.blocked

/** Ready but for the owner's one-time OK for its download host, which Update all now asks for in place (owner, 13 December 2026). */
export const needsHostOk = (update: Pick<CliUpdate, 'canUpdate' | 'blocked'>) => update.canUpdate && update.blocked === 'needs_consent'

/** Anything Update all can start: ready now, or ready once the owner allows its host. */
export const runnable = (update: Pick<CliUpdate, 'canUpdate' | 'blocked'>) => installable(update) || needsHostOk(update)

/** The main button's words: never a bare number (owner, 4 December 2026: "don't know why it shows that number 1"). */
export function updateButtonLabel(updates: readonly Pick<CliUpdate, 'canUpdate' | 'blocked' | 'displayName'>[]): string {
  const ready = updates.filter(runnable)
  if (ready.length === 0 || ready.length === updates.length) return 'Update all'
  if (ready.length === 1) return `Update ${ready[0].displayName}`
  return `Update ${ready.length} agents`
}

function skippedSentence(reason: string): string {
  if (reason === 'running_turn') return 'Waits for its current turn.'
  if (reason === 'needs_consent') return 'Retinue asks once before it updates this agent. Choose Review to see what runs and allow it.'
  return 'Could not be updated here.'
}

function skippedWords(reason: string | undefined): string {
  if (reason === 'running_turn') return 'After its turn'
  if (reason === 'needs_consent') return 'Needs your OK'
  return 'Skipped'
}

export function finishSentence(names: { done: string[]; failed: string[] }): string {
  const list = (items: string[]) => items.length <= 1 ? items.join('') : `${items.slice(0, -1).join(', ')} and ${items[items.length - 1]}`
  if (names.failed.length === 0) return `Updated ${list(names.done)}.`
  if (names.done.length === 0) return `${list(names.failed)} could not be updated.`
  return `Updated ${list(names.done)}. ${list(names.failed)} could not be updated.`
}

function countLabel(count: number): string {
  return count === 1 ? '1 agent update' : `${count} agent updates`
}

/** One heading for the one popover: the app, the agents, or both. */
function popoverTitle(appVisible: boolean, count: number, appOutcome: UpdateOutcome | null): string {
  if (appVisible) return count ? `Retinue and ${countLabel(count)}` : 'Retinue update'
  if (count === 0 && appOutcome) return appOutcome.kind === 'updated' ? 'Update finished' : 'Update did not finish'
  return countLabel(count)
}

function usePopoverAnchor(triggerRef: RefObject<HTMLButtonElement | null>, open: boolean, up = false): CSSProperties {
  const [anchor, setAnchor] = useState<{ top?: number; right?: number; bottom?: number; left?: number }>(up ? { bottom: 52, left: 8 } : { top: 52, right: 12 })
  useLayoutEffect(() => {
    if (!open) return
    const place = () => {
      const node = triggerRef.current
      if (!node) return
      const rect = node.getBoundingClientRect()
      const hasLayout = rect.width > 0 || rect.height > 0
      if (up) {
        const bottom = hasLayout ? Math.max(8, Math.round(window.innerHeight - rect.top + 6)) : 52
        setAnchor((current) => current.bottom === bottom ? current : { bottom, left: 8 })
        return
      }
      const top = hasLayout ? Math.max(8, Math.round(rect.bottom + 6)) : 52
      const right = hasLayout ? Math.max(8, Math.round(window.innerWidth - rect.right)) : 12
      setAnchor((current) => current.top === top && current.right === right ? current : { top, right })
    }
    place()
    window.addEventListener('resize', place)
    const observer = typeof ResizeObserver === 'undefined' || !triggerRef.current ? null : new ResizeObserver(place)
    if (triggerRef.current) observer?.observe(triggerRef.current)
    return () => { window.removeEventListener('resize', place); observer?.disconnect() }
  }, [triggerRef, open, up])
  return anchor
}

function CliUpdatesPopover({
  id,
  triggerRef,
  updates,
  runs,
  running,
  finish,
  appPhase,
  appOutcome,
  appEnabled,
  onClose,
  onDismiss,
  onUpdateOne,
  onUpdateAll,
  onUpdateWithOk,
  onOpenAgents,
  onOpenUpdates,
  onAppAsk,
  onAppRetry,
  foot = false,
}: {
  id: string
  triggerRef: RefObject<HTMLButtonElement | null>
  updates: CliUpdate[]
  runs: Record<string, RowRun>
  running: boolean
  finish: string | null
  appPhase: ReturnType<typeof useUpdatePhase>
  appOutcome: UpdateOutcome | null
  appEnabled: boolean
  onClose: () => void
  onDismiss: () => void
  onUpdateOne: (update: CliUpdate) => void
  onUpdateAll: () => void
  onUpdateWithOk: (rows: CliUpdate[]) => void
  onOpenAgents: () => void
  onOpenUpdates?: () => void
  onAppAsk: () => void
  onAppRetry: () => void
  foot?: boolean
}) {
  const { ref, close } = useDialogAccessibility(onClose)
  const anchor = usePopoverAnchor(triggerRef, true, foot)

  useEffect(() => {
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Node | null
      if (!target) return
      if (ref.current?.contains(target) || triggerRef.current?.contains(target)) return
      close()
    }
    document.addEventListener('pointerdown', onPointerDown)
    return () => document.removeEventListener('pointerdown', onPointerDown)
  }, [ref, triggerRef, close])

  const ready = updates.filter(installable)
  const waitingOk = updates.filter(needsHostOk)
  // The one-time OK for new download hosts, asked in place: which rows it covers while it is open.
  const [asking, setAsking] = useState<CliUpdate[] | null>(null)
  const start = (rows: CliUpdate[]) => {
    if (rows.some(needsHostOk)) { setAsking(rows); return }
    if (rows.length === 1) onUpdateOne(rows[0]); else onUpdateAll()
  }
  const openAgents = () => { onClose(); onOpenAgents() }
  const appVisible = appEnabled && (appPhase.phase === 'downloading' || appPhase.phase === 'ready' || appPhase.phase === 'installing' || appPhase.phase === 'installed' || appPhase.phase === 'error')
  const canDismiss = updates.length > 0 && !running && !appVisible
  const appLine = describeUpdatePhase(appPhase)
  const reopens = updateReopens(usePlatform().os)
  const appPercent = appLine.percent

  const appSection = appVisible ? <section className="update-app" data-update-app={appPhase.phase} aria-label="Retinue update">
    <div className="update-app-main">
      <span className="update-app-mark" aria-hidden="true"><img className="theme-on-dark" src={retinueTileDark} alt="" /><img className="theme-on-light" src={retinueTileLight} alt="" /></span>
      <div className="update-app-copy">
        <strong>Retinue</strong>
        <span className="update-app-version">{appPhase.version ?? 'the next version'}</span>
      </div>
      {appPhase.phase === 'ready' && <button type="button" className="primary-button small update-app-action" data-update-app-action disabled={running} title={running ? 'Wait for the agent updates to finish' : undefined} onClick={onAppAsk}>{reopens ? <><RotateCw size={13} aria-hidden="true" />Restart to update</> : <><Download size={13} aria-hidden="true" />{BADGE_INSTALL_LABEL}</>}</button>}
      {appPhase.phase === 'error' && <button type="button" className="secondary-button small update-app-action" data-update-app-action onClick={onAppRetry}>Try again</button>}
      {appPhase.phase === 'installing' && <span className="update-app-state" role="status"><RotateCw size={12} className="update-badge-spin" aria-hidden="true" />{reopens ? BADGE_RESTARTING_LABEL : 'Installing…'}</span>}
    </div>
    {appPhase.phase === 'downloading' && <div className="update-app-progress" role="status">
      <span>Downloading update</span>
      <UpdateBar percent={appPercent} className="update-app-bar" />
      {appPercent != null && <small>{appPercent}%</small>}
    </div>}
    {appPhase.phase === 'installed' && <small className="update-app-note" role="status">{INSTALLED_REOPEN_MESSAGE}</small>}
    {appPhase.phase === 'error' && <small className="update-app-note is-failed">The update did not finish. Retinue is unchanged.</small>}
  </section> : null

  const outcomeSection = !appVisible && appOutcome ? <p className={`update-app-outcome${appOutcome.kind === 'incomplete' ? ' is-failed' : ''}`} role="status">{appOutcome.kind === 'updated' ? `Updated to ${appOutcome.to}.` : UPDATE_INCOMPLETE_MESSAGE} {onOpenUpdates && <button type="button" className="cli-updates-settings-link" onClick={() => { onClose(); onOpenUpdates() }}>Details</button>}</p> : null

  return createPortal(<div className="cli-updates-popover-layer" style={anchor}>
    <section ref={ref} id={id} className="cli-updates-popover" role="dialog" aria-label="Updates" data-cli-updates-popover tabIndex={-1}>
      <header className="cli-updates-head">
        <strong>{popoverTitle(appVisible, updates.length, appOutcome)}</strong>
        {canDismiss
          ? <button type="button" className="cli-updates-close" aria-label="Dismiss until a newer version" title="Hide until a newer version comes out" onClick={onDismiss}><X size={13} aria-hidden="true" /></button>
          : <button type="button" className="cli-updates-close" aria-label="Close" title="Close" onClick={close}><X size={13} aria-hidden="true" /></button>}
      </header>
      {appSection}
      {outcomeSection}
      <ul className="cli-updates-list">
        {updates.map((update) => {
          const run = runs[update.provider]
          const percent = !run ? null : typeof run.percent === 'number' ? Math.min(100, Math.floor(run.percent)) : run.phase === 'downloading' && run.bytesTotal ? Math.min(100, Math.floor(((run.bytesDone ?? 0) / run.bytesTotal) * 100)) : null
          const active = !!run && isActivePhase(run.phase)
          const canRunOne = runnable(update)
          const reason = !run && !needsHostOk(update) ? blockedReason(update) : null
          return <li key={update.provider} data-cli-update={update.provider}>
            <div className="cli-updates-row-main">
              <ProviderLogo provider={update.provider} size={15} />
              <div className="cli-updates-row-copy">
                <span className="cli-updates-name">{update.displayName}</span>
                <span className="cli-updates-versions"><span>{update.installedVersion ?? '?'}</span><span aria-hidden="true">→</span><span>{update.latestVersion}</span></span>
              </div>
              <div className="cli-updates-row-action">
                {active && run
                  ? <span className="cli-updates-run">{run.phase === 'queued' ? 'Waiting' : run.phase === 'downloading' ? <><UpdateBar percent={percent} />{percent != null && <small>{percent}%</small>}</> : run.phase === 'checking' ? 'Checking…' : percent != null ? <><UpdateBar percent={percent} /><small>{percent}%</small></> : 'Installing…'}</span>
                  : run?.phase === 'done'
                    ? <span className="cli-updates-run is-done"><Check size={12} aria-hidden="true" />{update.latestVersion}</span>
                    : run?.phase === 'failed'
                      ? <span className="cli-updates-row-failed"><span className="cli-updates-run is-failed"><TriangleAlert size={12} aria-hidden="true" />Failed</span>{canRunOne && <button type="button" className="ghost-button small cli-updates-row-btn" data-cli-update-one={update.provider} aria-label={`Retry updating ${update.displayName}`} disabled={running} onClick={() => start([update])}>Retry</button>}</span>
                      : run?.phase === 'skipped'
                        ? <span className="cli-updates-run" title={skippedSentence(run.reason ?? '')}>{skippedWords(run.reason)}</span>
                        : canRunOne
                          ? <button type="button" className="secondary-button small cli-updates-row-btn" data-cli-update-one={update.provider} aria-label={`Update ${update.displayName}`} disabled={running || asking !== null} onClick={() => start([update])}>Update</button>
                          : null}
              </div>
            </div>
            {reason && <small className="cli-updates-note" title={update.reason ?? undefined}>{reason}</small>}
            {active && run && run.phase !== 'queued' && <small className="cli-updates-note cli-updates-live">{run.phase === 'installing' && run.line && !run.stalled && <span className="cli-updates-line" title={run.line}>{run.line}</span>}<ProgressPulse job={run} /></small>}
            {run && run.phase === 'failed' && run.line && <small className="cli-updates-note cli-updates-line" title={run.line}>{run.line}</small>}
            {run && run.phase === 'failed' && !run.line && run.reason && <small className="cli-updates-note is-failed">{run.reason}</small>}
          </li>
        })}
      </ul>
      {finish && <p className="cli-updates-finish-line" role="status">{finish}</p>}
      {asking && <div className="cli-updates-consent" role="group" aria-label="Allow new download sources" data-cli-updates-consent>
        <p>First update from {asking.filter(needsHostOk).length === 1 ? 'this source' : 'these sources'}. Retinue downloads each agent's own installer from:</p>
        <ul>{asking.filter(needsHostOk).map((update) => <li key={update.provider}><ProviderLogo provider={update.provider} size={13} /><span>{update.displayName}</span><code>{update.consentHost ?? 'its publisher'}</code></li>)}</ul>
        <div className="cli-updates-consent-actions">
          <button type="button" className="ghost-button small" onClick={() => setAsking(null)}>Cancel</button>
          <button type="button" className="primary-button small" data-cli-updates-allow data-dialog-initial-focus="" onClick={() => { const rows = asking; setAsking(null); onUpdateWithOk(rows) }}>Allow and update</button>
        </div>
      </div>}
      <footer className="cli-updates-footer">
        <button type="button" className="cli-updates-gear" data-cli-updates-settings aria-label={updates.length > 0 ? 'Agent settings' : 'Update settings'} title={updates.length > 0 ? 'Agent settings' : 'Update settings'} onClick={updates.length > 0 || !onOpenUpdates ? openAgents : () => { onClose(); onOpenUpdates() }}><Settings size={14} aria-hidden="true" /></button>
        <div className="cli-updates-actions">
          {updates.length > 0 && <button type="button" className="primary-button small" data-cli-updates-all data-dialog-initial-focus={ready.length + waitingOk.length > 0 && !asking ? '' : undefined} disabled={running || asking !== null || ready.length + waitingOk.length === 0} onClick={() => start(updates.filter(runnable))}>{running ? 'Updating…' : updateButtonLabel(updates)}</button>}
        </div>
      </footer>
    </section>
  </div>, document.body)
}

/** `foot` draws it as one quiet icon with a dot, for the sidebar's foot beside the profile: updates never ask from the top bar. */
export function UpdatePill({ onOpenAgents, onOpenUpdates, appEnabled = true, affected = 0, foot = false }: { foot?: boolean; onOpenAgents: () => void; onOpenUpdates?: () => void; appEnabled?: boolean; affected?: number }) {
  const reopens = updateReopens(usePlatform().os)
  const [updates, setUpdates] = useState<CliUpdate[]>([])
  const [dismissed, setDismissed] = useState<string | null>(() => readDismissed())
  const [runs, setRuns] = useState<Record<string, RowRun>>({})
  const [running, setRunning] = useState(false)
  const [finish, setFinish] = useState<string | null>(null)
  const [finishFailed, setFinishFailed] = useState(false)
  const [open, setOpen] = useState(false)
  const [appAsking, setAppAsking] = useState(false)
  const [appOutcome, setAppOutcome] = useState<UpdateOutcome | null>(null)
  const appPhase = useUpdatePhase()
  const compact = useCompactUpdateBadge()
  const popoverId = useId()
  const triggerRef = useRef<HTMLButtonElement>(null)
  const runningRef = useRef(false)
  const batchRef = useRef<Set<string>>(new Set())
  // Names as the run began: a finished row leaves the list before the summary is written.
  const namesRef = useRef<Record<string, string>>({})

  useEffect(() => {
    let live = true
    let stop: (() => void) | undefined
    void appUpdateBridge().then(async (api) => {
      try { const unlisten = await api.listenForUpdateOutcome?.((next) => { if (live) setAppOutcome(next) }); if (live) stop = unlisten; else unlisten?.() } catch { /* no marker in tests or the preview */ }
    })
    return () => { live = false; stop?.() }
  }, [])
  useEffect(() => {
    if (appOutcome?.kind !== 'updated') return
    const timer = window.setTimeout(() => setAppOutcome(null), UPDATED_NOTICE_MS)
    return () => window.clearTimeout(timer)
  }, [appOutcome])

  const installApp = useCallback(async () => {
    const api = await appUpdateBridge()
    await api.updatesInstall?.()
  }, [])
  const retryApp = useCallback(() => {
    void appUpdateBridge().then((api) => api.updatesCheck?.()).catch(() => undefined)
  }, [])

  const load = useCallback(async () => {
    try {
      const reply = await rpc<CliUpdatesReply>('runtime.updates.list')
      setUpdates(Array.isArray(reply?.updates) ? reply.updates.filter((update) => update && typeof update.provider === 'string') : [])
    } catch { /* an older daemon has no update list: show nothing */ }
  }, [])

  useEffect(() => {
    if (isCompanionWindow()) return
    let live = true
    let stop: (() => void) | undefined
    void load()
    void listenForDaemonEvents((event) => {
      if (event.type === 'runtime.updates.changed') { void load(); return }
      if (event.type !== 'runtime.install.changed' || !runningRef.current) return
      const payload = (event.payload ?? {}) as { provider?: string; phase?: string; bytesDone?: number; bytesTotal?: number; line?: string | null; error?: string | null } & LiveProgress
      const provider = payload.provider
      if (!provider || !payload.phase) return
      const phase: RowRun['phase'] = payload.phase === 'cancelled' ? 'failed' : payload.phase as RowRun['phase']
      setRuns((current) => current[provider] ? {
        ...current,
        [provider]: {
          phase,
          bytesDone: payload.bytesDone,
          bytesTotal: payload.bytesTotal,
          line: typeof payload.line === 'string' ? payload.line : current[provider].line,
          startedAt: payload.startedAt, lastActivityAt: payload.lastActivityAt, percent: payload.percent, bytesPerSecond: payload.bytesPerSecond, stalled: payload.stalled,
          reason: typeof payload.error === 'string' ? payload.error : payload.phase === 'cancelled' ? 'The update was cancelled.' : current[provider].reason,
        },
      } : current)
    }).then((unlisten) => { if (live) stop = unlisten; else unlisten() }).catch(() => undefined)
    return () => { live = false; stop?.() }
  }, [load])

  // The run is over when every started row in this batch has settled; say how it went once.
  useEffect(() => {
    if (!running) return
    const providers = [...batchRef.current]
    const rows = providers.map((provider) => [provider, runs[provider]] as const).filter((entry): entry is readonly [string, RowRun] => !!entry[1])
    if (rows.length === 0 || rows.some(([, run]) => isActivePhase(run.phase))) return
    const name = (provider: string) => namesRef.current[provider] ?? updates.find((update) => update.provider === provider)?.displayName ?? provider
    const done = rows.filter(([, run]) => run.phase === 'done').map(([provider]) => name(provider))
    const failed = rows.filter(([, run]) => run.phase === 'failed').map(([provider]) => name(provider))
    runningRef.current = false
    batchRef.current = new Set()
    setRunning(false)
    if (done.length || failed.length) {
      setFinish(finishSentence({ done, failed }))
      setFinishFailed(done.length === 0 && failed.length > 0)
    }
    void rpc('runtime.updates.check').then(() => load()).catch(() => undefined)
  }, [runs, running, updates, load])

  const updateOne = async (update: CliUpdate) => {
    if (runningRef.current || !installable(update)) return
    runningRef.current = true
    namesRef.current = { ...namesRef.current, [update.provider]: update.displayName }
    batchRef.current = new Set([update.provider])
    setRunning(true)
    setFinish(null)
    setFinishFailed(false)
    setRuns((current) => ({ ...current, [update.provider]: { phase: 'queued' } }))
    await startOne(update)
  }

  // The owner allowed the new hosts in the popover: each of those starts with its own confirmed install
  // (which records the host), one after another, and the rows that were ready already go through Update all.
  const updateWithOk = async (rows: CliUpdate[]) => {
    if (runningRef.current) return
    const allowed = rows.filter(needsHostOk)
    const ready = rows.filter(installable)
    if (allowed.length + ready.length === 0) return
    runningRef.current = true
    namesRef.current = Object.fromEntries(updates.map((update) => [update.provider, update.displayName]))
    batchRef.current = new Set([...allowed, ...ready].map((update) => update.provider))
    setRunning(true)
    setFinish(null)
    setFinishFailed(false)
    setRuns(Object.fromEntries([...allowed, ...ready].map((update) => [update.provider, { phase: 'queued' } as RowRun])))
    for (const update of allowed) await startOne(update)
    if (ready.length === 0) return
    try {
      const reply = await rpc<InstallAllReply>('runtime.updates.installAll', { confirm: true })
      setRuns((current) => {
        const next = { ...current }
        for (const skip of reply?.skipped ?? []) if (ready.some((update) => update.provider === skip.provider)) next[skip.provider] = { phase: 'skipped', reason: skip.reason }
        return next
      })
    } catch (reason) {
      const detail = reason instanceof Error && reason.message ? reason.message : 'The update could not be started. Try again.'
      setRuns((current) => ({ ...current, ...Object.fromEntries(ready.map((update) => [update.provider, { phase: 'failed', reason: detail } as RowRun])) }))
    }
  }

  const startOne = async (update: CliUpdate) => {
    try {
      const planned = await rpc<InstallPlanReply>('runtime.install.plan', { provider: update.provider })
      const plan = planned?.plan
      if (plan && plan.supported === false) {
        setRuns((current) => ({ ...current, [update.provider]: { phase: 'failed', reason: plan.reason ?? 'Retinue cannot update this copy.' } }))
        return
      }
      if (plan && plan.mode === 'adopt' && plan.runsTurn) {
        setRuns((current) => ({ ...current, [update.provider]: { phase: 'skipped', reason: 'running_turn' } }))
        return
      }
      const params: Record<string, unknown> = { provider: update.provider, confirm: true, version: plan?.version ?? update.latestVersion }
      if (plan?.digestPrefix) params.digestPrefix = plan.digestPrefix
      await rpc('runtime.install', params)
    } catch (reason) {
      const detail = reason instanceof Error && reason.message ? reason.message : 'The update could not be started. Try again.'
      setRuns((current) => ({ ...current, [update.provider]: { phase: 'failed', reason: detail } }))
    }
  }

  const updateAll = async () => {
    if (runningRef.current) return
    const ready = updates.filter(installable)
    if (ready.length === 0) return
    runningRef.current = true
    namesRef.current = Object.fromEntries(updates.map((update) => [update.provider, update.displayName]))
    batchRef.current = new Set(ready.map((update) => update.provider))
    setRunning(true)
    setFinish(null)
    setFinishFailed(false)
    setRuns(Object.fromEntries(ready.map((update) => [update.provider, { phase: 'queued' } as RowRun])))
    try {
      const reply = await rpc<InstallAllReply>('runtime.updates.installAll', { confirm: true })
      if (reply?.joined) return
      setRuns((current) => {
        const next = { ...current }
        for (const skip of reply?.skipped ?? []) next[skip.provider] = { phase: 'skipped', reason: skip.reason }
        // A row the daemon did not start and did not skip never ran.
        const started = new Set(reply?.started ?? [])
        for (const provider of Object.keys(next)) if (next[provider].phase === 'queued' && !started.has(provider)) { delete next[provider]; batchRef.current.delete(provider) }
        return next
      })
    } catch {
      runningRef.current = false
      batchRef.current = new Set()
      setRunning(false)
      setRuns({})
      setFinish('The updates could not be started. Try again.')
      setFinishFailed(true)
    }
  }

  if (isCompanionWindow()) return null

  const key = updatesKey(updates)
  const showList = updates.length > 0 && (running || key !== dismissed)
  const appVisible = appEnabled && (appPhase.phase === 'downloading' || appPhase.phase === 'ready' || appPhase.phase === 'installing' || appPhase.phase === 'installed' || appPhase.phase === 'error')
  const appPercent = describeUpdatePhase(appPhase).percent
  if (!showList && !finish && !appVisible && !appOutcome) return null

  // The finished chip belongs to agent runs only; an app update keeps the pill.
  if (!showList && finish && !appVisible && !appOutcome) {
    if (foot) return <button type="button" className={`icon-button update-foot${finishFailed ? ' is-failed' : ''}`} data-cli-updates="finished" data-update-pill="finished" aria-label={`${finish} Dismiss`} title={finish} onClick={() => setFinish(null)}>{finishFailed ? <TriangleAlert size={15} aria-hidden="true" /> : <Check size={15} aria-hidden="true" />}<span className="sr-only" role="status">{finish}</span></button>
    return <span className={`cli-updates-finished update-pill is-outcome${finishFailed ? ' is-failed' : ''}${compact ? ' is-compact' : ''}`} role="status" data-cli-updates="finished" data-update-pill="finished" title={finish}>
      {finishFailed ? <TriangleAlert size={13} aria-hidden="true" /> : <Check size={13} aria-hidden="true" />}
      <span className="cli-updates-trigger-label">{finish}</span>
      <button type="button" className="cli-updates-finish-close" aria-label="Dismiss" onClick={() => setFinish(null)}><X size={12} aria-hidden="true" /></button>
    </span>
  }

  const ready = showList ? updates.filter(installable) : []
  const agentFailed = !running && showList && updates.some((update) => runs[update.provider]?.phase === 'failed')
  const appFailed = appEnabled && appPhase.phase === 'error'
  // The app's own failure matters when no agent can update instead; an agent failure always shows.
  const hasFailed = agentFailed || (appFailed && ready.length === 0)
  const appRunning = appPhase.phase === 'downloading' || appPhase.phase === 'installing'
  const appReady = appEnabled && appPhase.phase === 'ready'
  const allBlocked = !running && !appReady && showList && ready.length === 0
  const status = running || appRunning ? 'running' : hasFailed ? 'failed' : allBlocked ? 'blocked' : appOutcome?.kind === 'updated' ? 'updated' : appOutcome?.kind === 'incomplete' ? 'failed' : 'available'
  const activeRun = running ? Object.values(runs).find((run) => run.phase === 'downloading' && run.bytesTotal) : undefined
  const activePercent = activeRun?.bytesTotal ? Math.min(100, Math.floor(((activeRun.bytesDone ?? 0) / activeRun.bytesTotal) * 100)) : appPhase.phase === 'downloading' ? appPercent : null
  const logoProviders = showList ? updates.map((update) => update.provider).slice(0, compact ? 2 : 3) : []
  const totalCount = (showList ? updates.length : 0) + (appVisible ? 1 : 0)
  const appTitle = appVisible ? `Retinue ${appPhase.phase === 'ready' ? `${appPhase.version ?? ''} is ready to ${reopens ? 'restart' : 'install'}` : appPhase.phase === 'downloading' ? `update downloading${appPercent != null ? ` ${appPercent}%` : ''}` : appPhase.phase === 'installing' ? 'update installing' : appPhase.phase === 'installed' ? `${appPhase.version ?? 'update'}: ${INSTALLED_REOPEN_MESSAGE}` : 'update failed'}` : appOutcome ? (appOutcome.kind === 'updated' ? `Updated to ${appOutcome.to}` : UPDATE_INCOMPLETE_MESSAGE) : ''
  const title = [appTitle, ...updates.map((update) => `${update.displayName} ${update.installedVersion ?? '?'} → ${update.latestVersion}${blockedReason(update) ? ` (${blockedReason(update)!.toLowerCase()})` : ''}`)].filter(Boolean).join('\n')
  const label = running || appRunning ? (appPhase.phase === 'installing' && reopens ? 'Restarting' : 'Updating') : hasFailed ? 'Update failed' : appPhase.phase === 'installed' ? 'Installed' : appOutcome?.kind === 'updated' ? 'Updated' : appOutcome?.kind === 'incomplete' ? 'Update did not finish' : 'Update'
  const fullLabel = [appTitle, ...(showList ? [countLabel(updates.length)] : [])].filter(Boolean).join('. ') || label
  const appMark = appVisible || appOutcome?.kind === 'updated'
  // Below the compact width the marks and the count say it; the words stay in the aria-label.
  const showLabel = !compact || running || appRunning || hasFailed || appOutcome !== null

  const dialog = appAsking && createPortal(<UpdateDialog version={appPhase.version} affected={affected} start={installApp} onClose={() => setAppAsking(false)} />, document.body)

  return <>
    <button
      ref={triggerRef}
      type="button"
      className={foot ? `icon-button update-foot${open ? ' active' : ''}${hasFailed ? ' is-failed' : ''}` : `cli-updates-trigger update-pill${compact ? ' is-compact' : ''}${open ? ' is-open' : ''}${running || appRunning ? ' is-running' : ''}${hasFailed ? ' is-failed' : ''}${appOutcome ? ' is-outcome' : ''}`}
      data-cli-updates={status}
      data-update-pill={status}
      aria-haspopup="dialog"
      aria-expanded={open}
      aria-controls={open ? popoverId : undefined}
      aria-label={fullLabel}
      title={foot ? `${label}\n${title}` : title}
      onClick={() => setOpen((current) => !current)}
    >
      {foot ? <>{status === 'running' ? <RotateCw size={15} className="update-badge-spin" aria-hidden="true" /> : status === 'updated' ? <Check size={15} aria-hidden="true" /> : <ArrowUp size={15} aria-hidden="true" />}{status !== 'running' && status !== 'updated' && <i className="update-foot-dot" aria-hidden="true" />}</> : <>
      <span className="cli-updates-logos update-pill-marks" aria-hidden="true">
        {(hasFailed || appOutcome?.kind === 'incomplete') && !appMark && <TriangleAlert size={13} className="cli-updates-trigger-alert" />}
        {appMark && (appOutcome?.kind === 'updated' && !appVisible
          ? <Check size={13} className="update-pill-check" />
          : <span className="update-pill-app-mark"><img className="theme-on-dark" src={retinueTileDark} alt="" /><img className="theme-on-light" src={retinueTileLight} alt="" /></span>)}
        {logoProviders.map((provider) => <ProviderLogo key={provider} provider={provider} size={14} />)}
      </span>
      {activePercent != null && (running || appPhase.phase === 'downloading')
        ? <><UpdateBar percent={activePercent} className="cli-updates-trigger-bar" /><span className="cli-updates-trigger-percent">{activePercent}%</span></>
        : showLabel && <span className="cli-updates-trigger-label">{label}</span>}
      {totalCount > 0 && <span className="cli-updates-trigger-count update-pill-count" aria-label={`${totalCount} update${totalCount === 1 ? '' : 's'}`}>{totalCount}</span>}
      <ChevronDown size={12} className="cli-updates-chevron" aria-hidden="true" /></>}
    </button>
    {open && <CliUpdatesPopover
      id={popoverId}
      triggerRef={triggerRef}
      foot={foot}
      updates={showList ? updates : []}
      runs={runs}
      running={running}
      finish={finish}
      appPhase={appPhase}
      appOutcome={appOutcome}
      appEnabled={appEnabled}
      onClose={() => setOpen(false)}
      onDismiss={() => { writeDismissed(key); setDismissed(key); setOpen(false); setFinish(null) }}
      onUpdateOne={(update) => void updateOne(update)}
      onUpdateAll={() => void updateAll()}
      onUpdateWithOk={(rows) => void updateWithOk(rows)}
      onOpenAgents={onOpenAgents}
      onOpenUpdates={onOpenUpdates}
      onAppAsk={() => { setOpen(false); setAppAsking(true) }}
      onAppRetry={retryApp}
    />}
    {dialog}
  </>
}

/** Kept for the agent-update tests and older callers; the one control is `UpdatePill`. */
export const CliUpdatesNotice = UpdatePill
