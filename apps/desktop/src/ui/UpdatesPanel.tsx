import { useCallback, useEffect, useRef, useState } from 'react'
import { Check, LoaderCircle, RefreshCw, RotateCw } from 'lucide-react'
import { RowCopy } from './SettingsParts'
import {
  AUTO_DOWNLOAD_HINT, AUTO_DOWNLOAD_LABEL,
  BETA_CHANNEL_EXPLANATION, CHECKING_UPDATES_MESSAGE, updaterOff, updaterOffMessage, IDLE_UPDATE_PHASE, NO_STABLE_RELEASE_MESSAGE,
  STABLE_CHANNEL_EXPLANATION, UP_TO_DATE_MESSAGE, UPDATE_FAILED_MESSAGE,
  BADGE_RESTART_LABEL, BADGE_RESTARTING_LABEL, cleanReleaseNotes, countInstallAffectedSessions, describeDownloadedBytes, describeUpdatePhase, describeUpdateProgress, displayUpdateFailure, formatUpdateTimestamp, INSTALLING_RESTART_MESSAGE,
  parseUpdateChannel, updateErrorMessage,
  type UpdateChannel, type UpdateInfo, type UpdatePhaseState, type UpdateProgress, type UpdatesState,
} from '../updatesContract'
import { listenForUpdateProgress, listenForUpdateState, updatesCheck, updatesGetState, updatesInstall, updatesPhase, updatesSetPreferences } from '../tauri'
import { UpdateDialog } from './UpdateDialog'
import { Select } from './Select'
import { SafeMarkdown } from './SafeMarkdown'
import { openSafeLink } from './openSafeLink'
import { updatePercent } from '../updatesContract'

type CheckKind = 'idle' | 'checking' | 'up_to_date' | 'available' | 'no_stable_release' | 'error'

