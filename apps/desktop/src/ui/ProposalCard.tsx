// A Manager proposal in the conversation: what it wants to create or do, with
// the fields you can change before you approve. Nothing happens until you
// choose Approve; Reject tells the CEO no.
import { lazy, Suspense, useState } from 'react'
import { BlobCanvas } from '../blob/BlobCanvas'
import type { BlobLook } from '../blob/look'
import { Archive, BookOpen, Bot, Bug, FolderPlus, GitMerge, ListChecks, Pencil, ShieldCheck, Star, UserCog, UserMinus, UserPlus, Users } from 'lucide-react'
import { agentColorHex } from './agentColor'
import { announceMembersChanged } from './projectMembers'
import { asPhoto } from '../blob/photos'
import type { Agent, JsonRecord, PermissionRequest, Project, Runtime } from '../types'
import { parseModelCatalog, rpcFailure } from '../executionContract'
import { useCachedRpc } from './catalogCache'
import { HiddenModelsNotice } from './HiddenModelsNotice'
import { modelsForPicker, modelVisibilityLabel, useModelVisibility } from './modelVisibility'
import { friendlyErrorText } from './errorCopy'
import { openProjectFolder, rpc, setActiveRuntime, setActiveSession } from '../tauri'
import { Select } from './Select'
import { providerBrand } from './providerBrand'
import { ProposedPlaybook } from './PlaybookDiff'
import { AutoMergeSwitch, MergeBranches, MergeProposal } from './MergeProposal'
import { agentLook } from '../blob/look'
import { FieldLabel } from './FieldLabel'
import './proposalCard.css'

const PresetHireAvatar = lazy(() => import('./PresetHireAvatar').then((module) => ({ default: module.PresetHireAvatar })))

type Decision = 'approve' | 'reject'

const KIND_LABEL: Record<string, { title: string; Icon: typeof Bot }> = {
  project: { title: 'Create a project', Icon: FolderPlus },
  bot: { title: 'Create an employee', Icon: Bot },
  task: { title: 'Assign a task', Icon: ListChecks },
  playbook: { title: 'Update its playbook', Icon: BookOpen },
  profile: { title: 'Change something it knows about you', Icon: UserCog },
  permission: { title: 'Change an employee\'s permission', Icon: ShieldCheck },
  merge: { title: 'Merge a task', Icon: GitMerge },
  hire: { title: 'Hire an employee', Icon: UserPlus },
}

const text = (value: unknown) => typeof value === 'string' ? value : ''

/** The CEO's group cards (15 December 2026): one title per action, as `groups::describe_proposal` words them. */
const GROUP_TITLE: Record<string, { title: string; Icon: typeof Bot }> = {
  create: { title: 'Create a group', Icon: Users },
  add_member: { title: 'Add someone to a group', Icon: UserPlus },
  remove_member: { title: 'Remove someone from a group', Icon: UserMinus },
  set_lead: { title: 'Change a group\'s lead', Icon: Star },
  rename: { title: 'Rename a group', Icon: Pencil },
  archive: { title: 'Archive a group', Icon: Archive },
}

/** The same words for a bot's permission in the create and update cards. */
const permissionLabel = (value: unknown) => text(value) === 'auto' ? 'Auto' : 'Ask first'

