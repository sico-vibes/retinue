// Coding-agent updates, above the sidebar's bottom row (owner, 3 December 2026, after T3 Code):
// when an installed CLI has a newer version, a small notice lists each one ("Codex 0.130.0 →
// 0.133.1") and updates them all with one button. The daemon owns the check and the installs
// (`runtime.updates.*`, built on `runtime.install.*`); this only shows what it reports.
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { ArrowUpCircle, Check, TriangleAlert, X } from 'lucide-react'
import { listenForDaemonEvents, rpc } from '../tauri'
import { UpdateBar } from './UpdateBadge'
import { ProviderLogo } from './providerBrand'
import './cliUpdates.css'

export interface CliUpdate {
  provider: string
  displayName: string
  installedVersion: string | null
  latestVersion: string
  mode: 'adopt' | 'manage' | string
  canUpdate: boolean
  blocked: null | 'running_turn' | 'needs_consent' | 'no_source' | 'unsupported' | string
  /** Why an `unsupported` row cannot update here, in the daemon's own sentence. */
  reason?: string | null
}

interface CliUpdatesReply { checkedAt: string | null; updates: CliUpdate[] }
interface InstallAllReply { started?: string[]; skipped?: { provider: string; reason: string }[]; joined?: boolean }
/** `line` is the installer's own latest output line, as the daemon samples it once a second. */
type RowRun = { phase: 'queued' | 'downloading' | 'checking' | 'installing' | 'done' | 'failed' | 'skipped'; bytesDone?: number; bytesTotal?: number; reason?: string; line?: string | null }

export const CLI_UPDATES_DISMISSED_KEY = 'retinue.cliUpdates.dismissed'

/** The notice stays away once dismissed, until a version it has not shown appears. */
export function updatesKey(updates: readonly Pick<CliUpdate, 'provider' | 'latestVersion'>[]): string {
  return updates.map((update) => `${update.provider}@${update.latestVersion}`).sort().join(',')
}
function readDismissed(): string | null { try { return localStorage.getItem(CLI_UPDATES_DISMISSED_KEY) } catch { return null } }
function writeDismissed(value: string) { try { localStorage.setItem(CLI_UPDATES_DISMISSED_KEY, value) } catch { /* preference only */ } }

export function blockedReason(update: Pick<CliUpdate, 'blocked' | 'displayName'> & { reason?: string | null }): string | null {
  if (update.blocked === 'running_turn') return 'Waits for its current turn'
  if (update.blocked === 'needs_consent') return 'Needs your OK once: Review'
  // The daemon's own sentence says why (a system-wide copy, a WinGet copy, an installer it cannot name).
  if (update.blocked === 'unsupported') return update.reason || 'Retinue cannot update this copy'
  if (update.blocked === 'no_source') return 'Update it from its own site'
  return null
}

/** Whether "Update all" will run it now: an update the daemon will skip is not counted. */
export const installable = (update: Pick<CliUpdate, 'canUpdate' | 'blocked'>) => update.canUpdate && !update.blocked

