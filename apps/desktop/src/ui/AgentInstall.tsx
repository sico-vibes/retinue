// Installing and updating a coding agent from Settings › Providers (22 November
// 2026; design docs/research/cli-install-and-update.md, section 8.8). The daemon
// does the work, windowless (`runtime.install.*`); this card shows what will
// happen before it does, and how far it has got. Consent is bound to what the card
// showed: the version and the first 12 characters of the publisher's digest.
import { useCallback, useEffect, useRef, useState } from 'react'
import { Check, Download, ExternalLink, RefreshCw, TriangleAlert } from 'lucide-react'
import { listenForDaemonEvents, rpc } from '../tauri'
import { useDialogAccessibility, useDialogEntered } from './dialogFocus'
import { openSafeLink } from './openSafeLink'
import { ProviderLogo, providerBrand } from './providerBrand'
import { Button, Switch } from './parts'
import { useSecondClock } from './LimitLine'
import './agentInstall.css'

/** Every coding agent the daemon's install table knows; the rest have no button. */
export const INSTALL_PROVIDERS = ['claude', 'codex', 'opencode', 'antigravity', 'grok'] as const

export interface InstallPlan {
  provider: string
  displayName: string
  mode: 'adopt' | 'manage' | 'link'
  version: string | null
  sourceHost: string | null
  bytes: number | null
  digestPrefix: string | null
  digestAlgorithm: string | null
  target: string
  freeBytes: number | null
  runsTurn: boolean
  supported: boolean
  reason: string | null
  page: string
  owner: string | null
  installed: { version: string | null; digestPrefix: string | null; damaged: boolean }
  autoUpdate: boolean
}

export interface InstallJob {
  jobId: string
  provider: string
  mode: string
  phase: 'downloading' | 'checking' | 'installing' | 'done' | 'failed' | 'cancelled'
  version: string | null
  bytesDone: number
  bytesTotal: number
  line: string | null
  error: string | null
  /** From the daemon of 29 December 2026 on; an older one leaves them out and the card counts from what it sees change. */
  startedAt?: string | null
  phaseStartedAt?: string | null
  lastActivityAt?: string | null
  percent?: number | null
  bytesPerSecond?: number | null
  stalled?: boolean
  log?: string[]
}

export const finished = (job: Pick<InstallJob, 'phase'> | null) => !!job && (job.phase === 'done' || job.phase === 'failed' || job.phase === 'cancelled')

export function megabytes(bytes: number): string {
  if (bytes >= 1_000_000_000) return `${(bytes / 1_000_000_000).toFixed(1)} GB`
  return `${Math.max(bytes > 0 ? 1 : 0, Math.round(bytes / 1_000_000))} MB`
}

/** The one line a job shows, in the phases the daemon reports. */
export function jobLine(job: InstallJob): string {
  if (job.phase === 'downloading') {
    if (job.bytesTotal > 0) return `Downloading ${Math.min(100, Math.floor((job.bytesDone / job.bytesTotal) * 100))}% · ${megabytes(job.bytesDone)} of ${megabytes(job.bytesTotal)}`
    return job.bytesDone > 0 ? `Downloading · ${megabytes(job.bytesDone)}` : 'Downloading'
  }
  if (job.phase === 'checking') return 'Checking the download'
  if (job.phase === 'installing') return 'Installing'
  if (job.phase === 'done') return job.version ? `Done · ${job.version}` : 'Done'
  return job.error ?? (job.phase === 'cancelled' ? 'The install was cancelled. Nothing was changed.' : 'The install failed.')
}

/** Nothing new for this long reads as stuck, when the daemon does not say so itself. */
export const STALE_AFTER_MS = 45_000

/** "8s", "2m 05s": how long, in the shortest honest form. */
export function elapsed(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000))
  if (total < 60) return `${total}s`
  const minutes = Math.floor(total / 60)
  return minutes < 60 ? `${minutes}m ${String(total % 60).padStart(2, '0')}s` : `${Math.floor(minutes / 60)}h ${String(minutes % 60).padStart(2, '0')}m`
}