/** A folder name made from the project name: no characters Windows forbids. */
export function folderNameFor(name: string): string {
  return name.trim().replace(/[<>:"/\\|?*\u0000-\u001f]+/g, '-').replace(/[-. ]+$/, '') || 'New project'
}

/**
 * FIX39 P6 audit finding 4: a task's named project is matched by the daemon by
 * id, by a trimmed, case-insensitive name, or by a tag only one project carries
 * (`team::project_named`). The card must resolve it the same way, or it shows "—"
 * while the delegated bot still runs and writes in that project's folder. Undefined
 * means the name matches nothing (the daemon will refuse it).
 */
export function projectForDraft(projects: readonly Project[], name: string | undefined): Project | undefined {
  const wanted = (name ?? '').trim().replace(/^#+/, '').trim()
  if (!wanted) return undefined
  const lower = wanted.toLowerCase()
  const named = projects.find((project) => project.id === wanted || project.name.trim().toLowerCase() === lower)
  if (named) return named
  const tagged = projects.filter((project) => (project.tags ?? []).some((tag) => tag.toLowerCase() === lower))
  return tagged.length === 1 ? tagged[0] : undefined
}

/** The full path of a new project folder inside the chosen parent. */
export function joinFolder(parent: string, name: string): string {
  const separator = parent.includes('\\') ? '\\' : '/'
  return `${parent.replace(/[\\/]+$/, '')}${separator}${folderNameFor(name)}`
}

/** Only the fields the owner changed, as the `edits` proposal.decide takes. */
export function proposalEdits(original: JsonRecord, edited: JsonRecord): JsonRecord | undefined {
  const changes: JsonRecord = {}
  for (const [key, value] of Object.entries(edited)) {
    if (JSON.stringify(value) !== JSON.stringify(original[key])) changes[key] = value
  }
  return Object.keys(changes).length ? changes : undefined
}

export function ProposalCard({ request, managerName = 'The CEO', projects, runtimes = [], agents = [], siblings = [], onReviewChanges, onDecided, onError }: {
  request: PermissionRequest
  /** Opens the changes a merge would bring, before it is decided. */
  onReviewChanges?: (sessionId: string) => void
  /** The owner's employees, for the merge card's portrait of who did the task. */
  agents?: readonly Agent[]
  /** Other waiting proposals in the same group: hire candidates for Hire all, or the tasks of one batch for Approve all. */
  siblings?: readonly PermissionRequest[]
  managerName?: string
  projects: readonly Project[]
  runtimes?: readonly Runtime[]
  onDecided?: (decision: Decision) => void
  onError?: (message: string) => void
}) {
  const proposal = request.proposal
  const original = (proposal?.payload ?? {}) as JsonRecord
  const [draft, setDraft] = useState<JsonRecord>(original)
  const [editing, setEditing] = useState(false)
  const [busy, setBusy] = useState(false)
  const [decisionError, setDecisionError] = useState<string | null>(null)
  const runtime = runtimes.find((item) => item.provider === draft.provider)
  const modelsQuery = useCachedRpc('runtime.models', editing && proposal?.kind === 'bot' && runtime ? { runtimeId: runtime.id } : null)
  const catalog = modelsQuery.value === undefined ? null : parseModelCatalog(modelsQuery.value)
  const { hidden } = useModelVisibility()
  const modelProvider = catalog?.provider || runtime?.provider || text(draft.provider)
  const picker = modelsForPicker(catalog?.models ?? [], modelProvider, hidden, text(draft.model))
  if (!proposal) return null
  const kind = String(proposal.kind)
  const updating = draft.action === 'update' && (kind === 'bot' || kind === 'project')
  const opening = kind === 'task' && draft.action === 'open'
  // The CEO asks to open a GitHub issue (9 November 2026): read-only, shown exactly as it will be posted.
  const issue = kind === 'task' && draft.action === 'issue'
  // FIX39 P10: a merge card has no fields to edit; it offers merge, keep or discard.
  const merging = kind === 'merge'
  const mergeAgent = merging ? agents.find((agent) => agent.name.trim().toLowerCase() === text(draft.botName).trim().toLowerCase()) : undefined
  const hiring = kind === 'hire'
  // A task assignment can be one of several from the same CEO turn or named batch.
  const assigning = kind === 'task' && !opening && !issue
  const groupId = text(draft.groupId)
  const hireGroup = hiring ? siblings.filter((item) => item.proposal?.kind === 'hire') : []
  // What a hire runs on (Paperclip's hire payload, 14 December 2026): an existing employee keeps its own coding agent and
  // model; one made from a preset starts on the CEO's, unless the card was edited to name another.
  const hireSource = hiring ? (text(draft.agentId) ? agents.find((agent) => agent.id === text(draft.agentId)) : agents.find((agent) => agent.systemRole === 'manager')) : undefined
  const hireRuntime = hiring ? runtimes.find((item) => item.id === (text(draft.runtimeId) || hireSource?.runtimeId)) : undefined
  const hireModel = hiring ? text(draft.model) || hireSource?.model || '' : ''
  const taskGroup = assigning ? siblings.filter((item) => item.proposal?.kind === 'task') : []
  const grouping = kind === 'group'
  const groupAction = grouping ? text(draft.action) : ''
  // A new group needs a project with a folder; the card asks for one when the CEO named none (groups.rs refuses otherwise).
  const groupProjects = grouping && groupAction === 'create' ? projects.filter((project) => typeof project.path === 'string' && project.path) : []
  const groupProject = groupProjects.find((project) => project.id === text(draft.projectId))
  const needsGroupProject = grouping && groupAction === 'create' && !groupProject
  const agentName = (id: string) => agents.find((agent) => agent.id === id)?.name ?? 'An employee'
  const { title, Icon } = grouping ? GROUP_TITLE[groupAction] ?? { title: 'Change a group', Icon: Users } : updating
    ? { title: kind === 'bot' ? 'Update an employee' : 'Update a project', Icon: Pencil }
    : opening ? { title: 'Open a conversation', Icon: ListChecks }
    : issue ? { title: 'Open a GitHub issue', Icon: Bug }
      : KIND_LABEL[kind] ?? { title: 'Do something', Icon: Pencil }
  const set = (key: string, value: unknown) => setDraft((current) => ({ ...current, [key]: value }))
  const folder = (draft.folder ?? {}) as JsonRecord
  const needsFolder = kind === 'project' && !updating && folder.mode === 'new' && !text(folder.path)
  // FIX39 P6 audit finding 4: the task's folder line uses the same match as the
  // daemon (id or trimmed, case-insensitive name), so the card never understates
  // where an approved task may write.
  const taskProject = kind === 'task' ? projectForDraft(projects, text(draft.project)) : undefined
  const decide = async (decision: Decision, discard?: boolean) => {
    setBusy(true)
    setDecisionError(null)
    try {
      const edits = decision === 'approve' ? proposalEdits(original, draft) : undefined
      const result = await rpc<{ result?: { sessionId?: string; runtimeId?: string; action?: string } }>('proposal.decide', { id: proposal.id, decision, ...(edits ? { edits } : {}), ...(discard ? { discard: true } : {}) })
      if (decision === 'approve' && opening && result.result?.action === 'open' && result.result.sessionId) {
        if (result.result.runtimeId) await setActiveRuntime(result.result.runtimeId)
        await setActiveSession(result.result.sessionId)
      }
      if (hiring && decision === 'approve') announceMembersChanged()
      onDecided?.(decision)
    } catch (reason) {
      const raw = reason instanceof Error ? reason.message : typeof reason === 'string' ? reason : ''
      const message = /model is not available in this runtime catalog/i.test(raw)
        ? 'This model is not available for the selected coding agent. Edit the proposal and choose an available model.'
        // A refused merge says what is in the way (another branch, unsaved work, a conflict): the owner needs those words.
        : merging && raw ? rpcFailure(reason).message
        : raw ? friendlyErrorText(raw) : 'Could not complete this proposal. Check your connection and try again.'
      setDecisionError(message)
      onError?.(message)
    } finally { setBusy(false) }
  }
  // Git could not join the two sides. The employee that did the work knows its own changes, so it brings
  // the base in and resolves; this card stays for the owner's next approval.
  const conflicted = merging && !!decisionError && /could not be merged cleanly/i.test(decisionError) && !!text(draft.conversation)
  const [asked, setAsked] = useState(false)
  const askToResolve = async () => {
    setBusy(true)
    try {
      await rpc('session.prompt', { sessionId: text(draft.conversation), text: `Your branch ${text(draft.branch)} can no longer be merged cleanly into ${text(draft.baseBranch)}. In your own copy of the project, merge ${text(draft.baseBranch)} into your branch and resolve each conflict so that the work of both sides is kept. Run the checks that cover the files you changed. Then tell me which files conflicted and what you chose. Do not push, and leave the project's own folder alone.` })
      setAsked(true)
      setDecisionError(null)
    } catch (reason) { setDecisionError(friendlyErrorText(reason instanceof Error ? reason.message : String(reason))) } finally { setBusy(false) }
  }
  const hireAll = async () => {
    setBusy(true)
    setDecisionError(null)
    try {
      for (const item of [request, ...hireGroup]) if (item.proposal?.id) await rpc('proposal.decide', { id: item.proposal.id, decision: 'approve' })
      announceMembersChanged()
      onDecided?.('approve')
    } catch (reason) {
      const message = friendlyErrorText(reason instanceof Error ? reason.message : String(reason))
      setDecisionError(message)
      onError?.(message)
    } finally { setBusy(false) }
  }
  const approveAllTasks = async () => {
    if (!groupId) return
    setBusy(true)
    setDecisionError(null)
    try {
      await rpc('proposal.decideAll', { groupId })
      onDecided?.('approve')
    } catch (reason) {
      const raw = reason instanceof Error ? reason.message : typeof reason === 'string' ? reason : ''
      const message = raw ? friendlyErrorText(raw) : 'Could not complete this proposal. Check your connection and try again.'
      setDecisionError(message)
      onError?.(message)
    } finally { setBusy(false) }
  }
  const chooseParent = async () => {
    const parent = await openProjectFolder()
    if (parent) set('folder', { ...folder, mode: 'new', path: joinFolder(parent, text(draft.name)) })
  }
  // Nothing to say, nothing shown: an empty field appears only while editing.
  const field = (key: string, label: string, options: { multiline?: boolean; max?: number } = {}) => !editing && !text(draft[key]) ? null : <label className="proposal-field">
    <FieldLabel>{label}</FieldLabel>
    {editing
      ? options.multiline
        ? <textarea rows={4} maxLength={options.max} value={text(draft[key])} onChange={(event) => set(key, (key === 'model' || key === 'thinking') && !event.target.value ? null : event.target.value)} />
        : <input maxLength={options.max} value={text(draft[key])} onChange={(event) => set(key, (key === 'model' || key === 'thinking') && !event.target.value ? null : event.target.value)} />
      : <p className={options.multiline ? 'proposal-value multiline' : 'proposal-value'}>{text(draft[key]) || '—'}</p>}
  </label>

  const lookPreview = (value: unknown) => <div className="proposal-field">
    <span>Look</span>
    <BlobCanvas color="#a7f3d0" size={56} decorative track={false} label="Proposed look" look={value as BlobLook | null} />
    <p className="proposal-value">{text((value as JsonRecord | null)?.shape) || 'Default look'}</p>
  </div>

  return <section className={`proposal-card ${editing ? 'editing' : ''}`} aria-label={`${managerName} proposes: ${title}`}>
    <header className="proposal-head">
      <span className="proposal-icon" aria-hidden="true"><Icon size={15} /></span>
      <div><small>{managerName} proposes</small><strong>{title}</strong></div>
      {merging && <MergeBranches draft={draft} />}
      {kind !== 'playbook' && !opening && !merging && !hiring && (!grouping || groupAction === 'create' || groupAction === 'rename') && <button type="button" className="ghost-button small" aria-pressed={editing} onClick={() => setEditing((value) => !value)}><Pencil size={12} aria-hidden="true" />{editing ? 'Done editing' : 'Edit'}</button>}
    </header>
    <div className="proposal-body">
      {hiring && <div className="proposal-hire">
        <Suspense fallback={<BlobCanvas color={agentColorHex(text(draft.color) || 'violet')} size={44} look={{ shape: 'circle', photo: asPhoto(text(draft.photo)) }} label={text(draft.nickname) || 'Employee'} decorative />}><PresetHireAvatar presetId={text(draft.presetId)} color={text(draft.color)} photo={text(draft.photo)} label={text(draft.nickname) || 'Employee'} /></Suspense>
        <div className="proposal-hire-copy">
          <strong>{text(draft.nickname) || text(draft.botName) || 'An employee'}</strong>
          <span>{[text(draft.role), text(draft.projectName) ? `into ${text(draft.projectName)}` : ''].filter(Boolean).join(' · ')}</span>
          {text(draft.reason) && <p>{text(draft.reason)}</p>}
          {hireRuntime && <span className="proposal-hire-fact">Runs on {providerBrand(hireRuntime.provider).name}{hireModel ? ` · ${hireModel}` : ''}{!text(draft.agentId) && !text(draft.runtimeId) ? ', like the CEO' : ''}</span>}
          {text(draft.firstTask) && <span className="proposal-hire-fact">First task: {text(draft.firstTask)}</span>}
        </div>
      </div>}
      {hiring && hireGroup.length > 0 && <p className="proposal-hint">{hireGroup.length} more {hireGroup.length === 1 ? 'candidate is' : 'candidates are'} waiting after this one.</p>}
      {assigning && taskGroup.length > 0 && <p className="proposal-hint">{taskGroup.length} more {taskGroup.length === 1 ? 'task is' : 'tasks are'} waiting after this one.</p>}
      {grouping && <>
        {(groupAction === 'create' || groupAction === 'rename') && field('name', groupAction === 'rename' ? 'New name' : 'Name', { max: 80 })}
        {groupAction !== 'create' && <div className="proposal-field"><FieldLabel>Group</FieldLabel><p className="proposal-value">{text(draft.groupName) || '—'}</p></div>}
        {text(draft.agentName) && <div className="proposal-field"><FieldLabel>Employee</FieldLabel><p className="proposal-value">{text(draft.agentName)}{groupAction === 'remove_member' ? (text(draft.mode) === 'stop' ? ' · their running group turn stops' : ' · a running group turn finishes first') : ''}</p></div>}
        {groupAction === 'create' && <>
          <div className="proposal-field"><FieldLabel>Project</FieldLabel>
            {groupProjects.length
              ? <Select ariaLabel="Project" variant="field" align="left" value={groupProject?.id ?? ''} placeholder="Choose a project" onChange={(value) => setDraft((current) => ({ ...current, projectId: value, projectName: projects.find((project) => project.id === value)?.name ?? '' }))} options={groupProjects.map((project) => ({ value: project.id, label: project.name }))} />
              : <p className="proposal-value">No project has a folder yet. Add one in Projects first.</p>}
          </div>
          <div className="proposal-field"><FieldLabel>Members</FieldLabel><p className="proposal-value">{(Array.isArray(draft.memberIds) ? draft.memberIds : []).map((id) => agentName(String(id)) + (String(id) === text(draft.leadId) ? ' (lead)' : '')).join(', ') || 'Nobody yet'}</p></div>
        </>}
        {groupAction === 'archive' && <p className="proposal-hint">The thread and every member's own conversation stay; nobody can post in it again.</p>}
      </>}
      {kind === 'project' && !updating && <>
        {field('name', 'Name', { max: 80 })}
        {field('description', 'What it is for', { multiline: true, max: 500 })}
        <div className="proposal-field"><FieldLabel>Folder</FieldLabel>
          <p className="proposal-value mono">{text(folder.path) || (folder.mode === 'new' ? 'A new folder — choose where it goes' : '—')}</p>
          {folder.mode === 'new' && <button type="button" className="secondary-button small" onClick={() => void chooseParent()}><FolderPlus size={12} aria-hidden="true" />{text(folder.path) ? 'Choose another place' : 'Choose where'}</button>}
        </div>
      </>}
      {kind === 'bot' && !updating && <>
        {field('name', 'Name', { max: 40 })}
        {field('role', 'Role', { max: 40 })}
        {field('description', 'What it does', { max: 255 })}
        {field('instructions', 'Instructions', { multiline: true, max: 4000 })}
        <div className="proposal-row">
          <label className="proposal-field"><FieldLabel>Coding agent</FieldLabel>
            {editing
              ? <Select ariaLabel="Coding agent" variant="field" value={text(draft.provider)} onChange={(value) => set('provider', value)} options={['claude', 'codex', 'opencode'].map((value) => ({ value, label: providerBrand(value).name, provider: value }))} />
              : <p className="proposal-value">{providerBrand(text(draft.provider)).name}{text(draft.model) ? ` · ${text(draft.model)}` : ''}</p>}
          </label>
          <label className="proposal-field"><FieldLabel>Project</FieldLabel>
            {editing
              ? <Select ariaLabel="Project" variant="field" value={projectForDraft(projects, text(draft.project))?.id || text(draft.project)} onChange={(value) => set('project', value)} options={[{ value: '', label: 'No project' }, ...projects.map((project) => ({ value: project.id, label: project.name }))]} />
              : <p className="proposal-value">{projectForDraft(projects, text(draft.project))?.name || text(draft.project) || 'No project'}</p>}
          </label>
        </div>
        {editing && <><label className="proposal-field"><FieldLabel>Model</FieldLabel>
          {catalog?.models.length ? <Select ariaLabel="Model" variant="field" value={text(draft.model)} onChange={(value) => set('model', value || null)} options={[
            { value: '', label: 'Agent default' },
            ...(text(draft.model) && !catalog.models.some((model) => model.id === draft.model) ? [{ value: text(draft.model), label: modelVisibilityLabel(`${text(draft.model)} · unavailable`, { id: text(draft.model) }, modelProvider, hidden), disabled: true }] : []),
            ...picker.choices.map((model) => ({ value: model.id, label: modelVisibilityLabel(model.displayName || model.id, model, modelProvider, hidden) }))
          ]} searchable={8} /> : <input aria-label="Model" value={text(draft.model)} onChange={(event) => set('model', event.target.value || null)} />}
          {!catalog && <small className="proposal-hint">{modelsQuery.loading ? 'Loading available models…' : 'Available models could not be loaded. Enter a model ID or leave it empty.'}</small>}
        </label>{picker.allHidden && runtime && <HiddenModelsNotice runtimeId={runtime.id} />}</>}
      </>}
      {(kind === 'bot' || kind === 'project') && !updating && <>
        {Array.isArray(draft.tags) && <div className="proposal-field"><FieldLabel>Tags</FieldLabel><p className="proposal-value">{draft.tags.join(', ') || 'No tags'}</p></div>}
        {kind === 'bot' && <>
          {text(draft.thinking) && field('thinking', 'Effort')}
          {text(draft.approvalMode) && <div className="proposal-field"><FieldLabel>Permission</FieldLabel><p className="proposal-value">{permissionLabel(draft.approvalMode)}</p></div>}
          {draft.look != null && lookPreview(draft.look)}
        </>}
      </>}
      {issue && <>
        <div className="proposal-field"><FieldLabel>Title</FieldLabel><p className="proposal-value">{text(draft.title)}</p></div>
        <div className="proposal-field"><FieldLabel>Issue text</FieldLabel><pre className="proposal-value proposal-issue-body">{text(draft.body)}</pre></div>
        <p className="proposal-note">Posted to sico-vibes/retinue with your GitHub CLI sign-in, exactly as shown. Nothing is sent unless you approve.</p>
      </>}
      {kind === 'task' && !opening && !issue && <>
        <div className="proposal-row">
          <div className="proposal-field"><FieldLabel>For</FieldLabel><p className="proposal-value">{text(draft.botName) || text(draft.bot)}</p></div>
          {text(draft.project) && <div className="proposal-field"><FieldLabel>Project</FieldLabel><p className="proposal-value">{text(draft.projectName) || taskProject?.name || text(draft.project)}</p></div>}
        </div>
        {/* FIX39 risk 7: a delegated task runs in the project's folder, which
            widens where its Auto mode may write. Show that folder on the card. */}
        {text(draft.project) && <div className="proposal-field"><FieldLabel>Folder it runs in</FieldLabel><p className="proposal-value mono">{taskProject ? taskProject.path || '—' : 'Project not found'}</p></div>}
        {text(draft.conversation) && field('conversation', 'Continue conversation')}
        {text(draft.topic) && field('topic', 'Topic', { max: 60 })}
        {field('brief', 'The task', { multiline: true, max: 180000 })}
        {field('doneGoal', 'Done when', { multiline: true, max: 4000 })}
        {field('reportBack', 'Report back', { multiline: true, max: 4000 })}
      </>}
      {updating && <>
        <div className="proposal-field"><FieldLabel>{kind === 'bot' ? 'Employee' : 'Project'}</FieldLabel><p className="proposal-value">{text(draft.targetName) || text(draft.blob) || text(draft.project)}</p></div>
        {Object.entries(draft).filter(([key]) => !['action', 'blob', 'project', 'targetName'].includes(key)).map(([key, value]) => {
          const label = ({ name: 'Name', description: 'What it is for', role: 'Role', instructions: 'Instructions', model: 'Model', thinking: 'Effort', approvalMode: 'Permission', tags: 'Tags', look: 'Look' } as Record<string, string>)[key] ?? key
          if (key === 'look') return <div key={key}>{lookPreview(value)}</div>
          if (key === 'tags') return <label className="proposal-field" key={key}><FieldLabel>{label}</FieldLabel>{editing
            ? <input aria-label="Tags" value={Array.isArray(value) ? value.join(', ') : ''} onChange={(event) => set('tags', event.target.value.split(',').map((tag) => tag.trim()).filter(Boolean))} />
            : <p className="proposal-value">{Array.isArray(value) ? value.join(', ') || 'No tags' : 'No tags'}</p>}</label>
          if (key === 'approvalMode') return <label className="proposal-field" key={key}><FieldLabel>{label}</FieldLabel>{editing
            ? <Select ariaLabel="Permission" variant="field" value={text(value)} onChange={(mode) => set(key, mode)} options={[{ value: 'ask', label: 'Ask first' }, { value: 'auto', label: 'Auto' }]} />
            : <p className="proposal-value">{permissionLabel(value)}</p>}</label>
          return <div key={key}>{field(key, label, { multiline: key === 'instructions' || key === 'description', max: key === 'instructions' ? 4000 : undefined })}</div>
        })}
      </>}
      {opening && <>
        <div className="proposal-field"><FieldLabel>Conversation</FieldLabel><p className="proposal-value">{text(draft.title)} · {text(draft.conversation)}</p></div>
      </>}
      {kind === 'playbook' && <>
        {text(draft.reason) && <p className="proposal-reason">{text(draft.reason)}</p>}
        <ProposedPlaybook text={text(draft.text)} />
      </>}
      {kind === 'profile' && <>
        <div className="proposal-row">
          <div className="proposal-field"><FieldLabel>About</FieldLabel><p className="proposal-value">{[text(draft.category), text(draft.key)].filter(Boolean).join(' · ')}</p></div>
        </div>
        {field('value', 'New value', { multiline: true, max: 1000 })}
      </>}
      {kind === 'permission' && <>
        <div className="proposal-row">
          <div className="proposal-field"><FieldLabel>Conversation</FieldLabel><p className="proposal-value mono">{text(draft.conversation)}</p></div>
          <div className="proposal-field"><FieldLabel>Permission</FieldLabel><p className="proposal-value">{text(draft.mode) === 'auto' ? 'Auto' : 'Ask first'}</p></div>
        </div>
        <p className="proposal-hint">Changes this employee's permission for all its conversations, from their next turn. Full access can never be set this way.</p>
      </>}
      {merging && <>
        <MergeProposal draft={draft} avatar={mergeAgent ? <BlobCanvas decorative color={agentColorHex(mergeAgent.color)} size={18} look={agentLook(mergeAgent)} label={mergeAgent.name} /> : undefined} />
        <p className="proposal-hint">Ran in its own copy of the project. Merging brings the changes back and removes the copy.</p>
      </>}
    </div>
    <footer className="proposal-actions">
      {decisionError && <p className="proposal-error" role="alert">{decisionError}</p>}
      {asked && <small className="proposal-hint" role="status">{text(draft.botName) || 'The employee'} is resolving the conflict. Merge again when it is done.</small>}
      {conflicted && <button type="button" className="secondary-button small" disabled={busy} onClick={() => void askToResolve()}>Ask {text(draft.botName) || 'the employee'} to resolve it</button>}
      {needsFolder && <small className="proposal-hint">Choose where the new folder goes, then approve.</small>}
      {needsGroupProject && <small className="proposal-hint">Choose the project the group works in, then approve.</small>}
      {merging && <AutoMergeSwitch repo={text(draft.repo)} />}
      {merging && onReviewChanges && text(draft.conversation) && <button type="button" className="secondary-button small" disabled={busy} onClick={() => onReviewChanges(text(draft.conversation))}>Review changes</button>}
      {merging && <button type="button" className="ghost-button small" disabled={busy} onClick={() => void decide('reject', true)}>Discard</button>}
      <button type="button" className="ghost-button small" disabled={busy} onClick={() => void decide('reject')}>{merging ? 'Keep branch' : hiring ? 'Skip' : 'Reject'}</button>
      {hiring && hireGroup.length > 0 && <button type="button" className="secondary-button small" disabled={busy} onClick={() => void hireAll()}>Hire all {hireGroup.length + 1}</button>}
      {assigning && taskGroup.length > 0 && groupId && <button type="button" className="secondary-button small" disabled={busy} onClick={() => void approveAllTasks()}>Approve all {taskGroup.length + 1}</button>}
      <button type="button" className="primary-button small" disabled={busy || needsFolder || needsGroupProject} onClick={() => void decide('approve')}>{merging ? 'Merge' : hiring ? 'Hire' : 'Approve'}</button>
    </footer>
  </section>
}
