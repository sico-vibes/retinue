// The task form: every field the daemon lets the owner set on a draft (text, images, project, bot, when it runs, time limit).
// One form serves "New task" and editing a draft, so the two cannot drift apart.
import { useEffect, useMemo, useRef, useState, type ClipboardEvent, type DragEvent } from 'react'
import { ChevronDown, ImagePlus, X } from 'lucide-react'
import type { Agent, BoardTask, Project } from '../types'
import { stagePromptAttachment } from '../tauri'
import { rpcFailure } from '../executionContract'
import { AttachmentTray, MAX_COMPOSER_ATTACHMENTS, prepareImageBytes, type ComposerAttachment } from './ComposerControls'
import { ScheduleWhen } from './ScheduleWhen'
import { Select } from './Select'
import { useWorkMode } from './workMode'
import { defaultDraft, draftToSchedule, localTimeZone, scheduleToDraft, type ScheduleDraft, type SchedulePreset } from './automationSchedule'
import { previewSchedule } from './schedulePreview'
import { SCHEDULE_DISCLAIMER, SCHEDULE_OUTCOME_LABEL, TIME_LIMIT_CHOICES, assignableAgents } from './taskModel'
import type { TaskInput } from './useTasks'
import { Button } from './parts'
import { Collapse } from './Collapse'
import { formatTime } from './clock'

type When = 'now' | 'once' | 'repeat'
type ImageDraft = ComposerAttachment & { storedId?: string }

const REPEAT_PRESETS: readonly SchedulePreset[] = ['daily', 'weekdays', 'weekly', 'hours', 'custom']
const WHEN_OPTIONS: ReadonlyArray<{ value: When; label: string }> = [{ value: 'now', label: 'Now' }, { value: 'once', label: 'Once' }, { value: 'repeat', label: 'Repeat' }]

const TITLE_MAX = 120
/** One field holds the whole task: its first line is the title the board shows, the rest is the brief. */
export function splitTask(text: string): { title: string; brief: string } {
  const [first = '', ...rest] = text.trim().split('\n')
  const line = first.trim()
  if (line.length <= TITLE_MAX) return { title: line, brief: rest.join('\n').trim() }
  // A first line too long for a title is cut at a word for the board, and the brief keeps all of it.
  const cut = line.slice(0, TITLE_MAX - 1)
  return { title: `${(cut.includes(' ') ? cut.slice(0, cut.lastIndexOf(' ')) : cut).trimEnd()}…`, brief: text.trim() }
}
export function joinTask(title: string, brief: string): string {
  if (!brief) return title
  if (title.endsWith('…') && brief.startsWith(title.slice(0, -1))) return brief
  return title ? `${title}\n\n${brief}` : brief
}

function initialWhen(task: BoardTask | null | undefined): When {
  return task?.schedule?.kind === 'once' ? 'once' : task?.schedule?.kind === 'cron' ? 'repeat' : 'now'
}