/**
 * Whether a job is moving, in words (owner, 29 December 2026: "show real time progress so I know if they stale or not").
 * `seenAt` is when this window last saw the job change, for a daemon that does not send `lastActivityAt`.
 */
export type LiveProgress = Partial<Pick<InstallJob, 'startedAt' | 'lastActivityAt' | 'percent' | 'bytesPerSecond' | 'stalled' | 'log'>>

export const speedText = (bytesPerSecond: number) => `${bytesPerSecond >= 1_000_000 ? `${(bytesPerSecond / 1_000_000).toFixed(1)} MB` : `${Math.round(bytesPerSecond / 1000)} KB`}/s`

/**
 * The same, on one short line for a row in a list or a form: "1m 05s · 3.4 MB/s", or for how long nothing has moved. The
 * clock lives here, so a second passing redraws only these words.
 */
export function ProgressPulse({ job, className }: { job: LiveProgress; className?: string }) {
  const now = useSecondClock(true)
  const [mounted] = useState(() => Date.now())
  const quiet = Math.max(0, now - (Date.parse(job.lastActivityAt ?? '') || mounted))
  // An older daemon sends no times at all: how long it has run is still true, and nothing is said about being stuck.
  const stale = job.stalled ?? (!!job.lastActivityAt && quiet >= STALE_AFTER_MS)
  const speed = !stale && job.bytesPerSecond ? speedText(job.bytesPerSecond) : null
  const text = stale ? `Nothing new for ${elapsed(quiet)}. It may be stuck.` : [elapsed(now - (Date.parse(job.startedAt ?? '') || mounted)), speed].filter(Boolean).join(' · ')
  return <span className={['progress-pulse', className, stale ? 'is-stale' : ''].filter(Boolean).join(' ')}>{text}</span>
}

export function jobPulse(job: InstallJob, now: number, startedAt: number, seenAt: number): { text: string; stale: boolean } {
  const started = Date.parse(job.startedAt ?? '') || startedAt
  const active = Date.parse(job.lastActivityAt ?? '') || seenAt
  const quiet = Math.max(0, now - active)
  const stale = job.stalled ?? quiet >= STALE_AFTER_MS
  const speed = job.phase === 'downloading' && !stale && job.bytesPerSecond ? speedText(job.bytesPerSecond) : null
  const last = stale ? `Nothing new for ${elapsed(quiet)}. It may be stuck.` : quiet < 3000 ? 'Active now' : `Last activity ${elapsed(quiet)} ago`
  return { text: [`${elapsed(now - started)} so far`, speed, last].filter(Boolean).join(' · '), stale }
}

/** Who owns the owner's own copy, in words. */
export function ownerWords(owner: string | null): string {
  if (owner === 'npm') return 'npm'
  if (owner === 'pnpm') return 'pnpm'
  if (owner === 'bun') return 'bun'
  if (owner === 'yarn') return 'yarn'
  if (owner === 'volta') return 'Volta'
  if (owner === 'winget') return 'WinGet'
  if (owner === 'own') return 'its own updater'
  if (owner === 'system') return 'a system-wide package manager'
  return 'its installer'
}

