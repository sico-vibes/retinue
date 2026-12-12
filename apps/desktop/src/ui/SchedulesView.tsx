// Automations: actions a blob performs by itself on a schedule ("every
// morning, brief me on the news"). The daemon owns the timer and the runs;
// this view lists them and edits their definition.
import { useEffect, useMemo, useRef, useState } from 'react'
import { HelpTip } from './SettingsParts'
import { WebhookPanel, type WebhookState } from './WebhookPanel'
import { ArrowLeft, CalendarClock, ChevronDown, Mail, Newspaper, Pencil, Play, Plus, Trash2, FlaskConical, GitBranch } from 'lucide-react'
import type { Agent, Automation, AutomationRun } from '../types'
import { rpcFailure } from '../executionContract'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentLook } from '../blob/look'
import { agentColorHex } from './agentColor'
import { ConfirmDialog } from './ConfirmDialog'
import { useDialogAccessibility, useDialogEntered } from './dialogFocus'
import { Select } from './Select'
import { ScheduleWhen } from './ScheduleWhen'
import {
  RUN_STATUS_LABEL, defaultDraft, describeNextRun, describeSchedule, draftToSchedule, formatUsd, localTimeZone, needsManualRetry, parseSpendCheck, runCostText, runReasonText, scheduleToDraft, spendLine,
  type DaemonSchedule, type ScheduleDraft, type SchedulePreset,
} from './automationSchedule'
import './schedules.css'
import { useEntityNoun } from './vocabulary'
import { LoadingBlock } from './Skeleton'
import { FlairBanner } from './FlairBanner'

export interface AutomationInput {
  agentId: string
  name: string
  prompt: string
  schedule: DaemonSchedule
  sessionMode: 'new' | 'reuse'
  approvalMode: 'plan' | 'auto'
  maxRuntimeSecs: number
  enabled?: boolean
  /** Skip a run when the project has not changed (wave 2). */
  skipUnchanged?: boolean
  /** Dollars as a decimal string, or null for no check-in (wave 2). */
  spendCheckUsd?: string | null
}

export interface SchedulesViewProps {
  automations: readonly Automation[]
  agents: readonly Agent[]
  connected: boolean
  /** The global "pause all schedules" switch. */
  paused: boolean
  nowMs: number
  /** Restrict the list to one blob, from a blob's own page. */
  agentId?: string | null
  loadError?: string | null
  onBack: () => void
  onCreate: (input: AutomationInput) => Promise<void>
  onUpdate: (id: string, input: AutomationInput) => Promise<void>
  onSetEnabled: (id: string, enabled: boolean) => Promise<void>
  onRunNow: (id: string) => Promise<void>
  onDelete: (id: string) => Promise<void>
  onLoadRuns: (id: string) => Promise<AutomationRun[]>
  onPreview: (schedule: DaemonSchedule) => Promise<string[]>
  onSetPaused: (paused: boolean) => Promise<void>
  onOpenSession?: (sessionId: string) => void
}

const RUNTIME_CHOICES = [
  { value: '900', label: '15 minutes' },
  { value: '1800', label: '30 minutes' },
  { value: '3600', label: '1 hour' },
  { value: '7200', label: '2 hours' },
  { value: '14400', label: '4 hours' },
]

const PRESET_CHOICES: readonly SchedulePreset[] = ['daily', 'weekdays', 'weekly', 'hours', 'once', 'custom']

/** Starting points: what people typically want a blob to do on its own. */
interface AutomationTemplate {
  id: string
  title: string
  hint: string
  name: string
  prompt: string
  preset: SchedulePreset
  time: string
  approvalMode: 'plan' | 'auto'
  icon: typeof Mail
}

