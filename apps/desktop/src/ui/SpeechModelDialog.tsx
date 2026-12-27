import { useEffect, useState } from 'react'
import { createPortal } from 'react-dom'
import { Download } from 'lucide-react'
import { useDialogAccessibility, useDialogEntered } from './dialogFocus'
import { formatModelSize, speechModelInfo, type SpeechModelInfo } from './dictation'

/**
 * Asked when dictation is set to this device but its speech model is not
 * installed: how big it is, then a download with progress, then dictation
 * starts by itself. Nothing downloads until the owner accepts.
 */
export function SpeechModelDialog({ modelId, downloading, progress, onAccept, onDismiss }: {
  modelId: string
  downloading: boolean
  /** 0 to 1 while downloading. */
  progress: number
  onAccept: () => void
  onDismiss: () => void
}) {
  const [info, setInfo] = useState<SpeechModelInfo>({ id: modelId, label: 'Speech model', sizeBytes: null })
  const entered = useDialogEntered()
  const { ref, close } = useDialogAccessibility(onDismiss, () => !downloading)
  useEffect(() => { let live = true; void speechModelInfo(modelId).then((next) => { if (live) setInfo(next) }); return () => { live = false } }, [modelId])
  const size = formatModelSize(info.sizeBytes)
  const percent = Math.round(Math.min(1, Math.max(0, progress)) * 100)
  const dialog = <div className={`sheet-backdrop blob-dialog-backdrop ${entered ? 'is-entered' : ''}`}>
    <section ref={ref} tabIndex={-1} className="blob-dialog speech-model-dialog" role="dialog" aria-modal="true" aria-labelledby="speech-model-title" aria-busy={downloading}>
      <h2 id="speech-model-title">{downloading ? 'Downloading the speech model' : 'Download the speech model?'}</h2>
      <p>
        {downloading
          ? `${info.label}${size ? ` (${size})` : ''} is downloading. Dictation starts as soon as it is ready.`
          : `Dictation on this device needs the ${info.label} model${size ? `, ${size}` : ''}. It downloads once, then runs offline. Your audio stays on this computer.`}
      </p>
      {downloading && <div className="speech-model-dialog-progress" role="progressbar" aria-label="Downloading the speech model" aria-valuenow={percent} aria-valuemin={0} aria-valuemax={100}>
        <i style={{ width: `${percent}%` }} />
        <b>{percent}%</b>
      </div>}
      {!downloading && <div className="blob-dialog-actions">
        <button type="button" className="secondary-button" onClick={close}>Not now</button>
        <button data-dialog-initial-focus type="button" className="primary-button" onClick={onAccept}><Download size={14} aria-hidden="true" />{size ? `Download ${size}` : 'Download'}</button>
      </div>}
    </section>
  </div>
  return typeof document === 'undefined' ? dialog : createPortal(dialog, document.body)
}
