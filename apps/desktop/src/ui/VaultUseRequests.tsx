// The oldest waiting vault use, mounted in the main window. Kept out of the
// Vault settings page so the shell does not load that whole screen on start.
import { useCallback, useEffect, useState } from 'react'
import { createPortal } from 'react-dom'
import { listenForDaemonEvents, rpc } from '../tauri'
import { useDialogAccessibility, useDialogEntered } from './dialogFocus'
import { secondsLeft } from './expiry'
import { reasonText } from './errorCopy'
import { FIELD_LABEL, KIND_ICON, KIND_LABEL, SURFACE_LABEL, type VaultUseRequest } from './vaultKinds'
import './accounts.css'
import './vault.css'

function VaultUseDialog({ request, onDone }: { request: VaultUseRequest; onDone: () => void }) {
  const entered = useDialogEntered()
  const { ref } = useDialogAccessibility(() => undefined, () => false)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => { const timer = window.setInterval(() => setNow(Date.now()), 1000); return () => window.clearInterval(timer) }, [])
  const left = secondsLeft(request.expiresAt, now)
  const answer = async (decision: 'allow' | 'deny') => {
    setBusy(true); setProblem(null)
    try { await rpc('vault.use.answer', { requestId: request.requestId, decision }); onDone() } catch (reason) { setProblem(reasonText(reason, 'That could not be done.')); setBusy(false) }
  }
  const Icon = KIND_ICON[request.kind]
  return createPortal(<div className={`sheet-backdrop blob-dialog-backdrop vault-use-backdrop ${entered ? 'is-entered' : ''}`}>
    <section ref={ref as unknown as React.RefObject<HTMLElement>} className="blob-dialog vault-use" role="alertdialog" aria-modal="true" aria-labelledby="vault-use-title" aria-describedby="vault-use-body" tabIndex={-1}>
      <h2 id="vault-use-title">{request.bot} wants to use {request.itemTitle}</h2>
      <div className="vault-use-item"><span className={`vault-row-icon kind-${request.kind}`} aria-hidden="true"><Icon size={15} /></span><span className="account-row-copy"><strong>{request.itemTitle}</strong><small>{KIND_LABEL[request.kind]}{request.origin ? ` · ${request.origin.replace(/^https?:\/\//, '')}` : ''}</small></span></div>
      <p id="vault-use-body" className="secret-reason">Retinue will type the {FIELD_LABEL[request.field] ?? request.field} into {SURFACE_LABEL[request.surface]}{request.origin ? `, only on ${request.origin.replace(/^https?:\/\//, '')}` : ''}. {request.bot} won’t see it.</p>
      {left !== null && <small className="project-settings-note" role="timer">{left > 0 ? `Answer within ${left} second${left === 1 ? '' : 's'}.` : 'This request has run out of time.'}</small>}
      {problem && <p className="new-project-error" role="alert">{problem}</p>}
      <div className="blob-dialog-actions">
        <button type="button" className="secondary-button" disabled={busy} onClick={() => void answer('deny')}>Deny</button>
        <button type="button" className="primary-button" disabled={busy || left === 0} onClick={() => void answer('allow')}>Allow once</button>
      </div>
    </section>
  </div>, document.body)
}

/** Mounted in the main window. Shows the oldest waiting vault use; a phone or chat can never answer one. */
export function VaultUseRequests({ active = true }: { active?: boolean }) {
  const [requests, setRequests] = useState<VaultUseRequest[]>([])
  const load = useCallback(() => { void rpc<{ requests?: VaultUseRequest[] }>('vault.use.list', {}).then((reply) => setRequests(reply?.requests ?? [])).catch(() => undefined) }, [])
  useEffect(() => {
    if (!active) return
    load()
    let live = true
    let stop: (() => void) | null = null
    void listenForDaemonEvents((event) => { if (event.type === 'vault.use.requested' || event.type === 'vault.use.updated') load() }).then((unlisten) => { if (live) stop = unlisten; else unlisten() }).catch(() => undefined)
    return () => { live = false; stop?.() }
  }, [active, load])
  const first = requests[0]
  return first ? <VaultUseDialog key={first.requestId} request={first} onDone={load} /> : null
}
