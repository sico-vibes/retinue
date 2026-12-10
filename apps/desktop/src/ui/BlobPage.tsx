import { useEffect, useRef, useState } from 'react'
import type { AutoResolvedAction, BypassNotice } from '../approvalContract'
import { visibleApprovalMode } from '../approvalContract'
import type { Agent, Project, Runtime, Session } from '../types'
import type { AgentDraft, FieldErrors, StoredExecution } from './agentForm'
import type { ExecutionSendGate } from '../executionContract'
import { Archive, ChevronLeft, Copy, Download, Lock, ShieldAlert } from 'lucide-react'
import { ToneNote } from './ToneNote'
import { BotSaveBar, sectionDomId } from './BotPageChrome'
import { BotWizard } from './BotWizard'
import { summarizeChanges, type BotSection, type ChangedField } from './agentForm'
import { BlobOverview } from './BlobOverview'
import { BlobSessions } from './BlobSessions'
import { BlobSettings } from './BlobSettings'
import { ConfirmDialog } from './ConfirmDialog'
import { useEntityNoun } from './vocabulary'
import { providerBrand } from './providerBrand'


export function BlobPage({ mode, agent, draft, runtime, session, runtimes, projects = [], sessions, legacyCount, connected, saving, dirty, ready, canStartSession, error, remoteNotice, errors, execution, autoApprovals = [], bypassNotices = [], onDraftChange, onExecutionGate, onBack, onSave, onCancel, onArchive, onDuplicate, onExport, onOpenMemory, onOpenSkills, changes = [], onNewSession, onOpenSession }: {
  mode: 'create' | 'edit'
  agent: Agent | null
  draft: AgentDraft
  runtime: Runtime | null
  session: Session | null
  runtimes: Runtime[]
  projects?: Project[]
  sessions: Session[]
  legacyCount: number
  connected: boolean
  saving: boolean
  dirty: boolean
  ready: boolean
  canStartSession: boolean
  error: string | null
  remoteNotice: string | null
  errors: FieldErrors
  execution: StoredExecution
  autoApprovals?: readonly AutoResolvedAction[]
  bypassNotices?: readonly BypassNotice[]
  onDraftChange: (draft: AgentDraft) => void
  onExecutionGate?: (gate: ExecutionSendGate) => void
  onBack: () => void
  onSave: () => void
  onCancel: () => void
  onArchive: () => void
  onDuplicate?: () => void
  onExport?: () => void
  onOpenMemory?: () => void
  onOpenSkills?: () => void
  changes?: readonly ChangedField[]
  onNewSession: () => void
  onOpenSession: (session: Session) => void
}) {
  const noun = useEntityNoun()
  const Noun = useEntityNoun({ capital: true })
  const backRef = useRef<HTMLButtonElement>(null)
  useEffect(() => { backRef.current?.focus({ focusVisible: false } as FocusOptions) }, [])
  const title = mode === 'create' ? `New ${noun}` : agent?.name || draft.name || Noun
  const badgeMode = visibleApprovalMode(draft.approvalMode, agent)
  const latestSessionId = [...sessions].sort((a, b) => String(b.updatedAt ?? '').localeCompare(String(a.updatedAt ?? '')))[0]?.id ?? session?.id ?? null
  const blobActions = agent
    ? autoApprovals.filter((action) => action.agentId === agent.id || (!action.agentId && !!latestSessionId && action.sessionId === latestSessionId))
    : []
  const bypassLine = bypassNotices.some((notice) => agent && (notice.agentId === agent.id || (latestSessionId && notice.sessionId === latestSessionId)))
  const [discard, setDiscard] = useState<null | 'leave' | 'revert'>(null)
  const [localNotice, setLocalNotice] = useState<string | null>(null)
  const [saved, setSaved] = useState(false)
  const scrollRef = useRef<HTMLDivElement>(null)
  const wasSaving = useRef(false)
  const invalid = Object.values(errors).filter((message): message is string => !!message)
  const requestBack = () => { if (dirty) setDiscard('leave'); else onBack() }
  const requestDiscard = () => {
    if (mode === 'create') { if (dirty) setDiscard('leave'); else onBack(); return }
    if (dirty) setDiscard('revert')
  }
  const confirmDiscard = () => {
    const kind = discard
    setDiscard(null)
    if (kind === 'leave') onBack()
    else onCancel()
  }
  // A visible "Saved" after a successful save: saving ended, nothing left to save, no error.
  useEffect(() => {
    if (wasSaving.current && !saving && !dirty && !error && mode === 'edit') {
      setSaved(true)
      const timer = window.setTimeout(() => setSaved(false), 2200)
      wasSaving.current = saving
      return () => window.clearTimeout(timer)
    }
    wasSaving.current = saving
  }, [saving, dirty, error, mode])
  useEffect(() => { if (dirty) setSaved(false) }, [dirty])
  const focusFirstInvalid = () => {
    const target = scrollRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')
    if (target) { target.scrollIntoView({ block: 'center' }); target.focus({ preventScroll: true }); setLocalNotice(null); return }
    setLocalNotice('Choose a coding agent and a model before saving.')
  }
  const trySave = () => {
    if (saving) return
    if (mode === 'edit' && !dirty) return
    if (!ready) { focusFirstInvalid(); return }
    setLocalNotice(null)
    onSave()
  }
  const trySaveRef = useRef(trySave)
  trySaveRef.current = trySave
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey && event.key.toLowerCase() === 's') {
        event.preventDefault()
        trySaveRef.current()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
  // A new bot opens with the cursor in its name; an existing one keeps Back first so keyboard users can leave.
  useEffect(() => {
    if (mode !== 'create') return
    const field = scrollRef.current?.querySelector<HTMLInputElement>('input[aria-label$=" name"]')
    field?.focus()
  }, [mode])
  const discardBody = mode === 'edit' && discard === 'revert' && changes.length
    ? 'These changes will be lost: ' + summarizeChanges(changes, 8) + '.'
    : discard === 'leave' && changes.length ? 'Unsaved changes: ' + summarizeChanges(changes, 8) + '.' : undefined
  // FIX39 item 13: a locked bot's editor opens read-only behind a banner.
  const lockedBot = mode === 'edit' && agent?.locked === true
  const renderSettings = (only?: BotSection[]) => <BlobSettings draft={draft} runtimes={runtimes} projects={projects} errors={errors} execution={execution} agentId={agent?.id ?? null} savedRuntimeId={agent?.runtimeId ?? null} sessionId={latestSessionId} autoApprovals={mode === 'edit' ? blobActions : undefined} onDraftChange={onDraftChange} onExecutionGate={onExecutionGate}  sections={only} sessions={sessions} manager={agent?.systemRole === 'manager'} locked={lockedBot} onOpenMemory={onOpenMemory} onOpenSkills={onOpenSkills} />
  // A draft that already has a name (an import, a duplicate, a starter) is a review job, not a blank page.
  const [advanced, setAdvanced] = useState(() => mode === 'create' && draft.name.trim().length > 0)
  const wizardActive = mode === 'create' && !advanced
  const providerName = runtime ? providerBrand(runtime.provider).name : 'No coding agent'
  return <div className="blob-page">
    <header className="blob-page-header">
      <button ref={backRef} type="button" className="icon-button" aria-label="Back" title="Back" onClick={requestBack}><ChevronLeft size={18} aria-hidden="true" /></button>
      <h1 className="blob-page-heading">{title}</h1>
    </header>
    <div className="blob-page-scroll" ref={scrollRef}>
      <div className={`blob-page-layout ${wizardActive ? 'wizard' : ''}`.trim()}>
        <div className="blob-page-column">
          {wizardActive && <BotWizard draft={draft} errors={errors} noun={noun} ready={ready} saving={saving} providerName={providerName} onDraftChange={onDraftChange} renderSections={(only) => renderSettings(only)} onCreate={trySave} onAdvanced={() => setAdvanced(true)} onCancel={requestBack} />}
          {!wizardActive && <>
          <BlobOverview draft={draft} runtime={runtime} session={session} connected={connected} model={execution.model} mode={mode} approvalMode={badgeMode} agentId={agent?.id ?? null} />
          {error && <ToneNote tone="danger" role="alert" className="blob-page-notice">{error}</ToneNote>}
          {lockedBot && <ToneNote tone="warning" icon={Lock} className="blob-page-notice">This {noun} is locked. Unlock it from the sidebar to change its settings.</ToneNote>}
          {remoteNotice && <p className="blob-page-notice" role="status">{remoteNotice}</p>}
          {localNotice && <ToneNote tone="danger" role="alert" className="blob-page-notice">{localNotice}</ToneNote>}
          {bypassLine && <ToneNote tone="warning" icon={ShieldAlert} className="blob-page-notice">Bypass is active for this {noun}. New requests are approved without asking.</ToneNote>}
          {renderSettings()}
          {mode === 'edit' && <BlobSessions agent={agent} sessions={sessions} legacyCount={legacyCount} canCreate={canStartSession} onOpenSession={onOpenSession} onNewSession={onNewSession} />}
          {mode === 'edit' && <section id={sectionDomId('manage')} className="settings-group blob-group" aria-label="Manage">
            <div className="settings-group-head"><h3>Manage</h3></div>
            <div className="settings-card">
              {onDuplicate && <button type="button" className="blob-manage-row" title={`Make a copy with the same look, model and instructions.`} onClick={onDuplicate}><Copy size={16} aria-hidden="true" /><span className="blob-manage-copy"><strong>Duplicate</strong></span></button>}
              {onExport && <button type="button" className="blob-manage-row" title={`Save this ${noun} with its approved notes, schedules and skills as a file you can share. Sign-ins, environment values and app settings are never included.`} onClick={onExport}><Download size={16} aria-hidden="true" /><span className="blob-manage-copy"><strong>Export</strong></span></button>}
              <button type="button" className="blob-manage-row danger" title={`It leaves the sidebar and companion. Its conversations stay saved.`} onClick={onArchive}><Archive size={16} aria-hidden="true" /><span className="blob-manage-copy"><strong>Archive {draft.name.trim() || `this ${noun}`}</strong></span></button>
            </div>
          </section>}
          </>}
        </div>
      </div>
    </div>
    {!wizardActive && <BotSaveBar mode={mode} noun={noun} dirty={dirty} saving={saving} changes={changes} invalidCount={invalid.length} saved={saved} canSubmit={!lockedBot} onSave={trySave} onDiscard={requestDiscard} />}
    {discard && <ConfirmDialog title={discard === 'revert' ? 'Discard these changes?' : 'Discard unsaved changes?'} body={discardBody} confirmLabel="Discard" cancelLabel="Keep editing" onConfirm={confirmDiscard} onCancel={() => setDiscard(null)} />}
  </div>
}