export function UpdatesPanel({ sessions = [], permissions = [] }: {
  sessions?: readonly { id?: string; state?: string | null }[]
  permissions?: readonly { sessionId?: string; status?: unknown }[]
}) {
  const [state, setState] = useState<UpdatesState | null>(null)
  const [loaded, setLoaded] = useState(false)
  const [loadFailed, setLoadFailed] = useState(false)
  const [checkKind, setCheckKind] = useState<CheckKind>('idle')
  const [statusText, setStatusText] = useState('')
  const [offer, setOffer] = useState<UpdateInfo | null>(null)
  const [progress, setProgress] = useState<UpdateProgress | null>(null)
  const [installing, setInstalling] = useState(false)
  const [confirming, setConfirming] = useState(false)
  const [saving, setSaving] = useState(false)
  const [phase, setPhase] = useState<UpdatePhaseState>(IDLE_UPDATE_PHASE)
  const installingRef = useRef(false)
  const reducedMotion = usePrefersReducedMotion()

  const applyState = useCallback((next: UpdatesState) => {
    setState(next)
    setOffer(updaterOff(next) ? null : next.available)
    if (updaterOff(next)) {
      setCheckKind('idle')
      setStatusText(updaterOffMessage(next))
      return
    }
    if (next.available) {
      setCheckKind('available')
      setStatusText('')
    }
  }, [])

  const load = useCallback(async () => {
    setLoadFailed(false)
    try {
      const next = await updatesGetState()
      if (!next) {
        setState(null)
        setOffer(null)
        setLoadFailed(true)
        setStatusText(UPDATE_FAILED_MESSAGE)
        return
      }
      applyState(next)
    } catch (reason) {
      setLoadFailed(true)
      setStatusText(displayUpdateFailure(reason))
    } finally {
      setLoaded(true)
    }
  }, [applyState])

  useEffect(() => { void load() }, [load])

  useEffect(() => {
    if (!installing || !progress) return
    setStatusText(describeUpdateProgress(progress).label)
  }, [installing, progress])

  useEffect(() => {
    if (typeof listenForUpdateProgress !== 'function') return
    let cancelled = false
    let unlisten: (() => void) | undefined
    void listenForUpdateProgress((next) => { if (!cancelled && installingRef.current) setProgress(next) })
      .then((stop) => { if (cancelled) stop(); else unlisten = stop })
      .catch(() => undefined)
    return () => { cancelled = true; unlisten?.() }
  }, [])

  // The badge's background download/ready/error phases are mirrored here.
  useEffect(() => {
    let cancelled = false
    let unlisten: (() => void) | undefined
    void (async () => {
      try {
        if (typeof updatesPhase === 'function') {
          const initial = await updatesPhase()
          if (!cancelled && initial) setPhase(initial)
        }
      } catch { /* the updater bridge may be absent */ }
      try {
        if (typeof listenForUpdateState === 'function') {
          unlisten = await listenForUpdateState((next) => { if (!cancelled) setPhase(next) })
        }
      } catch { /* tests and preview can omit the listener */ }
    })()
    return () => { cancelled = true; unlisten?.() }
  }, [])

  useEffect(() => {
    if (installing || phase.phase !== 'error') return
    setStatusText(describeUpdatePhase(phase).label)
  }, [phase, installing])

  const devBuild = updaterOff(state)
  // The background download (the top-bar badge's phase) and an install started
  // here both drive the card, so it never offers a second download of the same
  // version while one is running, and offers a restart once it is downloaded.
  const backgroundDownloading = !installing && phase.phase === 'downloading'
  const downloaded = !installing && phase.phase === 'ready'
  const cardVersion = offer?.version ?? (phase.phase === 'downloading' || phase.phase === 'ready' || phase.phase === 'installing' ? phase.version : null)
  const cardNotes = cleanReleaseNotes(offer?.notes)
  const barProgress = shownProgressOf(progress, installing) ?? (backgroundDownloading ? { percent: updatePercent(phase.downloadedBytes ?? 0, phase.totalBytes), downloadedBytes: phase.downloadedBytes ?? 0, totalBytes: phase.totalBytes, phase: 'downloading' as const } : null)
  const controlsDisabled = devBuild || installing || saving || !loaded
  const channel = state?.channel ?? 'beta'
  const shownProgress = barProgress
  const lastChecked = formatUpdateTimestamp(state?.lastCheckedAt ?? null) ?? 'Not checked yet'
  const version = state?.currentVersion?.trim() || 'Unknown'
  // The button carries the check's state (owner, 13 December 2026): it turns while checking and then says
  // what it found; only a failure still needs a line of its own under the row.
  const checkLabel = checkKind === 'checking' ? 'Checking…' : checkKind === 'error' || loadFailed ? 'Retry' : checkKind === 'up_to_date' ? 'Up to date' : checkKind === 'no_stable_release' ? 'No stable release yet' : 'Check now'
  const CheckIcon = checkKind === 'checking' ? LoaderCircle : checkKind === 'up_to_date' ? Check : RefreshCw
  const statusInButton = checkKind === 'checking' || checkKind === 'up_to_date' || checkKind === 'no_stable_release'

  const runCheck = async () => {
    if (devBuild || installingRef.current) return
    setCheckKind('checking')
    setStatusText(CHECKING_UPDATES_MESSAGE)
    setLoadFailed(false)
    try {
      const result = await updatesCheck()
      setState((current) => current ? { ...current, lastCheckedAt: result.checkedAt || current.lastCheckedAt } : current)
      if (result.status === 'up_to_date') {
        setOffer(null)
        setCheckKind('up_to_date')
        setStatusText(UP_TO_DATE_MESSAGE)
        return
      }
      if (result.status === 'no_stable_release') {
        setOffer(null)
        setCheckKind('no_stable_release')
        setStatusText(NO_STABLE_RELEASE_MESSAGE)
        return
      }
      if (result.status === 'available' && result.update) {
        setOffer(result.update)
        setCheckKind('available')
        setStatusText('')
        return
      }
      setCheckKind('error')
      setStatusText(updateErrorMessage(result.error))
    } catch (reason) {
      setCheckKind('error')
      setStatusText(displayUpdateFailure(reason))
    }
  }

  const persist = async (patch: { channel?: UpdateChannel; autoCheck?: boolean }) => {
    if (!state || devBuild || installingRef.current) return
    setSaving(true)
    try {
      const next = await updatesSetPreferences(patch)
      applyState(next)
      if (!updaterOff(next) && !next.available) {
        setCheckKind('idle')
        setStatusText('')
      }
    } catch (reason) {
      setCheckKind('error')
      setStatusText(displayUpdateFailure(reason))
    } finally {
      setSaving(false)
    }
  }

  // Every install asks once in the update dialog, which then shows it running (owner, 3 December 2026).
  const beginInstall = () => {
    if (devBuild || installingRef.current || !offer) return
    setConfirming(true)
  }

  const runInstall = async () => {
    if (installingRef.current) return
    installingRef.current = true
    setInstalling(true)
    setProgress({ phase: 'downloading', downloadedBytes: 0, totalBytes: null })
    try {
      await updatesInstall()
      setProgress((current) => current?.phase === 'installing' ? current : { phase: 'installing', downloadedBytes: current?.downloadedBytes ?? 0, totalBytes: current?.totalBytes ?? null })
    } catch (reason) {
      installingRef.current = false
      setInstalling(false)
      setProgress(null)
      setCheckKind('error')
      setStatusText(displayUpdateFailure(reason))
      throw reason
    }
  }

  return <section className="settings-group" data-settings-section="updates" aria-labelledby="settings-updates-title">
    <div className="settings-group-head"><h3 id="settings-updates-title">Updates</h3></div>
    <div className="settings-card">
      {devBuild && state && <p className="update-dev-note">{updaterOffMessage(state)}</p>}
      <div className="settings-row update-summary">
        <span className="settings-row-copy">
          <strong>Current version <span data-update-version>{loaded ? version : '…'}</span></strong>
          <small>{state && lastChecked !== 'Not checked yet' ? <>Last checked <span data-update-last-checked>{lastChecked}</span></> : <span data-update-last-checked>Not checked yet</span>}</small>
        </span>
        <span className="settings-row-control">
          <button type="button" className={`secondary-button small update-check-button is-${checkKind}`} data-update-check disabled={controlsDisabled || checkKind === 'checking'} title={checkKind === 'up_to_date' || checkKind === 'no_stable_release' ? 'Check again' : undefined} onClick={() => { if (!state) void load(); else void runCheck() }}><CheckIcon size={13} className={checkKind === 'checking' ? 'spinning' : undefined} aria-hidden="true" />{checkLabel}</button>
        </span>
      </div>
      {statusText && statusInButton && <p className="sr-only" role="status" aria-live="polite" aria-busy={checkKind === 'checking'} data-update-status>{statusText}</p>}
      {statusText && !statusInButton && <div className="update-results">
        <p className="update-status" role="status" aria-live="polite" aria-busy={checkKind === 'checking' || installing} data-update-status>{statusText}</p>
      </div>}
      {!statusText && <p className="sr-only" role="status" aria-live="polite" data-update-status />}
      {cardVersion && !devBuild && <article className="update-card" data-update-offer>
        <header className="update-card-head">
          <span className="update-card-title">
            <strong>Update {cardVersion} is available</strong>
            <small>{cardStateLine({ installing: installing || phase.phase === 'installing', downloading: backgroundDownloading || (installing && progress?.phase === 'downloading'), downloaded, published: formatUpdateTimestamp(offer?.pubDate ?? null) })}</small>
          </span>
          {installing || phase.phase === 'installing'
            ? <button type="button" className="primary-button small update-card-action" disabled><RotateCw size={13} className="update-badge-spin" aria-hidden="true" />{BADGE_RESTARTING_LABEL}</button>
            : downloaded
              ? <button type="button" className="primary-button small update-card-action" data-update-restart onClick={beginInstall}><RotateCw size={13} aria-hidden="true" />{BADGE_RESTART_LABEL}</button>
              : backgroundDownloading ? null
                : offer && <button type="button" className="primary-button small update-card-action" aria-label="Install and restart" onClick={beginInstall}>Install and restart</button>}
        </header>
        {shownProgress && <div className="update-card-progress">
          <div className={`update-progress${shownProgress.percent == null && !reducedMotion ? ' is-indeterminate' : ''}${reducedMotion ? ' is-reduced-motion' : ''}`} role="progressbar" aria-label={shownProgress.phase === 'installing' ? 'Installing update' : 'Downloading update'} aria-valuemin={0} {...(shownProgress.percent == null ? {} : { 'aria-valuemax': 100, 'aria-valuenow': shownProgress.percent })}>
            <span style={shownProgress.percent == null ? undefined : { width: `${shownProgress.percent}%` }} />
          </div>
          <span className="update-card-bytes"><span>{describeDownloadedBytes(shownProgress.downloadedBytes, shownProgress.totalBytes)}</span>{shownProgress.percent != null && <span>{shownProgress.percent}%</span>}</span>
        </div>}
        {cardNotes && <div className="update-card-notes"><SafeMarkdown text={cardNotes} onOpenLink={(url) => void openSafeLink(url)} /></div>}
      </article>}
      <div className="settings-row">
        <RowCopy label="Channel" hint={channel === 'stable' ? STABLE_CHANNEL_EXPLANATION : BETA_CHANNEL_EXPLANATION} hintId="update-channel-hint" />
        <span className="settings-row-control">
          <Select ariaLabel="Update channel" describedBy="update-channel-hint" variant="muted" value={channel} disabled={controlsDisabled || !state} onChange={(value) => { const next = parseUpdateChannel(value); if (next) void persist({ channel: next }) }} options={[{ value: 'stable', label: 'Stable' }, { value: 'beta', label: 'Beta' }]} />
        </span>
      </div>
      <div className="settings-row">
        <RowCopy label={AUTO_DOWNLOAD_LABEL} hint={AUTO_DOWNLOAD_HINT} />
        <span className="settings-row-control"><button type="button" className={`toggle ${state?.autoCheck !== false ? 'on' : ''}`} role="switch" aria-label={AUTO_DOWNLOAD_LABEL} aria-checked={state?.autoCheck !== false} disabled={controlsDisabled || !state} onClick={() => void persist({ autoCheck: state?.autoCheck === false })}><i /></button></span>
      </div>
    </div>
    {confirming && <UpdateDialog version={offer?.version ?? phase.version ?? null} affected={countInstallAffectedSessions(sessions, permissions)} start={runInstall} onClose={() => setConfirming(false)} />}
  </section>
}

function shownProgressOf(progress: UpdateProgress | null, installing: boolean) {
  if (!progress || !installing) return null
  return { ...progress, percent: describeUpdateProgress(progress).percent }
}

function cardStateLine({ installing, downloading, downloaded, published }: { installing: boolean; downloading: boolean; downloaded: boolean; published: string | null }) {
  if (installing) return INSTALLING_RESTART_MESSAGE
  if (downloading) return 'Downloading in the background.'
  if (downloaded) return 'Downloaded. Restart Retinue to finish.'
  return published ? `Published ${published}` : 'Ready to download'
}

function usePrefersReducedMotion() {
  const [reduced, setReduced] = useState(() => prefersReducedMotion())
  useEffect(() => {
    const query = window.matchMedia?.('(prefers-reduced-motion: reduce)')
    if (!query) return
    const apply = () => setReduced(query.matches)
    apply()
    query.addEventListener?.('change', apply)
    return () => query.removeEventListener?.('change', apply)
  }, [])
  return reduced
}

function prefersReducedMotion() {
  try { return window.matchMedia('(prefers-reduced-motion: reduce)').matches } catch { return false }
}