const TEMPLATES: AutomationTemplate[] = [
  { id: 'brief', title: 'Morning brief', hint: 'The news that matters to your work, each morning.', name: 'Morning brief', prompt: 'Give me a short brief of the news that matters for my work today: at most five bullets, each with one line of context and a link when you have one.', preset: 'daily', time: '08:00', approvalMode: 'plan', icon: Newspaper },
  { id: 'email', title: 'Check my email', hint: 'What needs a reply or a decision, nothing sent.', name: 'Email check', prompt: 'Check my email and tell me what needs my attention: replies I owe, meetings to confirm and anything urgent. Skip newsletters. Do not send, archive or delete anything.', preset: 'daily', time: '08:30', approvalMode: 'plan', icon: Mail },
  { id: 'checkin', title: 'Project check-in', hint: 'What changed in the repository since yesterday.', name: 'Project check-in', prompt: 'Summarise what changed in this project since yesterday: commits, open branches and anything that looks stuck. End with what you would do first today.', preset: 'weekdays', time: '09:00', approvalMode: 'plan', icon: GitBranch },
  { id: 'tests', title: 'Nightly tests', hint: 'Run the test suite and report only failures.', name: 'Nightly tests', prompt: 'Run the project test suite. Report what failed and the likely cause for each failure. If everything passes, say so in one line.', preset: 'daily', time: '23:00', approvalMode: 'auto', icon: FlaskConical },
]

function pauseText(automation: Automation): string {
  switch (automation.pauseReason) {
    case 'needs_approval': return 'Waiting for your approval'
    case 'auto_failures': return 'Paused after three failed runs'
    default: return 'Paused'
  }
}

function statusDot(status: string) {
  return status === 'completed' ? 'ok' : status === 'running' ? 'live' : status === 'skipped' || status === 'cancelled' || status === 'interrupted' ? 'muted' : 'bad'
}

