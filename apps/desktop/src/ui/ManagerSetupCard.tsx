// Sidebar setup stays available until a Manager exists.
import { currentWorkMode, useWorkMode } from './workMode'
import { managerTitle } from './vocabulary'
import { useEffect, useRef, useState } from 'react'
import { BriefcaseBusiness } from 'lucide-react'
import type { Agent, Runtime } from '../types'
import { createDraft, type AgentDraft } from './agentForm'
import { providerBrand } from './providerBrand'
import { Select } from './Select'
import './managerSetup.css'
import { scrollMotion } from './reducedMotion'

export function ManagerSetupCard({ runtimes, disabled, onCreate, openSignal = 0, bare = false, onCancel }: {
  runtimes: readonly Runtime[]
  disabled: boolean
  onCreate: (draft: AgentDraft) => Promise<Agent | null>
  /** Bumped by "Hire your CEO" in the empty conversation (owner, 16 November 2026): opens the form and puts focus in it. */
  openSignal?: number
  /** Only the form, for the middle of the window before the first employee exists. */
  bare?: boolean
  onCancel?: () => void
}) {
  const [open, setOpen] = useState(bare)
  const card = useRef<HTMLElement>(null)
  const nameInput = useRef<HTMLInputElement>(null)
  useEffect(() => { if (openSignal) setOpen(true) }, [openSignal])
  useEffect(() => {
    if (!openSignal || !open) return
    card.current?.scrollIntoView?.({ block: 'nearest', behavior: scrollMotion() })
    nameInput.current?.focus()
    nameInput.current?.select()
  }, [openSignal, open])
  const [name, setName] = useState(() => currentWorkMode() === 'professional' ? 'Orchestrator' : 'CEO')
  const [runtimeId, setRuntimeId] = useState(runtimes[0]?.id ?? '')
  const [busy, setBusy] = useState(false)
  const selectedRuntimeId = runtimes.find((runtime) => runtime.id === runtimeId)?.id ?? runtimes[0]?.id ?? ''
  const create = async () => {
    if (busy || disabled || !selectedRuntimeId) return
    setBusy(true)
    try {
      const draft: AgentDraft = { ...createDraft(runtimes, selectedRuntimeId), name: name.trim() || 'CEO', runtimeId: selectedRuntimeId, color: 'violet', approvalMode: 'auto' }
      await onCreate(draft)
    } finally { setBusy(false) }
  }
  const professional = useWorkMode() === 'professional'
  const title = managerTitle(professional ? 'professional' : 'employees', false)
  return <section ref={card} className={`manager-setup${bare ? ' bare' : ''}`} aria-label={`Set up your ${title}`}>
    {!bare && <header>
      <span className="manager-setup-icon" aria-hidden="true"><BriefcaseBusiness size={14} /></span>
      <strong>Meet your {title}</strong>
    </header>}
    {!bare && <p>{professional ? 'Plans the work with you and hands parts to other agents, using the lanes you set. It has Full access on this device.' : 'Plans the work with you across every employee. It has Full access on this device, and team changes need your approval.'}</p>}
    {!selectedRuntimeId && <p role="status">No coding agent is ready yet.</p>}
    {!open
      ? <button type="button" className="primary-button small" disabled={disabled || !selectedRuntimeId} onClick={() => setOpen(true)}>Set it up</button>
      : <div className="manager-setup-form">
        <label className="settings-field"><span>Name</span><input ref={nameInput} className="text-input" value={name} maxLength={40} onChange={(event) => setName(event.target.value)} /></label>
        <div className="settings-field"><span>Coding agent</span><Select ariaLabel="Coding agent" variant="field" value={selectedRuntimeId} disabled={disabled || busy || !selectedRuntimeId} onChange={setRuntimeId} options={runtimes.map((runtime) => ({ value: runtime.id, label: providerBrand(runtime.provider).name, provider: runtime.provider }))} /></div>
        <div className="manager-setup-actions">
          <button type="button" className="ghost-button small" onClick={() => onCancel ? onCancel() : setOpen(false)}>Cancel</button>
          <button type="button" className="primary-button small" disabled={busy || disabled || !selectedRuntimeId} onClick={() => void create()}>{busy ? 'Setting up…' : `Create ${title}`}</button>
        </div>
      </div>}
  </section>
}