/** What the card says will happen. Never a guess: an unknown size or digest is left out, not shown as zero. */
export function planSentences(plan: InstallPlan): string[] {
  const lines: string[] = []
  if (plan.mode === 'adopt') {
    lines.push(`Retinue updates your own copy${plan.version ? ` to ${plan.version}` : ''} with ${ownerWords(plan.owner)}${plan.sourceHost ? `, from ${plan.sourceHost}` : ''}. No window opens.`)
    if (plan.runsTurn) lines.push('A bot is using it now. Try again when its turn has finished.')
    return lines
  }
  if (plan.mode === 'manage') {
    lines.push(`Retinue downloads ${plan.displayName}${plan.version ? ` ${plan.version}` : ''}${plan.sourceHost ? ` from ${plan.sourceHost}` : ''}${plan.bytes ? ` (${megabytes(plan.bytes)})` : ''} and checks it against the publisher's checksum before anything runs.`)
    lines.push('It goes in Retinue\'s own folder. Your PATH and any copy you installed yourself are not changed.')
    if (plan.installed.damaged) lines.push('Retinue\'s copy is damaged. Installing replaces it.')
    else if (plan.installed.version) lines.push(`Retinue's copy is ${plan.installed.version} now. It is kept for one "go back" until the next install.`)
    if (plan.runsTurn) lines.push('A bot is using it now. The new version takes effect after this turn.')
  }
  return lines
}

/** What the keep-up-to-date switch does, in one line. */
export function autoUpdateLine(plan: Pick<InstallPlan, 'autoUpdate' | 'sourceHost' | 'mode'>): string {
  const from = plan.sourceHost ? ` from ${plan.sourceHost}` : ''
  const turn = plan.mode === 'adopt' ? 'never while a bot is using it' : 'and a bot that is working keeps its version until its turn ends'
  const what = plan.mode === 'adopt' ? 'your own copy' : "Retinue's copy"
  return `After your first install or update here, Retinue checks every six hours and updates ${what}${from} on its own, ${turn}. A different source still asks you first.`
}

/** A running or finished job. The clock lives here, so a second passing redraws only this card. */
export function InstallProgress({ job }: { job: InstallJob }) {
  const running = !finished(job)
  const now = useSecondClock(running)
  const [startedAt] = useState(() => Date.now())
  const seen = useRef({ key: '', at: startedAt })
  const key = [job.phase, job.bytesDone, job.line, job.log?.length].join('|')
  if (seen.current.key !== key) seen.current = { key, at: Date.now() }
  const [open, setOpen] = useState(false)
  const pulse = running ? jobPulse(job, now, startedAt, seen.current.at) : null
  const share = job.percent ?? (job.phase === 'downloading' && job.bytesTotal > 0 ? (job.bytesDone / job.bytesTotal) * 100 : null)
  const log = job.log ?? []
  return <div className={`agent-install-job${job.phase === 'failed' ? ' failed' : ''}${pulse?.stale ? ' stale' : ''}`}>
    {job.phase === 'done' ? <Check size={15} aria-hidden="true" /> : job.phase === 'failed' || job.phase === 'cancelled' || pulse?.stale ? <TriangleAlert size={15} aria-hidden="true" /> : <RefreshCw size={15} className="spinning" aria-hidden="true" />}
    {/* While the owner's own installer runs, its latest line shows under "Installing", as in T3 Code. */}
    <span><span role="status">{jobLine(job)}</span>{(job.phase === 'failed' || job.phase === 'installing') && job.line ? <small className="agent-install-line" title={job.line}>{job.line}</small> : null}{pulse && <small className="agent-install-pulse">{pulse.text}</small>}</span>
    {running && share !== null && <div className="agent-install-bar" role="progressbar" aria-label="Progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(Math.min(100, share))}><i style={{ width: `${Math.min(100, share)}%` }} /></div>}
    {log.length > 1 && <div className="agent-install-log"><button type="button" className="queue-link" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? 'Hide output' : 'Show output'}</button>{open && <pre>{log.join('\n')}</pre>}</div>}
  </div>
}

const message = (error: unknown, fallback: string) => error instanceof Error && error.message ? error.message : fallback

