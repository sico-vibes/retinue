// The update dialog (owner, 3 December 2026, after Codex): clicking "Restart to update"
// asks once, then the same dialog shows the update running until Retinue closes. The
// installer runs without a window (quiet mode, docs/research/updater-installer-2026-12),
// so this dialog is the only thing the owner sees before Retinue reopens on its own.
import { useEffect, useRef, useState } from 'react'
import { Check, Download, RotateCw } from 'lucide-react'
import {
  BADGE_INSTALL_LABEL, INSTALLED_REOPEN_MESSAGE, UPDATE_DIALOG_QUIT_LINE, UPDATE_DIALOG_REOPEN_LINE, describeUpdateProgress, displayUpdateFailure, installImpactCopy,
  type UpdatePhaseState, type UpdateProgress,
} from '../updatesContract'
import { usePlatform } from '../transport/platform'
import { useDialogAccessibility } from './dialogFocus'
import { updateReopens } from './platformCopy'
import { UpdateBar } from './updatePhase'

type DialogBridge = {
  listenForUpdateProgress?: (handler: (progress: UpdateProgress) => void) => Promise<() => void>
  listenForUpdateState?: (handler: (state: UpdatePhaseState) => void) => Promise<() => void>
}

async function bridge(): Promise<DialogBridge> {
  try { return (await import('../tauri')) as DialogBridge } catch { return {} }
}

export type UpdateDialogStage = 'confirm' | 'updating' | 'installed' | 'failed'

/** What the updating view says: the download with its percent, then installing. */
export function updatingLine(progress: UpdateProgress | null, version: string | null): { text: string; percent: number | null } {
  const name = version ? `Retinue ${version}` : 'the update'
  if (!progress) return { text: `Getting ${name} ready…`, percent: null }
  if (progress.phase === 'installing') return { text: `Installing ${name}…`, percent: null }
  const { percent } = describeUpdateProgress(progress)
  return { text: `Downloading ${name}…`, percent }
}

/** The update only moves forward: once installing, a late download event is ignored. */
export function forwardOnly(current: UpdateProgress | null, next: UpdateProgress): UpdateProgress {
  return current?.phase === 'installing' && next.phase !== 'installing' ? current : next
}

export function UpdateDialog({ version, affected, start, onClose, initialStage = 'confirm' }: {
  version: string | null
  /** Conversations that are running or waiting for approval; they stop when Retinue closes. */
  affected: number
  /** Starts the install. On Windows it never resolves: the process exits and the installer reopens Retinue. */
  start: () => Promise<void>
  onClose: () => void
  /** Preview only: open on a later stage. */
  initialStage?: UpdateDialogStage
}) {
  const [stage, setStage] = useState<UpdateDialogStage>(initialStage)
  const [progress, setProgress] = useState<UpdateProgress | null>(null)
  const [failure, setFailure] = useState<string | null>(null)
  const sent = useRef(false)
  const reopens = updateReopens(usePlatform().os)
  // Escape and the backdrop close only while nothing is running.
  const { ref, close } = useDialogAccessibility(onClose, () => stage !== 'updating')

  useEffect(() => {
    if (stage !== 'updating') return
    let live = true
    const stops: Array<() => void> = []
    void (async () => {
      const api = await bridge()
      try {
        const stopProgress = await api.listenForUpdateProgress?.((next) => { if (live) setProgress((current) => forwardOnly(current, next)) })
        if (stopProgress) { if (live) stops.push(stopProgress); else stopProgress() }
        const stopState = await api.listenForUpdateState?.((next) => {
          if (!live) return
          if (next.phase === 'installing') setProgress((current) => ({ phase: 'installing', downloadedBytes: current?.downloadedBytes ?? 0, totalBytes: current?.totalBytes ?? null }))
        })
        if (stopState) { if (live) stops.push(stopState); else stopState() }
      } catch { /* the bar stays indeterminate */ }
    })()
    return () => { live = false; for (const stop of stops) stop() }
  }, [stage])

  const confirm = async () => {
    if (sent.current) return
    sent.current = true
    setStage('updating')
    try {
      await start()
      // Linux returns here with the new file in place and this version still running.
      if (!reopens) { setStage('installed'); return }
      setProgress((current) => ({ phase: 'installing', downloadedBytes: current?.downloadedBytes ?? 0, totalBytes: current?.totalBytes ?? null }))
    } catch (reason) {
      sent.current = false
      setFailure(displayUpdateFailure(reason))
      setStage('failed')
    }
  }

  const line = updatingLine(progress, version)

  return <div className="sheet-backdrop update-confirm-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget && stage !== 'updating') close() }}>
    <section ref={ref} className="blob-dialog update-dialog" role="dialog" aria-modal="true" aria-labelledby="update-dialog-title" aria-describedby="update-dialog-body" tabIndex={-1} data-update-confirm data-update-dialog={stage}>
      {stage === 'confirm' && <>
        <h2 id="update-dialog-title">{reopens ? 'Restart to update?' : 'Install the update?'}</h2>
        <div id="update-dialog-body" className="update-dialog-body">
          <p>{version ? `Retinue ${version} is ready.` : 'An update is ready.'} {reopens ? UPDATE_DIALOG_REOPEN_LINE : UPDATE_DIALOG_QUIT_LINE}</p>
          {reopens && affected > 0 && <p className="update-dialog-impact" data-update-impact>{installImpactCopy(affected)}</p>}
        </div>
        <div className="blob-dialog-actions">
          <button type="button" className="secondary-button" data-dialog-initial-focus onClick={close}>Cancel</button>
          <button type="button" className="primary-button" data-update-dialog-confirm onClick={() => void confirm()}>{reopens ? <><RotateCw size={14} aria-hidden="true" />Restart to update</> : <><Download size={14} aria-hidden="true" />{BADGE_INSTALL_LABEL}</>}</button>
        </div>
      </>}
      {stage === 'updating' && <>
        <h2 id="update-dialog-title"><RotateCw size={16} className="update-badge-spin" aria-hidden="true" />Updating Retinue</h2>
        <div id="update-dialog-body" className="update-dialog-body" role="status" aria-live="polite">
          <span className="update-dialog-step"><span>{line.text}</span>{line.percent != null && <span className="update-dialog-percent">{line.percent}%</span>}</span>
          <UpdateBar percent={line.percent} className="update-dialog-bar" />
          <small>{reopens ? UPDATE_DIALOG_REOPEN_LINE : UPDATE_DIALOG_QUIT_LINE}</small>
        </div>
      </>}
      {stage === 'installed' && <>
        <h2 id="update-dialog-title"><Check size={16} aria-hidden="true" />{version ? `Retinue ${version}` : 'Update'}</h2>
        <div id="update-dialog-body" className="update-dialog-body"><p role="status">{INSTALLED_REOPEN_MESSAGE}</p></div>
        <div className="blob-dialog-actions"><button type="button" className="primary-button" data-dialog-initial-focus onClick={close}>Close</button></div>
      </>}
      {stage === 'failed' && <>
        <h2 id="update-dialog-title">The update did not start</h2>
        <div id="update-dialog-body" className="update-dialog-body">
          <p role="alert">{failure ?? 'Retinue could not install the update.'} Retinue is unchanged.</p>
        </div>
        <div className="blob-dialog-actions">
          <button type="button" className="secondary-button" data-dialog-initial-focus onClick={close}>Close</button>
          <button type="button" className="primary-button" onClick={() => void confirm()}>Try again</button>
        </div>
      </>}
    </section>
  </div>
}