/** The main button's words: never a bare number (owner, 4 December 2026: "don't know why it shows that number 1"). */
export function updateButtonLabel(updates: readonly Pick<CliUpdate, 'canUpdate' | 'blocked' | 'displayName'>[]): string {
  const ready = updates.filter(installable)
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

/** Where the card floats: just above the sidebar's bottom row, over whatever is behind it
 *  (owner, 4 December 2026: "always on top … above the 3 buttons"). */
function useDockAnchor(): { left: number; bottom: number; width: number } {
  const [anchor, setAnchor] = useState({ left: 10, bottom: 64, width: 0 })
  useLayoutEffect(() => {
    const sidebar = document.querySelector<HTMLElement>('.sidebar')
    const place = () => {
      if (!sidebar) return
      const box = sidebar.getBoundingClientRect()
      // The bottom row is the profile button, the Remote chip and the usage meter, side by side: the
      // card takes their combined left edge and width, so it lines up with the buttons below it.
      const parts = Array.from(sidebar.querySelectorAll<HTMLElement>(':scope > .remote-chip, :scope > .sidebar-usage-root, :scope > .sidebar-foot'))
        .map((node) => node.getBoundingClientRect()).filter((rect) => rect.width > 0 && rect.height > 0)
      const top = parts.length ? Math.min(...parts.map((rect) => rect.top)) : box.bottom - 56
      const left = parts.length ? Math.min(...parts.map((rect) => rect.left)) : box.left + 10
      const width = parts.length ? Math.max(...parts.map((rect) => rect.right)) - left : box.width - 20
      const next = { left: Math.round(left), bottom: Math.max(8, Math.round(window.innerHeight - top + 8)), width: Math.max(0, Math.round(width)) }
      setAnchor((current) => current.left === next.left && current.bottom === next.bottom && current.width === next.width ? current : next)
    }
    place()
    window.addEventListener('resize', place)
    const observer = typeof ResizeObserver === 'undefined' || !sidebar ? null : new ResizeObserver(place)
    const watch = () => { if (!sidebar || !observer) return; observer.disconnect(); observer.observe(sidebar); sidebar.querySelectorAll(':scope > .remote-chip, :scope > .sidebar-usage-root, :scope > .sidebar-foot').forEach((node) => observer.observe(node)) }
    watch()
    // The usage meter and the Remote chip come and go: watch the row again when they do.
    const children = typeof MutationObserver === 'undefined' || !sidebar ? null : new MutationObserver(() => { watch(); place() })
    if (sidebar) children?.observe(sidebar, { childList: true })
    return () => { window.removeEventListener('resize', place); observer?.disconnect(); children?.disconnect() }
  }, [])
  return anchor
}

export function CliUpdatesNotice({ onOpenAgents }: { onOpenAgents: () => void }) {
  const [updates, setUpdates] = useState<CliUpdate[]>([])
  const [dismissed, setDismissed] = useState<string | null>(() => readDismissed())
  const [runs, setRuns] = useState<Record<string, RowRun>>({})
  const [running, setRunning] = useState(false)
  const [finish, setFinish] = useState<string | null>(null)
  const runningRef = useRef(false)
  // Names as the run began: a finished row leaves the list before the summary is written.
  const namesRef = useRef<Record<string, string>>({})
  const anchor = useDockAnchor()
  const float = (node: ReactNode) => createPortal(<div className="cli-updates-layer" style={{ left: anchor.left, bottom: anchor.bottom, width: anchor.width || undefined }}>{node}</div>, document.body)

  const load = useCallback(async () => {
    try {
      const reply = await rpc<CliUpdatesReply>('runtime.updates.list')
      setUpdates(Array.isArray(reply?.updates) ? reply.updates.filter((update) => update && typeof update.provider === 'string') : [])
    } catch { /* an older daemon has no update list: show nothing */ }
  }, [])

  useEffect(() => {
    let live = true
    let stop: (() => void) | undefined
    void load()
    void listenForDaemonEvents((event) => {
      if (event.type === 'runtime.updates.changed') { void load(); return }
      if (event.type !== 'runtime.install.changed' || !runningRef.current) return
      const payload = (event.payload ?? {}) as { provider?: string; phase?: string; bytesDone?: number; bytesTotal?: number; line?: string | null }
      const provider = payload.provider
      if (!provider || !payload.phase) return
      setRuns((current) => current[provider] ? { ...current, [provider]: { phase: payload.phase as RowRun['phase'], bytesDone: payload.bytesDone, bytesTotal: payload.bytesTotal, line: typeof payload.line === 'string' ? payload.line : current[provider].line } } : current)
    }).then((unlisten) => { if (live) stop = unlisten; else unlisten() }).catch(() => undefined)
    return () => { live = false; stop?.() }
  }, [load])

  // The run is over when every started row has settled; say how it went once.
  useEffect(() => {
    if (!running) return
    const rows = Object.entries(runs)
    if (rows.length === 0 || rows.some(([, run]) => run.phase === 'queued' || run.phase === 'downloading' || run.phase === 'checking' || run.phase === 'installing')) return
    const name = (provider: string) => namesRef.current[provider] ?? updates.find((update) => update.provider === provider)?.displayName ?? provider
    const done = rows.filter(([, run]) => run.phase === 'done').map(([provider]) => name(provider))
    const failed = rows.filter(([, run]) => run.phase === 'failed').map(([provider]) => name(provider))
    runningRef.current = false
    setRunning(false)
    if (done.length || failed.length) setFinish(finishSentence({ done, failed }))
    void rpc('runtime.updates.check').then(() => load()).catch(() => undefined)
  }, [runs, running, updates, load])

  const updateAll = async () => {
    if (runningRef.current) return
    runningRef.current = true
    namesRef.current = Object.fromEntries(updates.map((update) => [update.provider, update.displayName]))
    setRunning(true)
    setFinish(null)
    setRuns(Object.fromEntries(updates.filter(installable).map((update) => [update.provider, { phase: 'queued' } as RowRun])))
    try {
      const reply = await rpc<InstallAllReply>('runtime.updates.installAll', { confirm: true })
      if (reply?.joined) return
      setRuns((current) => {
        const next = { ...current }
        for (const skip of reply?.skipped ?? []) next[skip.provider] = { phase: 'skipped', reason: skip.reason }
        // A row the daemon did not start and did not skip never ran.
        const started = new Set(reply?.started ?? [])
        for (const provider of Object.keys(next)) if (next[provider].phase === 'queued' && !started.has(provider)) delete next[provider]
        return next
      })
    } catch {
      runningRef.current = false
      setRunning(false)
      setRuns({})
      setFinish('The updates could not be started. Try again.')
    }
  }

  const key = updatesKey(updates)
  const showList = updates.length > 0 && (running || key !== dismissed)
  if (!showList && !finish) return null

  if (!showList && finish) {
    return float(<div className="cli-updates is-finished" role="status" data-cli-updates="finished">
      <span className="cli-updates-finish"><Check size={13} aria-hidden="true" />{finish}</span>
      <button type="button" className="cli-updates-close" aria-label="Dismiss" onClick={() => setFinish(null)}><X size={13} /></button>
    </div>)
  }

  const ready = updates.filter(installable)
  const needsOk = updates.some((update) => update.blocked === 'needs_consent')
  const title = updates.map((update) => `${update.displayName} ${update.installedVersion ?? '?'} → ${update.latestVersion}${blockedReason(update) ? ` (${blockedReason(update)!.toLowerCase()})` : ''}`).join('\n')
  return float(<section className="cli-updates" aria-label="Coding agent updates" data-cli-updates={running ? 'running' : 'available'} title={title}>
    <header className="cli-updates-head">
      <ArrowUpCircle size={14} aria-hidden="true" />
      <strong>{updates.length === 1 ? '1 coding agent update' : `${updates.length} coding agent updates`}</strong>
      {!running && <button type="button" className="cli-updates-close" aria-label="Dismiss until a newer version" title="Hide until a newer version comes out" onClick={() => { writeDismissed(key); setDismissed(key) }}><X size={13} /></button>}
    </header>
    <ul className="cli-updates-list">
      {updates.map((update) => {
        const run = runs[update.provider]
        const percent = run?.phase === 'downloading' && run.bytesTotal ? Math.min(100, Math.floor(((run.bytesDone ?? 0) / run.bytesTotal) * 100)) : null
        return <li key={update.provider} data-cli-update={update.provider}>
          <span className="cli-updates-name"><ProviderLogo provider={update.provider} size={14} /><span>{update.displayName}</span></span>
          {run && run.phase !== 'skipped' && run.phase !== 'done' && run.phase !== 'failed'
            ? <span className="cli-updates-run">{run.phase === 'queued' ? 'Waiting' : run.phase === 'downloading' ? <><UpdateBar percent={percent} />{percent != null && <small>{percent}%</small>}</> : run.phase === 'checking' ? 'Checking…' : 'Installing…'}</span>
            : run?.phase === 'done' ? <span className="cli-updates-run is-done"><Check size={12} aria-hidden="true" />{update.latestVersion}</span>
              : run?.phase === 'failed' ? <span className="cli-updates-run is-failed"><TriangleAlert size={12} aria-hidden="true" />Failed</span>
                : run?.phase === 'skipped' ? <span className="cli-updates-run" title={skippedSentence(run.reason ?? '')}>{skippedWords(run.reason)}</span>
                  : <span className="cli-updates-versions"><span>{update.installedVersion ?? '?'}</span><span aria-hidden="true">→</span><span>{update.latestVersion}</span></span>}
          {!run && blockedReason(update) && <small className="cli-updates-note" title={update.reason ?? undefined}>{blockedReason(update)}</small>}
          {run && (run.phase === 'installing' || run.phase === 'failed') && run.line && <small className="cli-updates-note cli-updates-line" title={run.line}>{run.line}</small>}
        </li>
      })}
    </ul>
    {finish && <p className="cli-updates-finish-line" role="status">{finish}</p>}
    <div className="cli-updates-actions">
      {/* Nothing runs yet, but one asks for the owner's OK: Review is the main action then. */}
      {needsOk && !running && <button type="button" className={ready.length === 0 ? 'primary-button small' : 'ghost-button small'} data-cli-updates-review onClick={onOpenAgents}>Review</button>}
      {(ready.length > 0 || running || !needsOk) && <button type="button" className="primary-button small" data-cli-updates-all disabled={running || ready.length === 0} onClick={() => void updateAll()}>{running ? 'Updating…' : updateButtonLabel(updates)}</button>}
    </div>
  </section>)
}