export function AgentInstallDialog({ provider, found, onClose, onChanged }: { provider: string; found: boolean; onClose: () => void; onChanged: () => void }) {
  const [plan, setPlan] = useState<InstallPlan | null>(null)
  const [job, setJob] = useState<InstallJob | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [removing, setRemoving] = useState(false)
  const running = !!job && !finished(job)
  const entered = useDialogEntered()
  const { ref, close } = useDialogAccessibility(onClose, () => !busy)

  const loadPlan = useCallback(async () => {
    setError(null)
    try { setPlan((await rpc<{ plan: InstallPlan }>('runtime.install.plan', { provider })).plan) } catch (reason) { setError(message(reason, 'The publisher\'s release could not be read. Check the connection and try again.')) }
  }, [provider])
  useEffect(() => { void loadPlan() }, [loadPlan])

  const readJob = useCallback(async (jobId: string) => {
    try {
      const next = (await rpc<{ job: InstallJob }>('runtime.install.status', { jobId })).job
      setJob(next)
      if (next.phase === 'done') onChanged()
    } catch { /* the next event or tick tries again */ }
  }, [onChanged])

  useEffect(() => {
    if (!job || finished(job)) return
    const jobId = job.jobId
    let stop: (() => void) | null = null
    let live = true
    void listenForDaemonEvents((event) => { if (event.type === 'runtime.install.changed' && (event.payload as { provider?: string } | undefined)?.provider === provider) void readJob(jobId) }).then((unlisten) => { if (live) stop = unlisten; else unlisten() }).catch(() => undefined)
    const tick = window.setInterval(() => void readJob(jobId), 1500)
    return () => { live = false; stop?.(); window.clearInterval(tick) }
  }, [job?.jobId, job && finished(job), provider, readJob]) // eslint-disable-line react-hooks/exhaustive-deps

  const install = async () => {
    if (!plan) return
    setBusy(true); setError(null)
    try {
      const reply = await rpc<{ jobId: string; version?: string }>('runtime.install', { provider, confirm: true, version: plan.version, digestPrefix: plan.digestPrefix })
      setJob({ jobId: reply.jobId, provider, mode: plan.mode, phase: 'downloading', version: reply.version ?? plan.version, bytesDone: 0, bytesTotal: plan.bytes ?? 0, line: null, error: null })
      void readJob(reply.jobId)
    } catch (reason) {
      const text = message(reason, 'The install could not start.')
      setError(text)
      if (/plan changed/i.test(text)) void loadPlan()
    } finally { setBusy(false) }
  }

  const cancel = async () => { if (job) await rpc('runtime.install.cancel', { jobId: job.jobId }).catch(() => undefined) }

  const switchMode = async (mode: 'adopt' | 'manage') => {
    setBusy(true); setError(null); setPlan(null)
    try { await rpc('settings.set', { key: `agents.${provider}.mode`, value: mode }) } catch (reason) { setError(message(reason, 'That choice could not be saved.')) }
    await loadPlan()
    setBusy(false)
  }

  const keepUpToDate = async (on: boolean) => {
    if (!plan) return
    setBusy(true); setError(null)
    try {
      await rpc('settings.set', { key: `agents.${provider}.autoUpdate`, value: on })
      setPlan({ ...plan, autoUpdate: on })
    } catch (reason) { setError(message(reason, 'That choice could not be saved.')) } finally { setBusy(false) }
  }

  const remove = async () => {
    setBusy(true); setError(null)
    try {
      await rpc('runtime.install.remove', { provider, confirm: true })
      setRemoving(false)
      onChanged()
      await loadPlan()
    } catch (reason) { setError(message(reason, 'Retinue\'s copy could not be removed.')) } finally { setBusy(false) }
  }

  const name = plan?.displayName ?? providerBrand(provider).name
  const verb = plan?.mode === 'adopt' || found ? 'Update' : 'Install'
  const blocked = !plan || !plan.supported || !plan.version || (plan.mode === 'adopt' && plan.runsTurn)
  return <div className={`sheet-backdrop blob-dialog-backdrop agent-install-backdrop ${entered ? 'is-entered' : ''}`}>
    <section ref={ref as React.RefObject<HTMLElement>} className="blob-dialog agent-install" role="dialog" aria-modal="true" aria-labelledby="agent-install-title" tabIndex={-1}>
      <h2 id="agent-install-title"><ProviderLogo provider={provider} size={18} />{verb} {name}</h2>
      {!plan && !error && <p className="agent-install-note" role="status">Asking the publisher for the latest release…</p>}
      {plan && !job && <>
        {!plan.supported && <p className="agent-install-note">{plan.reason ?? 'Retinue cannot install this coding agent here.'}</p>}
        {plan.supported && planSentences(plan).map((line) => <p key={line} className="agent-install-note">{line}</p>)}
        {plan.supported && plan.mode === 'manage' && <dl className="agent-install-facts">
          {plan.version && <><dt>Version</dt><dd>{plan.version}</dd></>}
          {plan.sourceHost && <><dt>From</dt><dd>{plan.sourceHost}</dd></>}
          {plan.bytes ? <><dt>Size</dt><dd>{megabytes(plan.bytes)}{plan.freeBytes ? ` · ${megabytes(plan.freeBytes)} free` : ''}</dd></> : null}
          {plan.digestPrefix && <><dt>Checksum</dt><dd><code>{plan.digestAlgorithm ? `${plan.digestAlgorithm} ` : ''}{plan.digestPrefix}…</code></dd></>}
          <dt>Folder</dt><dd className="agent-install-path" title={plan.target}>{plan.target}</dd>
        </dl>}
        {plan.supported && plan.mode !== 'link' && <div className="agent-install-auto">
          <span><strong>Keep {name} up to date</strong><small>{autoUpdateLine(plan)}</small></span>
          <Switch label={`Keep ${name} up to date`} checked={plan.autoUpdate} disabled={busy} onSave={(next) => keepUpToDate(next)} />
        </div>}
        <div className="agent-install-switch">
          {plan.mode === 'adopt' && <button type="button" className="queue-link" disabled={busy} onClick={() => void switchMode('manage')}>Use a copy Retinue keeps instead</button>}
          {plan.mode === 'manage' && found && <button type="button" className="queue-link" disabled={busy} onClick={() => void switchMode('adopt')}>Update my own copy instead</button>}
          {plan.installed.version && !removing && <button type="button" className="queue-link" disabled={busy} onClick={() => setRemoving(true)}>Remove Retinue's copy</button>}
        </div>
        {removing && <div className="agent-install-confirm" role="group" aria-label="Remove Retinue's copy">
          <span>Remove Retinue's copy of {name}? Employees on it stop working until it is installed again. A copy you installed yourself is not touched.</span>
          <Button size="s" disabled={busy} onClick={() => setRemoving(false)}>Keep it</Button>
          <Button tone="danger" size="s" disabled={busy} onClick={() => void remove()}>Remove</Button>
        </div>}
      </>}
      {job && <InstallProgress key={job.jobId} job={job} />}
      {error && <p className="agent-install-error" role="alert">{error}</p>}
      <div className="blob-dialog-actions">
        {plan && !plan.supported && !job && <button type="button" className="secondary-button" onClick={() => void openSafeLink(plan.page)}><ExternalLink size={14} aria-hidden="true" />Open the install page</button>}
        {running ? <button type="button" className="secondary-button" onClick={() => void cancel()}>Stop</button> : <button type="button" className="secondary-button" disabled={busy} onClick={close}>{job && finished(job) ? 'Close' : 'Cancel'}</button>}
        {!job && plan?.supported && <button type="button" className="primary-button" disabled={busy || blocked} onClick={() => void install()}><Download size={14} aria-hidden="true" />{plan.version ? verb === 'Update' ? `Update to ${plan.version}` : `Install ${plan.version}` : verb}</button>}
        {job && (job.phase === 'failed' || job.phase === 'cancelled') && <button type="button" className="primary-button" onClick={() => { setJob(null); void loadPlan() }}>Try again</button>}
      </div>
    </section>
  </div>
}