export function TaskForm({ task, agentId, agents, projects, connected, heading, headingId, submitLabel, startLabel, onCancel, onSubmit, loadImage, onDiscard, startsNote }: {
  task?: BoardTask | null
  /** The employee a new task starts with, when it was opened from them. */
  agentId?: string
  agents: readonly Agent[]
  projects: readonly Project[]
  connected: boolean
  heading: string
  headingId: string
  submitLabel: string
  /** A second button beside `submitLabel` while "Now" and an employee are chosen: saving also starts the task. */
  startLabel: string
  onCancel: () => void
  /** `start` is the bot to hand the task to straight away ("Now" with a bot chosen), else null. */
  onSubmit: (input: TaskInput, start: Agent | null) => Promise<void>
  loadImage?: (taskId: string, imageId: string) => Promise<string>
  /** What "start" would do with this employee right now: start at once, or wait in its line. */
  startsNote?: (agent: Agent) => string | null
  /** Drops the draft (only an existing task has one). */
  onDiscard?: () => Promise<void>
}) {
  // Professional mode says what runs the task, not who (owner, 28 November 2026).
  const runWith = useWorkMode() === 'professional' ? 'Run with' : 'Employee'
  const bots = useMemo(() => assignableAgents(agents), [agents])
  const [text, setText] = useState(() => joinTask(task?.title ?? '', task?.brief ?? ''))
  const { title, brief } = useMemo(() => splitTask(text), [text])
  const [doneGoal, setDoneGoal] = useState(task?.doneGoal ?? '')
  const [reportBack, setReportBack] = useState(task?.reportBack ?? '')
  const [projectId, setProjectId] = useState(task?.projectId ?? '')
  const [botId, setBotId] = useState(task?.scheduleAgentId ?? task?.assigneeAgentId ?? agentId ?? '')
  const [when, setWhen] = useState<When>(initialWhen(task))
  const [draft, setDraft] = useState<ScheduleDraft>(() => task?.schedule ? scheduleToDraft(task.schedule.kind === 'once' ? { kind: 'once', at: task.schedule.at } : task.schedule) : { ...defaultDraft(localTimeZone()), preset: 'daily' })
  const [limit, setLimit] = useState(String(task?.maxRuntimeSecs ?? 1800))
  const [estimate, setEstimate] = useState(task?.estimateMinutes ? String(task.estimateMinutes) : '')
  const [images, setImages] = useState<ImageDraft[]>(() => (task?.images ?? []).map((image) => ({ id: `stored:${image.id}`, storedId: image.id, name: image.name, previewUrl: '', path: null, status: 'ready' as const })))
  const [details, setDetails] = useState(() => !!(task && (task.doneGoal || task.reportBack || task.estimateMinutes || (task.maxRuntimeSecs ?? 1800) !== 1800)))
  const imagesRef = useRef(images)
  imagesRef.current = images
  const [saving, setSaving] = useState(false)
  const [failure, setFailure] = useState<string | null>(null)
  const fileInput = useRef<HTMLInputElement>(null)

  // Kept images show their stored thumbnail; each is fetched once.
  const taskId = task?.id
  useEffect(() => {
    if (!taskId || !loadImage) return
    let live = true
    for (const image of images) {
      if (!image.storedId || image.previewUrl) continue
      void loadImage(taskId, image.storedId).then((url) => { if (live) setImages((current) => current.map((item) => item.id === image.id ? { ...item, previewUrl: url } : item)) }).catch(() => undefined)
    }
    return () => { live = false }
  }, [taskId]) // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => () => { for (const image of imagesRef.current) if (image.previewUrl.startsWith('blob:')) URL.revokeObjectURL(image.previewUrl) }, [])

  const addFiles = (files: File[]) => {
    const pictures = files.filter((file) => file.type.startsWith('image/'))
    if (files.length && !pictures.length) { setFailure('Only images can be attached.'); return }
    const room = Math.max(0, MAX_COMPOSER_ATTACHMENTS - imagesRef.current.length)
    if (pictures.length > room) setFailure(`A task can include up to ${MAX_COMPOSER_ATTACHMENTS} images.`)
    else setFailure(null)
    for (const file of pictures.slice(0, room)) {
      const id = `new:${Date.now()}-${Math.random().toString(36).slice(2)}`
      const name = file.name && file.name !== 'image.png' ? file.name : `Pasted image ${formatTime(new Date())}.png`
      setImages((current) => [...current, { id, name, previewUrl: URL.createObjectURL(file), path: null, status: 'staging' }])
      void prepareImageBytes(file).then(stagePromptAttachment).then((path) => {
        setImages((current) => current.map((item) => item.id === id ? { ...item, path, status: 'ready' } : item))
      }).catch((reason) => {
        setImages((current) => current.map((item) => item.id === id ? { ...item, status: 'error', error: reason instanceof Error ? reason.message : String(reason) } : item))
      })
    }
  }
  const removeImage = (id: string) => setImages((current) => current.filter((item) => { if (item.id === id && item.previewUrl.startsWith('blob:')) URL.revokeObjectURL(item.previewUrl); return item.id !== id }))
  const onPaste = (event: ClipboardEvent<HTMLElement>) => {
    const files = Array.from(event.clipboardData.files).filter((file) => file.type.startsWith('image/'))
    if (files.length) { event.preventDefault(); addFiles(files) }
  }
  const onDrop = (event: DragEvent<HTMLElement>) => {
    const files = Array.from(event.dataTransfer.files)
    if (files.length) { event.preventDefault(); addFiles(files) }
  }

  const schedule = useMemo(() => when === 'now' ? null : draftToSchedule(draft), [when, draft])
  const bot = bots.find((agent) => agent.id === botId) ?? null
  const staging = images.some((item) => item.status === 'staging')
  const brokenImage = images.some((item) => item.status === 'error')
  const timed = when !== 'now'
  const estimateNumber = estimate.trim() ? Number(estimate) : null
  const estimateOk = estimateNumber === null || (Number.isInteger(estimateNumber) && estimateNumber >= 1 && estimateNumber <= 10080)
  const valid = title.length > 0 && brief.length <= 12000 && estimateOk && (!timed || (!!schedule && !!bot)) && !staging && !brokenImage
  const hint = brief.length > 12000 ? `That is ${brief.length} characters. A task holds 12000.` : !title ? null : staging ? 'Preparing your images…' : brokenImage ? 'Remove the image that could not be attached.' : timed && !bot ? 'Choose the employee that runs this task.' : timed && !schedule ? 'Choose a valid time.' : !estimateOk ? 'Estimate is a whole number of minutes.' : null
  const limitOptions = TIME_LIMIT_CHOICES.some((choice) => String(choice.value) === limit) ? TIME_LIMIT_CHOICES : [...TIME_LIMIT_CHOICES, { value: Number(limit), label: `${Math.round(Number(limit) / 60)} minutes` }]

  const canStart = !timed && !!bot
  const submit = async (start: boolean) => {
    if (!valid || saving || !connected) return
    if (start && !canStart) { setFailure(timed ? 'The schedule starts this task. Press Enter to add it.' : 'Choose an employee to start it now.'); return }
    setSaving(true); setFailure(null)
    const input: TaskInput = {
      title, brief, doneGoal: doneGoal.trim(), reportBack: reportBack.trim(), projectId: projectId || null,
      estimateMinutes: estimateNumber, maxRuntimeSecs: Number(limit),
      attachments: images.filter((item) => item.status === 'ready').map((item) => item.storedId ? { id: item.storedId } : { path: item.path as string, name: item.name }),
      schedule: timed ? schedule : null, scheduleAgentId: timed ? botId : null,
    }
    try { await onSubmit(input, start ? bot : null) }
    catch (reason) { setFailure(rpcFailure(reason).message); setSaving(false) }
  }
  const switchWhen = (next: When) => {
    setWhen(next)
    setDraft((current) => next === 'once' ? { ...current, preset: 'once' } : next === 'repeat' && current.preset === 'once' ? { ...current, preset: 'daily' } : current)
  }

  return <div className="task-form" onPaste={onPaste} onDragOver={(event) => { if (event.dataTransfer.types.includes('Files')) event.preventDefault() }} onDrop={onDrop}>
    <header className="task-form-head"><h2 id={headingId}>{heading}</h2><button type="button" className="icon-button" aria-label="Close" onClick={onCancel}><X size={16} aria-hidden="true" /></button></header>
    <div className="task-form-body">
      <textarea data-dialog-initial-focus className="task-form-text" rows={4} value={text} aria-label="What needs doing?" placeholder="What needs doing?" aria-describedby={`${headingId}-keys`} onChange={(event) => setText(event.target.value)}
        onKeyDown={(event) => { if (event.key !== 'Enter' || event.shiftKey || event.nativeEvent.isComposing) return; event.preventDefault(); void submit(event.ctrlKey || event.metaKey) }} />
      <AttachmentTray attachments={images} onRemove={removeImage} />
      {timed && <div className="task-form-when">
        <ScheduleWhen draft={draft} onChange={(patch) => setDraft((current) => ({ ...current, ...patch }))} schedule={schedule} onPreview={previewSchedule} presets={when === 'once' ? ['once'] : REPEAT_PRESETS} />
        <small className="task-hint">{SCHEDULE_DISCLAIMER}</small>
        {task?.scheduleLastOutcome && <small className="task-hint">Last time: {SCHEDULE_OUTCOME_LABEL[task.scheduleLastOutcome] ?? task.scheduleLastOutcome}.</small>}
      </div>}
      <button type="button" className="task-details-toggle" aria-expanded={details} onClick={() => setDetails((open) => !open)}><ChevronDown size={14} aria-hidden="true" className={details ? 'open' : ''} />{details ? 'Hide details' : 'Add details'}</button>
      <Collapse open={details}><div className="task-form-details">
        <label className="blob-field"><span>Done when</span><input value={doneGoal} maxLength={4000} placeholder="A draft is in docs/releases" onChange={(event) => setDoneGoal(event.target.value)} /></label>
        <label className="blob-field"><span>Report back</span><input value={reportBack} maxLength={4000} placeholder="A short summary and the files changed" onChange={(event) => setReportBack(event.target.value)} /></label>
        <div className="task-field-row">
          <div className="blob-field"><span>Stop a run after</span><Select ariaLabel="Stop a run after" variant="field" value={limit} onChange={setLimit} options={limitOptions.map((choice) => ({ value: String(choice.value), label: choice.label }))} /></div>
          <label className="blob-field"><span>Estimate (minutes)</span><input inputMode="numeric" value={estimate} placeholder="Optional" onChange={(event) => setEstimate(event.target.value.replace(/[^0-9]/g, ''))} /></label>
        </div>
      </div></Collapse>
      {failure && <p className="tasks-problem" role="alert">{failure}</p>}
      {(hint ?? (canStart ? startsNote?.(bot) : null)) && <p className="task-hint" role="status">{hint ?? startsNote?.(bot!)}</p>}
    </div>
    <footer className="task-form-foot">
      <div className="task-form-chips">
        <Select ariaLabel={runWith} variant="muted" align="left" menuPlacement="top" value={botId} placeholder={runWith} onChange={setBotId} options={[...(timed ? [] : [{ value: '', label: 'Choose later' }]), ...bots.map((agent) => ({ value: agent.id, label: agent.name }))]} />
        <Select ariaLabel="When" variant="muted" align="left" menuPlacement="top" value={when} onChange={(value) => switchWhen(value as When)} options={WHEN_OPTIONS} />
        {projects.length > 0 && <Select ariaLabel="Project" variant="muted" align="left" menuPlacement="top" value={projectId} placeholder="No project" onChange={setProjectId} options={[{ value: '', label: 'No project' }, ...projects.map((project) => ({ value: project.id, label: project.name }))]} />}
        <button type="button" className="icon-button task-add-image" aria-label="Add image" title={`Add an image. You can also paste or drop up to ${MAX_COMPOSER_ATTACHMENTS}.`} disabled={images.length >= MAX_COMPOSER_ATTACHMENTS} onClick={() => fileInput.current?.click()}><ImagePlus size={16} aria-hidden="true" /></button>
        <input ref={fileInput} type="file" accept="image/png,image/jpeg,image/gif,image/webp" multiple hidden tabIndex={-1} aria-hidden="true" onChange={(event) => { const files = Array.from(event.currentTarget.files ?? []); event.currentTarget.value = ''; if (files.length) addFiles(files) }} />
      </div>
      <div className="task-action-buttons">
        <span className="sr-only" id={`${headingId}-keys`}>Enter saves the task. Ctrl and Enter saves it and starts it. Shift and Enter starts a new line.</span>
        {onDiscard && <Button tone="quiet" className="task-discard" disabled={saving} onClick={() => { setSaving(true); setFailure(null); void onDiscard().catch((reason) => { setFailure(rpcFailure(reason).message); setSaving(false) }) }}>Discard task</Button>}
        <Button tone={canStart ? 'neutral' : 'primary'} title="Enter" busy={saving && !canStart} disabled={!valid || saving || !connected} onClick={() => void submit(false)}>{submitLabel}</Button>
        {canStart && <Button tone="primary" title="Ctrl+Enter" busy={saving} disabled={!valid || !connected} onClick={() => void submit(true)}>{startLabel}</Button>}
      </div>
    </footer>
  </div>
}
