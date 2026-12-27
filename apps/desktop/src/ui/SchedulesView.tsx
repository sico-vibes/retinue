// Schedules: work an employee does by itself at set times ("every
// morning, brief me on the news"). The daemon owns the timer and the runs;
// this view lists them and edits their definition.
import { useEffect, useMemo, useState } from 'react'
import { HelpTip } from './SettingsParts'
import { WebhookPanel, type WebhookState } from './WebhookPanel'
import { CalendarClock, ChevronDown, Mail, Newspaper, Pencil, Play, Plus, Trash2, FlaskConical, GitBranch } from 'lucide-react'
import type { Agent, Automation, AutomationRun } from '../types'
import { rpcFailure } from '../executionContract'
import { effectiveApprovalMode } from '../approvalContract'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentLook } from '../blob/look'
import { agentColorHex } from './agentColor'
import { ConfirmDialog } from './ConfirmDialog'
import { useDialogAccessibility, useDialogEntered } from './dialogFocus'
import { Select } from './Select'
import { ScheduleWhen } from './ScheduleWhen'
import {
  RUN_STATUS_LABEL, defaultDraft, describeNextRun, describeSchedule, scheduleCode, draftToSchedule, formatUsd, localTimeZone, needsManualRetry, parseSpendCheck, runCostText, runReasonText, scheduleToDraft, spendLine,
  type DaemonSchedule, type ScheduleDraft, type SchedulePreset,
} from './automationSchedule'
import './schedules.css'
import { useEntityNoun } from './vocabulary'
import { LoadingBlock } from './Skeleton'
import { EmptyState } from './EmptyState'
import { FlairBanner } from './FlairBanner'
import { formatDay, formatDayTime, formatTime } from './clock'
import { Collapse } from './Collapse'
import { usePageFrame } from './pageFrame'
import { Button, LoadError, Page, Switch } from './parts'

/** What a run of this employee may do: Auto-approve only for one the owner put there, else the narrow rule. */
function scheduleAccess(agent: Agent | undefined) {
  const mode = effectiveApprovalMode(agent)
  return mode === 'auto' || mode === 'bypass' ? 'Auto-approve' : 'Safe actions only'
}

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
  /** When a repeating schedule switches itself off; null is never. */
  endsAt?: string | null
  /** The owner's command that decides whether a run has any work; null is none. */
  checkCommand?: string | null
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