function stamp(value: string | null | undefined) {
  if (!value) return ''
  const at = new Date(value)
  return Number.isNaN(at.getTime()) ? '' : at.toLocaleString([], { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' })
}

export function SchedulesView(props: SchedulesViewProps) {
  const { automations, agents, connected, paused, nowMs, agentId, loadError, onBack, onSetPaused } = props
  const noun = useEntityNoun()
  const nouns = useEntityNoun({ plural: true })
  const [editing, setEditing] = useState<Automation | 'new' | null>(null)
  const [startFrom, setStartFrom] = useState<AutomationTemplate | null>(null)
  const [deleting, setDeleting] = useState<Automation | null>(null)
  const [busy, setBusy] = useState<string | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const backRef = useRef<HTMLButtonElement>(null)
  useEffect(() => { backRef.current?.focus({ focusVisible: false } as FocusOptions) }, [])
  const agentById = useMemo(() => new Map(agents.map((agent) => [agent.id, agent])), [agents])
  const visible = useMemo(() => [...automations]
    .filter((item) => !agentId || item.agentId === agentId)
    .sort((a, b) => Number(!!b.running) - Number(!!a.running) || a.name.localeCompare(b.name)), [automations, agentId])
  const proposals = visible.filter((item) => item.createdBy === 'agent' && item.pauseReason === 'needs_approval')
  const rest = visible.filter((item) => !proposals.includes(item))

  const act = async (id: string, work: () => Promise<void>) => {
    setBusy(id)
    setProblem(null)
    try { await work() } catch (reason) { setProblem(rpcFailure(reason).message) } finally { setBusy(null) }
  }

  const card = (automation: Automation) => <ScheduleCard key={automation.id} automation={automation} agent={agentById.get(automation.agentId)} nowMs={nowMs} busy={busy === automation.id}
    onToggle={(enabled) => void act(automation.id, () => props.onSetEnabled(automation.id, enabled))}
    onRunNow={() => void act(automation.id, () => props.onRunNow(automation.id))}
    onEdit={() => setEditing(automation)}
    onDelete={() => setDeleting(automation)}
    onLoadRuns={props.onLoadRuns}
    onOpenSession={props.onOpenSession} />

  return <div className="schedules-page" data-schedules-root>
    <header className="blob-page-header">
      <button ref={backRef} type="button" className="analytics-icon-button" aria-label="Back" title="Back" onClick={onBack}><ArrowLeft size={16} /></button>
      <strong className="blob-page-heading">Schedules</strong>
      <button type="button" className="primary-button small schedules-new" disabled={!connected || agents.filter((a) => !a.archived).length === 0} onClick={() => { setStartFrom(null); setEditing('new') }}><Plus size={14} aria-hidden="true" />New schedule</button>
    </header>
    <div className="schedules-scroll"><div className="schedules-column">
      <FlairBanner id="schedules" drawing="calendar" tone="amber" eyebrow="Schedules" title="Work that starts on its own" description="A morning brief, an inbox check, the tests overnight: an employee runs it on time and reports back." />
      <section className="schedules-global" aria-label="Automation controls">
        <div>
          <strong>Pause all schedules <HelpTip align="start" text="Schedules run only while Retinue is running and your computer is awake. Missed runs become one run when you're back." /></strong>
        </div>
        <button type="button" className={`toggle ${paused ? 'on' : ''}`} role="switch" aria-label="Pause all schedules" aria-checked={paused} disabled={!connected} onClick={() => void act('global', () => onSetPaused(!paused))}><i /></button>
      </section>
      {(problem || loadError) && <p className="schedules-problem" role="alert">{problem ?? loadError}</p>}
      {!connected && <p className="blob-muted" role="status">Connect to the local runtime to manage automations.</p>}
      {connected && visible.length === 0 && <div className="schedules-empty">
        <CalendarClock size={22} aria-hidden="true" />
        <strong>No automations yet</strong>
        <p>An automation is something an {noun} does by itself, on a schedule: check your email every morning, brief you on the news, run the tests overnight. Start from an idea or write your own.</p>
        <ul className="schedules-templates" aria-label="Ideas to start from">{TEMPLATES.map((template) => <li key={template.id}>
          <button type="button" className="schedules-template" disabled={agents.filter((a) => !a.archived).length === 0} onClick={() => { setStartFrom(template); setEditing('new') }}>
            <template.icon size={16} aria-hidden="true" /><span><strong>{template.title}</strong><small>{template.hint}</small></span>
          </button>
        </li>)}</ul>
      </div>}
      {proposals.length > 0 && <section aria-label={`Proposed by ${nouns}`} className="schedules-group">
        <h3>Proposed by your {nouns}</h3>
        <p className="schedules-note">These stay off until you approve them.</p>
        <ul className="schedules-list">{proposals.map(card)}</ul>
      </section>}
      {rest.length > 0 && <ul className="schedules-list" aria-label="Automations">{rest.map(card)}</ul>}
    </div></div>
    {editing && <AutomationEditor
      key={editing === 'new' ? `new-${startFrom?.id ?? ''}` : editing.id}
      existing={editing === 'new' ? null : editing}
      template={editing === 'new' ? startFrom : null}
      agents={agents.filter((agent) => !agent.archived && !agent.parentAgentId)}
      defaultAgentId={agentId ?? null}
      onClose={() => { setEditing(null); setStartFrom(null) }}
      onPreview={props.onPreview}
      onSave={async (input) => {
        if (editing === 'new') await props.onCreate({ ...input, enabled: true })
        else await props.onUpdate(editing.id, input)
        setEditing(null)
        setStartFrom(null)
      }} />}
    {deleting && <ConfirmDialog title={`Delete “${deleting.name}”?`} body="The automation stops. Conversations it already started stay where they are." confirmLabel="Delete" cancelLabel="Keep" tone="danger" onCancel={() => setDeleting(null)} onConfirm={async () => {
      const target = deleting
      setDeleting(null)
      await act(target.id, () => props.onDelete(target.id))
    }} />}
  </div>
}

function ScheduleCard({ automation, agent, nowMs, busy, onToggle, onRunNow, onEdit, onDelete, onLoadRuns, onOpenSession }: {
  automation: Automation
  agent: Agent | undefined
  nowMs: number
  busy: boolean
  onToggle: (enabled: boolean) => void
  onRunNow: () => void
  onEdit: () => void
  onDelete: () => void
  onLoadRuns: (id: string) => Promise<AutomationRun[]>
  onOpenSession?: (sessionId: string) => void
}) {
  const noun = useEntityNoun()
  const [open, setOpen] = useState(false)
  const [runs, setRuns] = useState<AutomationRun[] | null>(null)
  const [runsError, setRunsError] = useState<string | null>(null)
  const proposal = automation.createdBy === 'agent' && automation.pauseReason === 'needs_approval'
  const last = automation.lastRun ?? null
  useEffect(() => {
    if (!open) return
    let active = true
    setRunsError(null)
    onLoadRuns(automation.id).then((rows) => { if (active) setRuns(rows) }).catch(() => { if (active) setRunsError('Could not load the run history.') })
    return () => { active = false }
    // Reload when a new run is recorded.
  }, [open, automation.id, automation.lastRun?.id, automation.lastRun?.status]) // eslint-disable-line react-hooks/exhaustive-deps

  const state = automation.running ? 'Running now'
    : !automation.enabled ? pauseText(automation)
    : automation.nextRunAt ? `Next run ${describeNextRun(automation.nextRunAt, nowMs)}`
    : 'No upcoming run'
  const headingId = `schedule-${automation.id}`
  const spend = spendLine(automation.spend)
  const checkIn = formatUsd(automation.spendCheckUsd)

  return <li className={`schedule-card${automation.enabled ? '' : ' off'}${automation.running ? ' running' : ''}`}>
    <div className="schedule-row">
      <span className="schedule-face" aria-hidden="true">{agent && <BlobCanvas decorative color={agentColorHex(agent.color)} size={26} mood={automation.running ? 'working' : 'idle'} look={agentLook(agent)} label={agent.name} />}</span>
      <div className="schedule-main">
        <strong id={headingId} className="schedule-name">{automation.name}</strong>
        <span className="schedule-sub">{agent?.name ?? `Unknown ${noun}`} · {describeSchedule(automation.schedule)}</span>
        <span className="schedule-sub schedule-state" role="status">{state}{automation.approvalMode === 'plan' ? ' · read-only' : ''}</span>
        {(spend || checkIn || automation.skipUnchanged) && <span className="schedule-sub schedule-spend">{[spend, checkIn ? `check-in at ${checkIn} a run` : null, automation.skipUnchanged ? 'skips when nothing changed' : null].filter(Boolean).join(' · ')}</span>}
      </div>
      <div className="schedule-actions">
        {proposal
          ? <button type="button" className="primary-button small" disabled={busy} onClick={() => onToggle(true)}>Approve</button>
          : <button type="button" className={`toggle ${automation.enabled ? 'on' : ''}`} role="switch" aria-labelledby={headingId} aria-checked={automation.enabled} disabled={busy} onClick={() => onToggle(!automation.enabled)}><i /></button>}
        <button type="button" className="queue-icon" aria-label={`Run ${automation.name} now`} title="Run now" disabled={busy || automation.running} onClick={onRunNow}><Play size={13} /></button>
        <button type="button" className="queue-icon" aria-label={`Edit ${automation.name}`} title="Edit" disabled={busy} onClick={onEdit}><Pencil size={13} /></button>
        <button type="button" className="queue-icon" aria-label={`Delete ${automation.name}`} title="Delete" disabled={busy} onClick={onDelete}><Trash2 size={13} /></button>
        <button type="button" className={`queue-icon schedule-expand${open ? ' open' : ''}`} aria-expanded={open} aria-label={`Run history for ${automation.name}`} title="Run history" onClick={() => setOpen((value) => !value)}><ChevronDown size={14} /></button>
      </div>
    </div>
    {proposal && <p className="schedule-proposal">{agent?.name ?? `An ${noun}`} proposed this. It runs in read-only mode until you approve it.</p>}
    {last && !open && <p className="schedule-last"><i className={`run-dot ${statusDot(last.status)}`} aria-hidden="true" />Last run {stamp(last.startedAt)} · {RUN_STATUS_LABEL[last.status] ?? last.status}{runReasonText(last.reason) ? ` · ${runReasonText(last.reason)}` : ''}
      {needsManualRetry(last) && !automation.running && <button type="button" className="queue-link" disabled={busy} onClick={onRunNow}>Retry now</button>}</p>}
    {open && <div className="schedule-history">
      <p className="schedule-prompt" title={automation.prompt}>{automation.prompt}</p>
      <WebhookPanel automationId={automation.id} name={automation.name} webhook={automation.webhook as WebhookState | undefined} onChanged={() => undefined} />
      {runsError && <p className="schedules-problem" role="alert">{runsError}</p>}
      {!runsError && runs === null && <LoadingBlock label="Loading…" lines={2} />}
      {runs && runs.length === 0 && <p className="blob-muted">No runs yet.</p>}
      {runs && runs.length > 0 && <ol className="schedule-runs">{runs.map((run) => <li key={run.id}>
        <i className={`run-dot ${statusDot(run.status)}`} aria-hidden="true" />
        <span className="run-when">{stamp(run.startedAt)}</span>
        <span className="run-status">{RUN_STATUS_LABEL[run.status] ?? run.status}{runReasonText(run.reason) ? ` · ${runReasonText(run.reason)}` : ''}</span>
        {runCostText(run.cost) && <span className="run-cost" title="What the provider reported for this run">{runCostText(run.cost)}</span>}
        {run.sessionId && onOpenSession && <button type="button" className="queue-link" onClick={() => onOpenSession(String(run.sessionId))}>Open conversation</button>}
      </li>)}</ol>}
    </div>}
  </li>
}

function AutomationEditor({ existing, template, agents, defaultAgentId, onClose, onSave, onPreview }: {
  existing: Automation | null
  template: AutomationTemplate | null
  agents: readonly Agent[]
  defaultAgentId: string | null
  onClose: () => void
  onSave: (input: AutomationInput) => Promise<void>
  onPreview: (schedule: DaemonSchedule) => Promise<string[]>
}) {
  const entered = useDialogEntered()
  const Noun = useEntityNoun({ capital: true })
  const noun = useEntityNoun()
  const { ref, close } = useDialogAccessibility(onClose)
  const [name, setName] = useState(existing?.name ?? template?.name ?? '')
  const [agentId, setAgentId] = useState(existing?.agentId ?? defaultAgentId ?? agents[0]?.id ?? '')
  const [prompt, setPrompt] = useState(existing?.prompt ?? template?.prompt ?? '')
  const [draft, setDraft] = useState<ScheduleDraft>(() => existing ? scheduleToDraft(existing.schedule) : { ...defaultDraft(localTimeZone()), ...(template ? { preset: template.preset, time: template.time } : {}) })
  const [approvalMode, setApprovalMode] = useState<'plan' | 'auto'>(existing?.approvalMode ?? template?.approvalMode ?? 'auto')
  const [sessionMode, setSessionMode] = useState<'new' | 'reuse'>(existing?.sessionMode ?? 'new')
  const [maxRuntime, setMaxRuntime] = useState(String(existing?.maxRuntimeSecs ?? 1800))
  const [skipUnchanged, setSkipUnchanged] = useState(existing?.skipUnchanged ?? false)
  const [spendCheck, setSpendCheck] = useState(existing?.spendCheckUsd ?? '')
  const spendParsed = parseSpendCheck(spendCheck)
  const [saving, setSaving] = useState(false)
  const [failure, setFailure] = useState<string | null>(null)

  const schedule = useMemo(() => draftToSchedule(draft), [draft])

  const valid = name.trim().length > 0 && name.trim().length <= 80 && prompt.trim().length > 0 && prompt.length <= 8000 && !!agentId && !!schedule && spendParsed.ok
  const set = (patch: Partial<ScheduleDraft>) => setDraft((current) => ({ ...current, ...patch }))
  const submit = async () => {
    if (!valid || !schedule || saving) return
    setSaving(true)
    setFailure(null)
    try {
      await onSave({ agentId, name: name.trim(), prompt: prompt.trim(), schedule, sessionMode, approvalMode, maxRuntimeSecs: Number(maxRuntime), skipUnchanged, spendCheckUsd: spendParsed.ok ? spendParsed.value : null })
    } catch (reason) {
      setFailure(rpcFailure(reason).message)
      setSaving(false)
    }
  }

  return <div className={`sheet-backdrop blob-dialog-backdrop ${entered ? 'is-entered' : ''}`}>
    <section ref={ref} className="blob-dialog schedule-dialog" role="dialog" aria-modal="true" aria-labelledby="schedule-dialog-title" tabIndex={-1}>
      <h2 id="schedule-dialog-title">{existing ? 'Edit automation' : 'New schedule'}</h2>
      {!existing && <div className="schedule-ideas" role="group" aria-label="Start from an idea">{TEMPLATES.map((idea) => <button key={idea.id} type="button" className="schedule-idea" aria-pressed={name === idea.name && prompt === idea.prompt} onClick={() => { setName(idea.name); setPrompt(idea.prompt); set({ preset: idea.preset, time: idea.time }); setApprovalMode(idea.approvalMode) }}><idea.icon size={13} aria-hidden="true" />{idea.title}</button>)}</div>}
      <label className="blob-field"><span>Name</span><input data-dialog-initial-focus value={name} maxLength={80} placeholder="Morning summary" onChange={(event) => setName(event.target.value)} /></label>
      <div className="blob-field"><span>{Noun}</span>
        <Select ariaLabel={Noun} variant="field" value={agentId} onChange={setAgentId} options={agents.map((agent) => ({ value: agent.id, label: agent.name }))} />
      </div>
      <label className="blob-field"><span>What should it do?<small className={prompt.length > 8000 ? 'over' : ''}>{prompt.length}/8000</small></span>
        <textarea rows={4} value={prompt} placeholder="Summarise what changed in the repository since yesterday and list anything that needs my attention." onChange={(event) => setPrompt(event.target.value)} />
        <small className="schedule-zone">It uses the tools your coding agent already has. If it cannot do something, the run says so.</small>
      </label>
      <div className="blob-field"><span>When</span>
        <ScheduleWhen draft={draft} onChange={set} schedule={schedule} onPreview={onPreview} presets={PRESET_CHOICES} />
      </div>
      <fieldset className="schedule-modes">
        <legend>While it runs</legend>
        <label className="schedule-mode"><input type="radio" name="approval" checked={approvalMode === 'auto'} onChange={() => setApprovalMode('auto')} /><span><strong>Safe actions only</strong><small>Reads and edits inside the project run. Anything riskier is declined, because nobody is there to approve it.</small></span></label>
        <label className="schedule-mode"><input type="radio" name="approval" checked={approvalMode === 'plan'} onChange={() => setApprovalMode('plan')} /><span><strong>Read-only</strong><small>The {noun} looks and reports. It does not change anything.</small></span></label>
      </fieldset>
      <fieldset className="schedule-modes">
        <legend>Conversation</legend>
        <label className="schedule-mode"><input type="radio" name="session" checked={sessionMode === 'new'} onChange={() => setSessionMode('new')} /><span><strong>A new one each run</strong></span></label>
        <label className="schedule-mode"><input type="radio" name="session" checked={sessionMode === 'reuse'} onChange={() => setSessionMode('reuse')} /><span><strong>Keep going in the same one</strong><small>Each run sees what earlier runs did.</small></span></label>
      </fieldset>
      <div className="blob-field"><span>Stop a run after</span>
        <Select ariaLabel="Stop a run after" variant="field" value={maxRuntime} onChange={setMaxRuntime} options={RUNTIME_CHOICES} />
      </div>
      <label className="schedule-check"><input type="checkbox" checked={skipUnchanged} onChange={(event) => setSkipUnchanged(event.target.checked)} /><span><strong>Skip when nothing changed</strong><small>If the project has no new commit or edit since the last good run, the run is skipped and no model is called.</small></span></label>
      <label className="blob-field"><span>Spend check-in <HelpTip align="start" text="A check-in, not a budget. It counts only what the provider reports, so a run whose cost isn't reported is never stopped by it." /></span>
        <span className="schedule-money"><span aria-hidden="true">$</span><input inputMode="decimal" value={spendCheck} placeholder="Off" aria-invalid={!spendParsed.ok} onChange={(event) => setSpendCheck(event.target.value)} /></span>
        <small className={spendParsed.ok ? 'schedule-zone' : 'schedule-zone over'}>{spendParsed.ok ? 'A run stops and asks you once its reported cost reaches this. Leave it empty for no check-in.' : 'Give dollars, like 2.50, up to 10,000.'}</small>
      </label>
      {failure && <p className="schedules-problem" role="alert">{failure}</p>}
      <div className="blob-dialog-actions">
        <button type="button" className="secondary-button" onClick={close}>Cancel</button>
        <button type="button" className="primary-button" disabled={!valid || saving} onClick={() => void submit()}>{saving ? 'Saving…' : existing ? 'Save' : 'Create automation'}</button>
      </div>
    </section>
  </div>
}