/** A date as `<input type="date">` holds it, in local time. */
function dayInput(date: Date): string {
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`
}

function pauseText(automation: Automation): string {
  switch (automation.pauseReason) {
    case 'needs_approval': return 'Waiting for your approval'
    case 'auto_failures': return 'Paused after four failed runs in a row'
    case 'ended': return 'Reached its end date'
    case 'finished': return 'Finished: it said no later run is needed'
    default: return 'Paused'
  }
}

type RunTone = 'ok' | 'live' | 'muted' | 'bad'
function runTone(status: string): RunTone {
  return status === 'completed' ? 'ok' : status === 'running' ? 'live' : status === 'skipped' || status === 'cancelled' || status === 'interrupted' ? 'muted' : 'bad'
}
/** "11:09" for today, the day alone before that. */
function shortStamp(value: string | null | undefined, nowMs: number) {
  if (!value) return ''
  const day = formatDay(value, nowMs)
  return day === 'Today' ? formatTime(value) : day.toLowerCase() === 'yesterday' ? 'yesterday' : day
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
  const frame = usePageFrame(onBack)
  const agentById = useMemo(() => new Map(agents.map((agent) => [agent.id, agent])), [agents])
  const visible = useMemo(() => [...automations]
    .filter((item) => !agentId || item.agentId === agentId)
    .sort((a, b) => Number(!!b.running) - Number(!!a.running) || a.name.localeCompare(b.name)), [automations, agentId])
  const proposals = visible.filter((item) => item.createdBy === 'agent' && item.pauseReason === 'needs_approval')
  const rest = visible.filter((item) => !proposals.includes(item))

  const act = async (id: string, work: () => Promise<void>) => {
    setBusy(id)
    setProblem(null)
    try { await work(); return true } catch (reason) { setProblem(rpcFailure(reason).message); return false } finally { setBusy(null) }
  }

  const card = (automation: Automation) => <ScheduleCard key={automation.id} automation={automation} agent={agentById.get(automation.agentId)} nowMs={nowMs} busy={busy === automation.id} allPaused={paused}
    onToggle={(enabled) => act(automation.id, () => props.onSetEnabled(automation.id, enabled))}
    onRunNow={() => void act(automation.id, () => props.onRunNow(automation.id))}
    onEdit={() => setEditing(automation)}
    onDelete={() => setDeleting(automation)}
    onLoadRuns={props.onLoadRuns}
    onOpenSession={props.onOpenSession} />

  const hireable = agents.some((agent) => !agent.archived)
  return <div {...frame} className="schedules-page" data-schedules-root>
    <div className="schedules-scroll"><Page title="Schedules" className="schedules-column" actions={<Button tone="primary" className="schedules-new" icon={<Plus size={14} aria-hidden="true" />} disabled={!connected || !hireable} onClick={() => { setStartFrom(null); setEditing('new') }}>New schedule</Button>}>
      <FlairBanner id="schedules" drawing="calendar" tone="amber" eyebrow="Schedules" title="Work that starts on its own" description="A morning brief, an inbox check, the tests overnight: an employee runs it on time and reports back." />
      {(connected && visible.length > 0 || paused) && <section className="schedules-global" aria-label="All schedules">
        <strong id="schedules-pause-all">Pause all schedules <HelpTip align="start" text="Schedules run only while Retinue is running and your computer is awake. Missed runs become one run when you're back." /></strong>
        <Switch checked={paused} label="Pause all schedules" settingKey="automations.paused" disabled={!connected} onSave={(next) => act('global', () => onSetPaused(next))} />
      </section>}
      {loadError && !problem && <LoadError title="The schedules could not be read" detail={loadError} />}
      {problem && <p className="schedules-problem" role="alert">{problem}</p>}
      {!connected && <p className="blob-muted" role="status">Connect to the local runtime to manage schedules.</p>}
      {connected && visible.length === 0 && <EmptyState className="schedules-empty" icon={CalendarClock} title="Nothing is scheduled yet" action={
        <ul className="schedules-templates" aria-label="Ideas to start from">{TEMPLATES.map((template) => <li key={template.id}>
          <button type="button" className="schedules-template" disabled={!hireable} onClick={() => { setStartFrom(template); setEditing('new') }}>
            <template.icon size={16} aria-hidden="true" /><span><strong>{template.title}</strong><small>{template.hint}</small></span>
          </button>
        </li>)}</ul>}>
        A schedule is work an {noun} starts by itself: check your email every morning, brief you on the news, run the tests overnight. Start from an idea or write your own.
      </EmptyState>}
      {proposals.length > 0 && <section aria-label={`Proposed by ${nouns}`} className="schedules-group">
        <h2>Proposed by your {nouns}</h2>
        <p className="schedules-note">These stay off until you approve them.</p>
        <ul className="schedules-list">{proposals.map(card)}</ul>
      </section>}
      {rest.length > 0 && <ul className="schedules-list" aria-label="Schedules">{rest.map(card)}</ul>}
    </Page></div>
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
    {deleting && <ConfirmDialog title={`Delete “${deleting.name}”?`} body="It will not run again. Conversations it already started stay where they are." confirmLabel="Delete" cancelLabel="Keep" tone="danger" onCancel={() => setDeleting(null)} onConfirm={async () => {
      const target = deleting
      setDeleting(null)
      await act(target.id, () => props.onDelete(target.id))
    }} />}
  </div>
}

function ScheduleCard({ automation, agent, nowMs, busy, allPaused, onToggle, onRunNow, onEdit, onDelete, onLoadRuns, onOpenSession }: {
  automation: Automation
  agent: Agent | undefined
  nowMs: number
  busy: boolean
  /** Every schedule is paused, so this one has no next run either. */
  allPaused: boolean
  onToggle: (enabled: boolean) => Promise<boolean>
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

  const next = automation.running ? 'Running now'
    : !automation.enabled ? pauseText(automation)
    : allPaused ? 'Paused with the rest'
    : automation.nextRunAt ? describeNextRun(automation.nextRunAt, nowMs)
    : 'No next run'
  const headingId = `schedule-${automation.id}`
  const spend = automation.spend?.basis === 'recent_runs' && formatUsd(automation.spend.projection) ? spendLine(automation.spend) : null
  const checkIn = formatUsd(automation.spendCheckUsd)
  const facts = [
    automation.approvalMode === 'plan' ? 'Read-only' : scheduleAccess(agent),
    automation.sessionMode === 'reuse' ? 'Keeps one conversation' : null,
    automation.skipUnchanged ? 'Skips when nothing changed' : null,
    automation.checkCommand ? 'Checks first for work' : null,
    automation.endsAt && automation.enabled ? `Ends ${formatDay(automation.endsAt, nowMs)}` : null,
    checkIn ? `Stops to ask at ${checkIn} a run` : null,
    spend,
  ].filter(Boolean).join(' · ')
  const reason = last ? runReasonText(last.reason) : ''

  return <li className={`schedule-card${automation.enabled ? '' : ' off'}${automation.running ? ' running' : ''}${open ? ' open' : ''}`}>
    <div className="schedule-row">
      <span className="schedule-face" aria-hidden="true">{agent && <BlobCanvas decorative color={agentColorHex(agent.color)} size={32} mood={automation.running ? 'working' : 'idle'} look={agentLook(agent)} label={agent.name} />}</span>
      <div className="schedule-main">
        <div className="schedule-line">
          <strong id={headingId} className="schedule-name" title={automation.name}>{automation.name}</strong>
          <span className="schedule-next" role="status">{next}</span>
        </div>
        <div className="schedule-line schedule-sub">
          <span className="schedule-when-text" title={scheduleCode(automation.schedule) ?? undefined}>{describeSchedule(automation.schedule, nowMs)} · {agent?.name ?? `Unknown ${noun}`}</span>
          {last && !automation.running && <span className="schedule-last"><span className={`schedule-outcome ${runTone(last.status)}`} title={reason || undefined}>{RUN_STATUS_LABEL[last.status] ?? last.status} {shortStamp(last.startedAt, nowMs)}</span>
            {needsManualRetry(last) && <button type="button" className="queue-link" disabled={busy} title={reason || undefined} onClick={onRunNow}>Retry</button>}</span>}
        </div>
      </div>
      <div className="schedule-tools">
        <button type="button" className="icon-button" aria-label={`Run ${automation.name} now`} title="Run now" disabled={busy || automation.running} onClick={onRunNow}><Play size={14} aria-hidden="true" /></button>
        <button type="button" className="icon-button" aria-label={`Edit ${automation.name}`} title="Edit" disabled={busy} onClick={onEdit}><Pencil size={14} aria-hidden="true" /></button>
        <button type="button" className="icon-button" aria-label={`Delete ${automation.name}`} title="Delete" disabled={busy} onClick={onDelete}><Trash2 size={14} aria-hidden="true" /></button>
      </div>
      {proposal
        ? <Button tone="primary" disabled={busy} onClick={() => void onToggle(true)}>Approve</Button>
        : <Switch checked={!!automation.enabled} labelledBy={headingId} onSave={onToggle} />}
      <button type="button" className={`icon-button schedule-expand${open ? ' open' : ''}`} aria-expanded={open} aria-label={`Run history for ${automation.name}`} title="Run history" onClick={() => setOpen((value) => !value)}><ChevronDown size={16} aria-hidden="true" /></button>
    </div>
    {proposal && <p className="schedule-proposal">{agent?.name ?? `An ${noun}`} proposed this. It stays off until you approve it.</p>}
    {open && <div className="schedule-history">
      <p className="schedule-prompt" title={automation.prompt}>{automation.prompt}</p>
      <p className="schedule-facts">{facts}</p>
      <WebhookPanel automationId={automation.id} name={automation.name} webhook={automation.webhook as WebhookState | undefined} onChanged={() => undefined} />
      {runsError && <p className="schedules-problem" role="alert">{runsError}</p>}
      {!runsError && runs === null && <LoadingBlock label="Loading…" lines={2} />}
      {runs && runs.length === 0 && <p className="blob-muted">No runs yet.</p>}
      {runs && runs.length > 0 && <ol className="schedule-runs">{runs.map((run) => <li key={run.id}>
        <i className={`run-dot ${runTone(run.status)}`} aria-hidden="true" />
        <span className="run-when">{formatDayTime(run.startedAt, nowMs)}</span>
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
  const [endsOn, setEndsOn] = useState(() => existing?.endsAt ? dayInput(new Date(existing.endsAt)) : '')
  const [check, setCheck] = useState(existing?.checkCommand ?? '')
  const [more, setMore] = useState(false)
  const [saving, setSaving] = useState(false)
  const [failure, setFailure] = useState<string | null>(null)

  const schedule = useMemo(() => draftToSchedule(draft), [draft])

  const valid = name.trim().length > 0 && name.trim().length <= 80 && prompt.trim().length > 0 && prompt.length <= 8000 && !!agentId && !!schedule && spendParsed.ok
  const set = (patch: Partial<ScheduleDraft>) => setDraft((current) => ({ ...current, ...patch }))
  // Folded choices still say what they are: what a run may do matters most when nobody is there.
  const access = scheduleAccess(agents.find((agent) => agent.id === agentId))
  const moreSummary = [approvalMode === 'plan' ? 'Read-only' : access, sessionMode === 'new' ? 'a new conversation each run' : 'one conversation', `stops after ${(RUNTIME_CHOICES.find((choice) => choice.value === maxRuntime)?.label ?? `${Math.round(Number(maxRuntime) / 60)} minutes`)}`].join(', ')
  const submit = async () => {
    if (!valid || !schedule || saving) return
    setSaving(true)
    setFailure(null)
    try {
      await onSave({ agentId, name: name.trim(), prompt: prompt.trim(), schedule, sessionMode, approvalMode, maxRuntimeSecs: Number(maxRuntime), skipUnchanged, spendCheckUsd: spendParsed.ok ? spendParsed.value : null,
        ...(endsOn || existing ? { endsAt: endsOn && draft.preset !== 'once' ? new Date(`${endsOn}T23:59:59`).toISOString() : null } : {}), ...(check.trim() || existing ? { checkCommand: check.trim() || null } : {}) })
    } catch (reason) {
      setFailure(rpcFailure(reason).message)
      setSaving(false)
    }
  }

  return <div className={`sheet-backdrop blob-dialog-backdrop ${entered ? 'is-entered' : ''}`}>
    <section ref={ref} className="blob-dialog schedule-dialog" role="dialog" aria-modal="true" aria-labelledby="schedule-dialog-title" tabIndex={-1}>
      <header className="schedule-dialog-head"><h2 id="schedule-dialog-title">{existing ? 'Edit schedule' : 'New schedule'}</h2></header>
      <div className="schedule-dialog-body">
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
      <button type="button" className="schedule-more" aria-expanded={more} onClick={() => setMore((value) => !value)}><ChevronDown size={14} aria-hidden="true" className={more ? 'open' : ''} /><span>More</span>{!more && <small>{moreSummary}</small>}</button>
      <Collapse open={more}><div className="schedule-more-fields">
      <fieldset className="schedule-modes">
        <legend>While it runs</legend>
        <label className="schedule-mode"><input type="radio" name="approval" checked={approvalMode === 'auto'} onChange={() => setApprovalMode('auto')} /><span><strong>{access}</strong><small>{access === 'Auto-approve' ? 'Everything runs. Deleting, secret files, leaving the project, and pushing or publishing wait for you.' : `Reads and edits inside the project run. Anything riskier is declined, because this ${noun} is not on Auto-approve.`}</small></span></label>
        <label className="schedule-mode"><input type="radio" name="approval" checked={approvalMode === 'plan'} onChange={() => setApprovalMode('plan')} /><span><strong>Read-only</strong><small>The {noun} looks and reports. It does not change anything.</small></span></label>
      </fieldset>
      <fieldset className="schedule-modes">
        <legend>Conversation</legend>
        <label className="schedule-mode"><input type="radio" name="session" checked={sessionMode === 'new'} onChange={() => setSessionMode('new')} /><span><strong>A new one each run</strong><small>Works in its own copy of the project when somebody already works there, and offers the changes for merge.</small></span></label>
        <label className="schedule-mode"><input type="radio" name="session" checked={sessionMode === 'reuse'} onChange={() => setSessionMode('reuse')} /><span><strong>Keep going in the same one</strong><small>Each run sees what earlier runs did. It always works in the project folder itself.</small></span></label>
      </fieldset>
      <div className="blob-field"><span>Stop a run after</span>
        <Select ariaLabel="Stop a run after" variant="field" value={maxRuntime} onChange={setMaxRuntime} options={RUNTIME_CHOICES} />
      </div>
      <label className="schedule-check"><input type="checkbox" checked={skipUnchanged} onChange={(event) => setSkipUnchanged(event.target.checked)} /><span><strong>Skip when nothing changed</strong><small>If the project has no new commit or edit since the last good run, the run is skipped and no model is called.</small></span></label>
      <label className="blob-field"><span>Spend check-in <HelpTip align="start" text="A check-in, not a budget. It counts only what the provider reports, so a run whose cost isn't reported is never stopped by it." /></span>
        <span className="schedule-money"><span aria-hidden="true">$</span><input inputMode="decimal" value={spendCheck} placeholder="Off" aria-invalid={!spendParsed.ok} onChange={(event) => setSpendCheck(event.target.value)} /></span>
        <small className={spendParsed.ok ? 'schedule-zone' : 'schedule-zone over'}>{spendParsed.ok ? 'A run stops and asks you once its reported cost reaches this. Leave it empty for no check-in.' : 'Give dollars, like 2.50, up to 10,000.'}</small>
      </label>
      {draft.preset !== 'once' && <label className="blob-field"><span>Last day</span>
        <input type="date" value={endsOn} min={dayInput(new Date())} onChange={(event) => setEndsOn(event.target.value)} />
        <small className="schedule-zone">The schedule switches itself off after this day. Leave it empty to keep it going.</small>
      </label>}
      <label className="blob-field"><span>Check first <HelpTip align="start" text="Runs in the project folder for up to a minute. Exit code 1 skips the run. Any other result, or a check that does not work, lets it go ahead." /></span>
        <input value={check} maxLength={1000} spellCheck={false} placeholder="git fetch -q && git log HEAD..@{u} --oneline | grep -q ." onChange={(event) => setCheck(event.target.value)} />
        <small className="schedule-zone">A command that says whether there is work. When it finds none, the run is skipped and no model is called.</small>
      </label>
      {draft.preset !== 'once' && <p className="schedule-zone">Times are in {draft.timezone.replaceAll('_', ' ')}.</p>}
      </div></Collapse>
      </div>
      <footer className="blob-dialog-actions schedule-dialog-foot">
        {failure && <p className="schedules-problem" role="alert">{failure}</p>}
        <Button onClick={close}>Cancel</Button>
        <Button tone="primary" busy={saving} disabled={!valid} onClick={() => void submit()}>{existing ? 'Save' : 'Create schedule'}</Button>
      </footer>
    </section>
  </div>
}
