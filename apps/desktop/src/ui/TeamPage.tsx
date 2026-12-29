// The Team page (owner, 8 November 2026): bots are employees. "Your team" lists
// every employee with the projects they are hired into; "Hire" is the preset
// catalogue by department, headed by "Start from scratch". Hiring goes through the
// daemon's `project.hire`; one employee can be hired into many projects.
import { Fragment, useEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { Anchor, ChevronLeft, ChevronRight, GraduationCap, Hammer, Heart, ImageUp, Microscope, Minus, MoreHorizontal, PartyPopper, Plus, Route, Search, Sparkles, Users, X, Zap, type LucideIcon } from 'lucide-react'
import type { Agent, ApprovalMode, BoardTask, PermissionRequest, Project, Runtime, Session } from '../types'
import { rpc } from '../tauri'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentLook } from '../blob/look'
import { DEPARTMENTS, PRESETS, presetLook, presetMatches, presetsByDepartment, type Department, type Personality, type Preset, type SkillCard } from '../team/presets'
import personalityCatalogue from '../team/personalities.json'
import { PROFILE_PHOTOS, asPhoto, isUploadedPhoto, photoFromFile } from '../blob/photos'
import { usePhotoOwners } from './photoOwners'
import { roleIcon } from './roleIcon'
import { Select } from './Select'
import { labelizeEffort } from './effortLabels'
import { preferredConcreteModel } from './modelPreferences'
import { HiddenModelsNotice } from './HiddenModelsNotice'
import { ModelsNeedUpdateNotice } from './ModelsNeedUpdateNotice'
import { modelsForPicker, modelVisibilityLabel, useModelVisibility } from './modelVisibility'
import { parseModelCatalog, type CatalogModel } from '../executionContract'
import { agentColorHex } from './agentColor'
import { ProjectIcon } from './ProjectIcon'
import { announceMembersChanged, useProjectMembers } from './projectMembers'
import { providerBrand } from './providerBrand'
import { runtimeUsable } from './rosterSelectors'
import { isManager } from './teamSelectors'
import { BOT_TEMPLATES } from './botTemplates'
import { CardMenu } from './CardMenu'
import { ago } from './clock'
import { useDialogAccessibility } from './dialogFocus'
import { EmptyState } from './EmptyState'
import { employeeWork } from './employeeWork'
import { hiredFrom, nextFreeName, nextFreePhoto } from './hiring'
import { usePageFrame } from './pageFrame'
import { Button, byStatus, Page, Segments, StatusWord, Switch, toast } from './parts'
import type { EmployeeStatus } from './parts/status'
import { scrollMotion } from './reducedMotion'
import { SleepingFaces } from './SleepingFaces'
import { finishedTasks } from './taskModel'
import { useClock } from './useClock'
import { useTasks } from './useTasks'
import { Skeleton } from './Skeleton'
import './teamPage.css'

export type TeamTab = 'team' | 'hire'

/** The line above the roster, in the words of the rows below it. */
const TALLY: ReadonlyArray<{ status: EmployeeStatus; word: (count: number) => string }> = [
  { status: 'working', word: () => 'working' }, { status: 'needs-you', word: (count) => count === 1 ? 'needs you' : 'need you' },
  { status: 'limited', word: () => 'limited' }, { status: 'queued', word: () => 'queued' }, { status: 'free', word: () => 'free' },
]
const NEW_ROW_MS = 6000

/** A preset, someone already here (who only gets projects), or nobody yet: the same dialog with empty fields. */
type HireTarget = { preset: Preset; agent?: undefined; scratch?: undefined } | { agent: Agent; preset?: undefined; scratch?: undefined } | { scratch: true; preset?: undefined; agent?: undefined }

type Catalogue = { departments: readonly Department[]; presets: readonly Preset[]; personalities: readonly Personality[] }
const LOCAL_PERSONALITIES: readonly Personality[] = personalityCatalogue.personalities

function usePresetCatalogue(refreshKey: unknown): Catalogue {
  const [value, setValue] = useState<Catalogue>({ departments: DEPARTMENTS, presets: PRESETS, personalities: LOCAL_PERSONALITIES })
  useEffect(() => {
    let live = true
    rpc<{ departments?: Department[]; presets?: Preset[]; personalities?: Personality[] }>('preset.list').then((result) => {
      if (!live || !result?.presets?.length) return
      // The daemon's list carries who is hired; the instructions stay local.
      const local = new Map(PRESETS.map((preset) => [preset.id, preset]))
      setValue({ personalities: result.personalities?.length ? result.personalities : LOCAL_PERSONALITIES, departments: result.departments?.length ? result.departments : DEPARTMENTS, presets: result.presets.map((preset) => ({ ...local.get(preset.id), ...preset, instructions: local.get(preset.id)?.instructions ?? [] })) })
    }, () => undefined)
    return () => { live = false }
  }, [refreshKey])
  return value
}

export function TeamPage({ agents, projects, sessions, permissions, runtimes, connected, initialTab = 'team', initialProjectId = null, onBack, onOpenAgent, onGiveWork, onEditAgent, onCreateOwn, onError, onChanged }: {
  agents: readonly Agent[]
  projects: readonly Project[]
  sessions: readonly Session[]
  permissions: readonly PermissionRequest[]
  runtimes: readonly Runtime[]
  connected: boolean
  initialTab?: TeamTab
  /** Hiring opened from a project preselects it. */
  initialProjectId?: string | null
  onBack: () => void
  onOpenAgent: (agent: Agent) => void
  /** Opens someone just hired with the keyboard in their message box. */
  onGiveWork: (agent: Agent) => void
  onEditAgent: (agent: Agent) => void
  onCreateOwn: (projectId: string | null) => void
  onError: (message: string) => void
  /** After a hire or release: reload agents, so a new employee appears. */
  onChanged?: () => void
}) {
  const [tab, setTab] = useState<TeamTab>(initialTab)
  const [query, setQuery] = useState('')
  const [hiring, setHiring] = useState<HireTarget | null>(null)
  const [version, setVersion] = useState(0)
  useEffect(() => setTab(initialTab), [initialTab])
  const projectIds = useMemo(() => projects.map((project) => project.id), [projects])
  const members = useProjectMembers(projectIds, `${agents.length}:${version}`)
  const { departments, presets, personalities } = usePresetCatalogue(`${agents.length}:${version}`)
  const employees = useMemo(() => agents.filter((agent) => !agent.archived && !agent.parentAgentId && !isManager(agent)).sort((a, b) => a.name.localeCompare(b.name)), [agents])
  const projectsOf = useMemo(() => {
    const map = new Map<string, Project[]>()
    for (const project of projects) for (const member of members?.get(project.id) ?? []) map.set(member.agentId, [...(map.get(member.agentId) ?? []), project])
    if (!members) for (const agent of employees) { const own = projects.find((project) => project.id === agent.projectId); if (own) map.set(agent.id, [own]) }
    return map
  }, [members, projects, employees])
  // Everyone's line comes from the same place as the board's: open cards, live conversations and tasks.
  const board = useTasks(true, connected)
  const nowMs = useClock(30_000)
  const work = useMemo(() => new Map(employees.map((agent) => [agent.id, employeeWork(agent.id, { sessions, permissions, tasks: board.tasks, nowMs })])), [employees, sessions, permissions, board.tasks, nowMs])
  // With nobody hired, that is the CEO, and only while the CEO really has nothing to do.
  const asleep = employees.length ? [] : agents.filter((agent) => !agent.archived && !agent.parentAgentId && employeeWork(agent.id, { sessions, permissions, tasks: board.tasks, nowMs }).status === 'free')
  const statusOf = (agent: Agent) => work.get(agent.id)?.status ?? 'free'
  const tally = TALLY.map(({ status, word }) => { const count = employees.filter((agent) => statusOf(agent) === status).length; return { status, count, text: `${count} ${word(count)}` } }).filter((part) => part.count > 0)
  const [picked, setPicked] = useState<EmployeeStatus | null>(null)
  // A part that emptied is gone from the line, so it filters nothing either.
  const only = tally.some((part) => part.status === picked) ? picked : null
  const delivered = useMemo(() => {
    const newest = new Map<string, BoardTask>()
    for (const task of finishedTasks(board.tasks)) if (task.state === 'done' && task.assigneeAgentId && !newest.has(task.assigneeAgentId)) newest.set(task.assigneeAgentId, task)
    return newest
  }, [board.tasks])
  const lastDelivered = (agent: Agent) => { const task = delivered.get(agent.id); return task ? `Last delivered: ${task.title}, ${ago(task.completedAt ?? task.updatedAt, nowMs)}` : null }
  const shownEmployees = employees.filter((agent) => !only || statusOf(agent) === only).filter((agent) => !query.trim() || [agent.name, agent.role ?? '', agent.description ?? ''].some((value) => String(value).toLowerCase().includes(query.trim().toLowerCase())))
    .sort(byStatus(statusOf))
  const groups = presetsByDepartment(presets.filter((preset) => presetMatches(preset, query, departments)), departments)
  const frame = usePageFrame(onBack)
  const membersMoved = () => { announceMembersChanged(); setVersion((value) => value + 1); onChanged?.() }
  // Whoever was just hired: said in a notice, then outlined and brought into view, since the list sorts by status.
  const roster = useRef<HTMLElement>(null)
  const [newId, setNewId] = useState<string | null>(null)
  const newRow = tab === 'team' && employees.some((agent) => agent.id === newId)
  useEffect(() => {
    if (!newRow) return
    roster.current?.querySelector('[data-new]')?.scrollIntoView({ block: 'center', behavior: scrollMotion() })
    const timer = setTimeout(() => setNewId(null), NEW_ROW_MS)
    return () => clearTimeout(timer)
  }, [newRow, newId])
  const welcome = (agent: Agent, joined: string | null) => {
    setHiring(null); membersMoved(); setTab('team'); setQuery(''); setPicked(null); setNewId(agent.id)
    if (joined) toast(`${agent.name} joined ${joined}.`, { tone: 'success', action: { label: 'Give them work', run: () => onGiveWork(agent) } })
  }
  const problemOf = (reason: unknown) => reason instanceof Error ? reason.message : String(reason)
  // Leaving a project is one membership row, so it happens at once and can be taken back.
  const release = async (agent: Agent, project: Project) => {
    try {
      await rpc('project.release', { projectId: project.id, agentId: agent.id })
      membersMoved()
      toast(`${agent.name} left ${project.name}.`, { action: { label: 'Undo', run: () => { void rpc('project.hire', { projectId: project.id, agentId: agent.id }).then(membersMoved, (reason) => toast(`${agent.name} could not be put back into ${project.name}. ${problemOf(reason)}`, { tone: 'danger' })) } } })
    } catch (reason) { onError(`Couldn't release ${agent.name} from ${project.name}: ${problemOf(reason)}`) }
  }

  return <div {...frame} className="team-page" data-team-tab={tab}>
    <div className="team-scroll"><Page title="Team" className="team-column" actions={<Segments label="Team" as="tabs" className="team-tabs" value={tab} onChange={setTab} options={[{ value: 'team', label: <>Your team<span className="team-tab-count">{employees.length}</span></> }, { value: 'hire', label: 'Hire' }]} />}>
      <label className="team-search"><Search size={14} aria-hidden="true" /><input value={query} onChange={(event) => setQuery(event.target.value)} placeholder={tab === 'hire' ? 'Search roles, skills or names' : 'Search your team'} aria-label={tab === 'hire' ? 'Search people to hire' : 'Search your team'} />{query && <button type="button" className="icon-button tiny" aria-label="Clear search" onClick={() => setQuery('')}><X size={13} /></button>}</label>

      {tab === 'team' && tally.length > 0 && <div className="team-tally" role="group" aria-label="Filter your team">{tally.map((part, index) => <Fragment key={part.status}>
        {index > 0 && <span aria-hidden="true">·</span>}
        <button type="button" aria-pressed={only === part.status} onClick={() => setPicked(only === part.status ? null : part.status)}>{part.text}</button>
      </Fragment>)}</div>}

      {tab === 'team' && <section ref={roster} className="team-roster" aria-label="Your team">
        {shownEmployees.length === 0 && (employees.length ? <EmptyState icon={Search}>No one matches that search.</EmptyState>
          : <EmptyState icon={Users} art={asleep.length ? <SleepingFaces agents={asleep} /> : undefined} title="No one on your team yet" action={<Button tone="primary" onClick={() => setTab('hire')}>Hire your first employee</Button>} />)}
        {shownEmployees.map((agent) => {
          const now = work.get(agent.id)!
          const inProjects = projectsOf.get(agent.id) ?? []
          const role = agent.role?.trim() || agent.description?.trim() || 'Employee'
          return <article key={agent.id} className="team-person" data-status={now.status} data-new={agent.id === newId || undefined}>
            <button type="button" className="team-person-main" onClick={() => onOpenAgent(agent)} title={`Open ${agent.name}`}>
              <BlobCanvas decorative color={agentColorHex(agent.color)} size={40} mini mood={now.status === 'working' ? 'working' : 'idle'} look={agentLook(agent)} label={agent.name} />
              <span className="team-person-copy"><span className="team-person-name"><strong>{agent.name}</strong><small>{role}</small></span>
                <StatusWord status={now.status} detail={now.status === 'free' ? lastDelivered(agent) : now.detail} /></span>
            </button>
            {now.status === 'needs-you' && <Button className="team-person-answer" onClick={() => onOpenAgent(agent)}>{now.kind === 'question' ? 'Answer' : 'Open'}</Button>}
            <div className="team-person-projects">
              {inProjects.slice(0, 2).map((project) => <span key={project.id} className="team-chip"><ProjectIcon project={project} size={12} /><span>{project.name}</span><button type="button" aria-label={`Release ${agent.name} from ${project.name}`} title={`Release from ${project.name}`} disabled={!connected} onClick={() => void release(agent, project)}><X size={12} aria-hidden="true" /></button></span>)}
              {inProjects.length > 2 && <span className="team-chip-more" title={inProjects.slice(2).map((project) => project.name).join(', ')}>+{inProjects.length - 2}</span>}
            </div>
            <CardMenu label={`More for ${agent.name}`} className="team-person-menu" icon={<MoreHorizontal size={16} aria-hidden="true" />}>{(close) => <>
              <button type="button" role="menuitem" className="menu-item" disabled={!connected || projects.length === 0} onClick={() => { close(); setHiring({ agent }) }}>Hire into a project…</button>
              <button type="button" role="menuitem" className="menu-item" onClick={() => { close(); onEditAgent(agent) }}>Settings</button>
              {inProjects.map((project) => <button key={project.id} type="button" role="menuitem" className="menu-item" disabled={!connected} onClick={() => { close(); void release(agent, project) }}>Release from {project.name}</button>)}
            </>}</CardMenu>
          </article>
        })}
      </section>}

      {tab === 'hire' && <section className="team-catalogue" aria-label="Hire">
        {!query.trim() && <div className="team-cards">
          <article className="team-card hire-card team-card-create">
            <span className="team-card-art" aria-hidden="true"><Plus size={24} /></span>
            <div className="team-card-copy"><strong>Start from scratch</strong><p>Give a new employee a name, a photo, a role and instructions of your own.</p></div>
            <div className="team-card-actions"><button type="button" className="hire-plate" disabled={!connected} aria-label="Start from scratch" onClick={() => setHiring({ scratch: true })}>Create</button></div>
          </article>
        </div>}
        {groups.map(({ department, presets: list }) => <section key={department.id} className="team-department" aria-label={department.name}>
          <h2>{department.name}</h2>
          <div className="team-cards">{list.map((preset) => {
            const hired = hiredFrom(preset, agents)
            const RoleIcon = roleIcon(preset.role)
            const target = projects.find((project) => project.id === initialProjectId)
            const addHere = !!hired && !!target && !(projectsOf.get(hired.id) ?? []).some((project) => project.id === target.id)
            return <article key={preset.id} className="team-card hire-card" style={{ ['--card-tint' as string]: agentColorHex(preset.color) }}>
              <span className="hire-card-art" aria-hidden="true"><RoleIcon strokeWidth={1.1} /></span>
              <div className="team-card-art"><BlobCanvas color={agentColorHex(preset.color)} size={72} look={presetLook(preset)} label={preset.nickname} decorative /></div>
              <div className="team-card-copy"><strong>{preset.nickname}</strong><span className="team-card-role">{preset.role}</span><p>{preset.description}</p></div>
              <div className="team-card-tags">{preset.tags.slice(0, 3).map((tag) => <span key={tag}>{tag}</span>)}</div>
              <div className="team-card-actions">
                {hired && <span className="team-card-hired">On your team</span>}
                {/* The daemon keeps one employee per preset; someone who only shares the name and photo can be joined by another. */}
                {hired && !addHere && hired.presetId !== preset.id && preset.hiredAgentId !== hired.id && <button type="button" className="hire-another" disabled={!connected} onClick={() => setHiring({ preset })}>Hire another</button>}
                {!hired ? <button type="button" className="hire-plate" disabled={!connected} aria-label={`Hire ${preset.nickname}, ${preset.role}`} onClick={() => setHiring({ preset })}>Hire</button>
                  : addHere ? <button type="button" className="hire-plate" disabled={!connected} aria-label={`Hire ${hired.name} into ${target!.name}`} onClick={() => setHiring({ agent: hired })}>Add to {target!.name}</button>
                  : <button type="button" className="hire-plate" aria-label={`Open ${hired.name}`} onClick={() => onOpenAgent(hired)}>Open</button>}
              </div>
            </article>
          })}</div>
        </section>)}
        {groups.length === 0 && <EmptyState icon={Search} action={<Button disabled={!connected} onClick={() => setHiring({ scratch: true })}>Start from scratch</Button>}>No one matches that search.</EmptyState>}
      </section>}
    </Page></div>
    {hiring && <HireDialog target={hiring} agents={agents} personalities={personalities} projects={projects} runtimes={runtimes} alreadyIn={hiring.agent ? new Set((projectsOf.get(hiring.agent.id) ?? []).map((project) => project.id)) : new Set()} initialProjectId={initialProjectId} onAllSettings={() => { setHiring(null); onCreateOwn(initialProjectId) }} onClose={() => setHiring(null)} onDone={welcome} onError={onError} />}
  </div>
}

/** A personality's icon (`personalities.json` `icon`). */
const PERSONALITY_ICONS: Record<string, LucideIcon> = { anchor: Anchor, heart: Heart, zap: Zap, 'party-popper': PartyPopper, 'graduation-cap': GraduationCap, microscope: Microscope, sparkles: Sparkles, hammer: Hammer, route: Route, minus: Minus }
const LOCAL_BY_ID = new Map(LOCAL_PERSONALITIES.map((item) => [item.id, item]))

/**
 * Hiring (owner, 9 November 2026): a preset can be renamed, re-photographed, given a personality
 * (its prompt editable, with an example of how it talks), a coding agent with its model and effort,
 * and a set of skills, before anything is made. Hiring an existing employee only picks projects.
 */
/** Access a new employee can start with; Full access is a deliberate choice in their settings. */
const ACCESS: ReadonlyArray<{ value: ApprovalMode; label: string }> = [{ value: 'ask', label: 'Ask before acting' }, { value: 'accept_edits', label: 'Edit files, ask for the rest' }, { value: 'auto', label: 'Auto-approve' }]

function HireDialog({ target, agents, personalities, projects, runtimes, alreadyIn, initialProjectId, onAllSettings, onClose, onDone, onError }: {
  target: HireTarget
  agents: readonly Agent[]
  onAllSettings: () => void
  personalities: readonly Personality[]
  projects: readonly Project[]
  runtimes: readonly Runtime[]
  alreadyIn: ReadonlySet<string>
  initialProjectId: string | null
  onClose: () => void
  /** `joined` is what the notice names, "your team" or a project; null when a warning already told the owner. */
  onDone: (agent: Agent, joined: string | null) => void
  onError: (message: string) => void
}) {
  const preset = target.preset
  const scratch = !!target.scratch
  /** Someone new, from a preset or from nothing. */
  const making = scratch || !!preset
  const name = preset?.nickname ?? target.agent?.name ?? 'your new employee'
  const usable = runtimes.filter((runtime) => runtimeUsable(runtime))
  const [chosen, setChosen] = useState<ReadonlySet<string>>(() => new Set(initialProjectId && !alreadyIn.has(initialProjectId) ? [initialProjectId] : []))
  const [busy, setBusy] = useState(false)
  const [failure, setFailure] = useState<string | null>(null)
  const toggleProject = (id: string) => setChosen((current) => { const next = new Set(current); if (next.has(id)) next.delete(id); else next.add(id); return next })

  // Who they are.
  const owners = usePhotoOwners()
  const [suggestedName] = useState(() => preset ? nextFreeName(preset.nickname, agents) : '')
  const [nickname, setNickname] = useState(suggestedName)
  const [photo, setPhoto] = useState<string>(() => preset ? nextFreePhoto(preset.photo, owners) : scratch ? nextFreePhoto('', owners) : '')
  const taken = making && agents.some((agent) => !agent.archived && agent.name.trim().toLowerCase() === nickname.trim().toLowerCase())
  // From nothing, the owner writes the job; a template fills it in and stays editable.
  const [role, setRole] = useState('')
  const [description, setDescription] = useState('')
  const [instructions, setInstructions] = useState('')
  const [color, setColor] = useState('mint')
  const [access, setAccess] = useState<ApprovalMode>('ask')
  const [templateId, setTemplateId] = useState('')
  const pickTemplate = (id: string) => {
    const template = BOT_TEMPLATES.find((item) => item.id === id)
    if (!template) return
    setTemplateId(id); setRole(template.role); setDescription(template.description); setInstructions(template.instructions); setColor(template.color)
  }
  // How they talk. The daemon's list has no icon or example, so the shipped file fills them in.
  const cards = personalities.map((item) => ({ ...LOCAL_BY_ID.get(item.id), ...item, icon: item.icon ?? LOCAL_BY_ID.get(item.id)?.icon, example: item.example ?? LOCAL_BY_ID.get(item.id)?.example }))
  const [personalityId, setPersonalityId] = useState(preset?.personality ?? '')
  const shipped = cards.find((item) => item.id === personalityId)
  const [prompt, setPrompt] = useState(shipped?.prompt ?? '')
  const pickPersonality = (id: string) => { setPersonalityId(id); const next = cards.find((item) => item.id === id); if (next) setPrompt(next.prompt) }
  const edited = !!shipped && prompt.trim() !== shipped.prompt
  const template = BOT_TEMPLATES.find((item) => item.id === templateId)
  const typed = making && (nickname !== suggestedName || edited || role !== (template?.role ?? '') || description !== (template?.description ?? '') || instructions !== (template?.instructions ?? ''))
  // What was typed is never thrown away by one Escape or a click outside: the footer asks first.
  const [leaving, setLeaving] = useState(false)
  const discard = useRef(false)
  const { ref: dialog, close } = useDialogAccessibility(onClose, () => {
    if (busy || document.querySelector('.select-menu')) return false
    if (typed && !discard.current) { setLeaving(true); return false }
    return true
  })

  // What they run on: the coding agent, its model and effort, from the agent's verified model list.
  const [runtimeId, setRuntimeId] = useState(usable[0]?.id ?? '')
  const runtime = usable.find((item) => item.id === runtimeId) ?? null
  const [modelList, setModelList] = useState<{ runtimeId: string; models: CatalogModel[]; needsUpdate: string[] } | null>(null)
  const [modelsState, setModelsState] = useState<'idle' | 'loading' | 'error'>('idle')
  const [model, setModel] = useState<string>('')
  const [thinking, setThinking] = useState<string>('')
  useEffect(() => {
    if (!making || !runtime) { setModelList(null); return }
    let live = true
    setModelsState('loading'); setModelList(null); setModel(''); setThinking('')
    rpc('runtime.models', { runtimeId: runtime.id }).then((raw) => {
      if (!live) return
      const catalog = parseModelCatalog(raw)
      if (!catalog || !catalog.models.length) { setModelsState('error'); return }
      setModelList({ runtimeId: runtime.id, models: catalog.models, needsUpdate: catalog.needsUpdate })
      setModelsState('idle')
    }, () => { if (live) setModelsState('error') })
    return () => { live = false }
  }, [making, runtime?.id, runtime?.provider, runtime?.version])
  const { hidden, ready: visibilityReady } = useModelVisibility()
  const provider = runtime?.provider ?? ''
  const models = modelList?.runtimeId === runtimeId ? modelList.models : []
  const picker = modelsForPicker(models, provider, hidden, model)
  const preferred = visibilityReady ? preferredConcreteModel(provider, picker.shown)?.id : undefined
  useEffect(() => {
    if (preferred) setModel((current) => current || preferred)
  }, [preferred])
  const selectedModel = models.find((item) => item.id === model) ?? null
  const efforts = selectedModel?.supportedThinking ?? []

  // What they know.
  const skillCards = (list: unknown[] | undefined): SkillCard[] => (list ?? []).map((item) => typeof item === 'string' ? { id: item, name: item.replace(/-/g, ' ').replace(/^./, (letter) => letter.toUpperCase()), description: '' } : item as SkillCard)
  const defaults = skillCards(preset?.skills?.default as unknown[])
  const optional = skillCards(preset?.skills?.optional as unknown[])
  const [skills, setSkills] = useState<ReadonlySet<string>>(() => new Set(defaults.map((skill) => skill.id)))
  const toggleSkill = (id: string) => setSkills((current) => { const next = new Set(current); if (next.has(id)) next.delete(id); else next.add(id); return next })

  const personality = personalityId ? { id: edited ? 'custom' : personalityId, prompt: prompt.trim() } : null
  const brain = { ...(model ? { model } : {}), ...(thinking ? { thinking } : {}) }
  /** The employee as the daemon made them; it may have changed a taken name. */
  const hired = (id: string | null, agent: Agent | null): Agent => ({ ...agent, id: agent?.id ?? id ?? '', name: agent?.name ?? (nickname.trim() || name), runtimeId: agent?.runtimeId ?? runtimeId } as Agent)
  const hire = async () => {
    setBusy(true); setFailure(null); setLeaving(false)
    let agentId = target.agent?.id ?? null
    let agent = target.agent ?? null
    try {
      if (scratch) {
        const made = await rpc<{ agent?: Agent }>('agent.create', {
          name: nickname.trim(), runtimeId, role: role.trim(), description: description.trim(), instructions: instructions.trim(), color,
          look: { shape: 'circle', ...(photo ? { photo } : {}) }, approvalMode: access, ...(personality ? { personality } : {}), ...brain,
        })
        agent = made?.agent ?? null
        agentId = agent?.id ?? null
        if (!agentId) throw new Error('Retinue did not say who was created. Check your team before you try again.')
      }
      // Someone new can be hired into no project; they then wait on the team.
      const targets: Array<string | null> = chosen.size ? [...chosen] : preset ? [null] : []
      for (const projectId of targets) {
        const params: Record<string, unknown> = agentId ? { projectId, agentId } : { projectId, presetId: preset!.id, name: nickname.trim() || preset!.nickname, photo, personality, skills: [...skills], ...(runtimeId ? { runtimeId } : {}), ...brain }
        const result = await rpc<{ agentId?: string; agent?: Agent }>('project.hire', params)
        agentId = result?.agentId ?? agentId
        agent = result?.agent ?? agent
      }
      onDone(hired(agentId, agent), making ? 'your team' : chosen.size === 1 ? projects.find((project) => chosen.has(project.id))?.name ?? 'the project' : `${chosen.size} projects`)
    } catch (reason) {
      const why = reason instanceof Error ? reason.message : String(reason)
      // Made, but not everywhere they were wanted: they are on the team, so the dialog must not make them twice.
      if (making && agentId) { onError(`${nickname.trim() || name} joined your team, but could not be added to every project. ${why}`); onDone(hired(agentId, agent), null); return }
      setFailure(`Couldn't hire ${nickname.trim() || name}: ${why}`)
      setBusy(false)
    }
  }

  const tint = agentColorHex(preset?.color ?? target.agent?.color ?? color)
  const projectList = <section className="hire-section">
    <h3>{making ? 'Projects' : `Hire ${name} into`}{making && <small>Optional</small>}</h3>
    {projects.length === 0 && <p className="hire-hint">No projects yet. {nickname.trim() || name} joins the team and can be added to a project later.</p>}
    <div className="hire-rows">{projects.map((project) => {
      const inside = alreadyIn.has(project.id)
      return <div key={project.id} className={`hire-row${inside ? ' inside' : ''}`}><ProjectIcon project={project} size={15} /><span className="hire-row-copy"><strong>{project.name}</strong>{inside && <small>Already here</small>}</span><Switch checked={inside || chosen.has(project.id)} disabled={inside} label={`Hire into ${project.name}`} onSave={() => toggleProject(project.id)} /></div>
    })}</div>
  </section>

  // Into the page root: the Team page sits in its own layer, which the sidebars would otherwise draw over.
  return createPortal(<div className="team-dialog-backdrop" onPointerDown={(event) => { if (event.target === event.currentTarget) close() }}>
    <section ref={dialog} tabIndex={-1} className={`team-dialog${making ? ' hire-dialog' : ''}`} role="dialog" aria-modal="true" aria-label={scratch ? 'Start from scratch' : `Hire ${nickname.trim() || name}`} style={{ ['--hire-tint' as string]: tint }}>
      <header className="hire-head">
        {making ? <BlobCanvas color={tint} size={72} look={presetLook({ photo })} label={name} decorative /> : <BlobCanvas decorative color={tint} size={56} look={agentLook(target.agent!)} label={name} />}
        <div className="hire-head-copy"><h2>{scratch ? nickname.trim() || 'Start from scratch' : `Hire ${nickname.trim() || name}`}</h2><span>{preset?.role ?? target.agent?.role ?? (role.trim() || 'A new employee')}</span></div>
        <button type="button" className="icon-button tiny" aria-label="Close" onClick={close}><X size={15} /></button>
      </header>
      <div className="hire-body">
        {making && <>
          {scratch && <section className="hire-section">
            <h3>Start from<small>Optional</small></h3>
            <div className="hire-templates" role="group" aria-label="Start from a role">{BOT_TEMPLATES.filter((item) => item.id !== 'blank').map((item) => <button key={item.id} type="button" className="hire-template" aria-pressed={templateId === item.id} title={item.tagline} onClick={() => pickTemplate(item.id)}>{item.name}</button>)}</div>
          </section>}
          <section className="hire-section">
            <h3>Name and photo</h3>
            <input data-dialog-initial-focus className="text-input hire-name" aria-label="Name" value={nickname} maxLength={40} placeholder="Give them a name" aria-invalid={taken || undefined} aria-describedby={taken ? 'hire-name-taken' : undefined} onChange={(event) => setNickname(event.target.value)} />
            {taken && <p className="hire-hint" id="hire-name-taken" role="status">Someone on your team is already called {nickname.trim()}. <button type="button" className="hire-link" onClick={() => setNickname(nextFreeName(nickname.trim(), agents))}>Use {nextFreeName(nickname.trim(), agents)}</button></p>}
            <HirePhotoPicker value={photo} color={tint} onChange={setPhoto} />
          </section>
          {scratch && <section className="hire-section">
            <h3>Role</h3>
            <input className="text-input hire-name" aria-label="Role" value={role} maxLength={40} placeholder="Release manager" onChange={(event) => setRole(event.target.value)} />
            <label className="hire-prompt-label"><span>What others ask them for</span><input className="text-input hire-name" value={description} maxLength={255} placeholder="Prepares releases and writes the notes" onChange={(event) => setDescription(event.target.value)} /></label>
            <label className="hire-prompt-label"><span>Instructions</span><textarea className="hire-prompt" rows={5} value={instructions} placeholder="How they should work, and what they must never do." onChange={(event) => setInstructions(event.target.value)} /></label>
          </section>}
          <section className="hire-section">
            <h3>Personality</h3>
            <div className="hire-personalities" role="radiogroup" aria-label="Personality">{cards.map((item) => {
              const Icon = PERSONALITY_ICONS[item.icon ?? ''] ?? Sparkles
              const on = personalityId === item.id
              return <button key={item.id} type="button" role="radio" aria-checked={on} className={`hire-personality${on ? ' on' : ''}`} title={item.summary} onClick={() => pickPersonality(item.id)}><Icon size={20} strokeWidth={1.8} aria-hidden="true" /><span>{item.name}</span></button>
            })}</div>
            {shipped && <div className="hire-example" aria-label={`How ${nickname.trim() || name} would reply`}>
              <p className="hire-example-question">{personalityCatalogue.exampleQuestion}</p>
              <div className="hire-example-reply"><BlobCanvas decorative color={tint} size={28} look={presetLook({ photo })} label={name} /><p>{shipped.example}</p></div>
            </div>}
            <label className="hire-prompt-label"><span>How they communicate{edited && <em> · edited, saved as custom</em>}</span>
              <textarea className="hire-prompt" rows={4} maxLength={2000} value={prompt} onChange={(event) => setPrompt(event.target.value)} />
            </label>
          </section>
          <section className="hire-section">
            <h3>Coding agent</h3>
            <div className="hire-brain">
              <label><span>Agent</span><Select ariaLabel="Coding agent" variant="field" align="left" value={runtimeId} disabled={usable.length === 0} placeholder="No coding agent" onChange={setRuntimeId} options={usable.map((item) => ({ value: item.id, label: providerBrand(item.provider ?? '').name, provider: item.provider }))} /></label>
              <label><span>Model</span>{modelsState === 'loading'
                ? <div className="hire-loading" role="status" aria-busy="true"><Skeleton variant="pill" className="hire-loading-pill" /><span className="sr-only">Loading models…</span></div>
                : <Select ariaLabel="Model" variant="field" align="left" searchable={8} searchPlaceholder="Search models" placeholder={modelsState === 'error' ? 'Default model' : 'Choose a model'} value={model} disabled={picker.choices.length === 0} onChange={(value) => { setModel(value); setThinking('') }} options={picker.choices.map((item, index) => ({ value: item.id, label: modelVisibilityLabel(item.displayName, item, provider, hidden), ...(item.group && item.group !== picker.choices[index - 1]?.group ? { group: item.group } : {}) }))} />}</label>
              <label><span>Effort</span><Select ariaLabel="Effort" variant="field" align="left" value={thinking} disabled={efforts.length === 0} onChange={setThinking} options={[{ value: '', label: selectedModel?.defaultThinking ? `Default (${labelizeEffort(selectedModel.defaultThinking, runtime?.provider ?? '')})` : 'Default' }, ...efforts.map((level) => ({ value: level, label: labelizeEffort(level, runtime?.provider ?? '') }))]} /></label>
            </div>
            {picker.allHidden && runtime && <HiddenModelsNotice runtimeId={runtime.id} />}
            {runtime && modelList?.runtimeId === runtime.id && <ModelsNeedUpdateNotice provider={provider} models={modelList.needsUpdate} />}
            {modelsState === 'error' && <p className="hire-hint">The model list couldn't be checked, so {nickname.trim() || name} starts on the agent's default model.</p>}
          </section>
          {scratch && <section className="hire-section">
            <h3>Access</h3>
            <div className="hire-brain"><label><span>Without asking</span><Select ariaLabel="Access" variant="field" align="left" value={access} onChange={(value) => setAccess(value as ApprovalMode)} options={ACCESS} /></label></div>
          </section>}
          {(defaults.length > 0 || optional.length > 0) && <section className="hire-section">
            <h3>Skills <small>{skills.size} on</small></h3>
            <div className="hire-rows">{[...defaults.map((skill) => ({ skill, suggested: false })), ...optional.map((skill) => ({ skill, suggested: true }))].map(({ skill, suggested }) => <div key={skill.id} className="hire-row">
              <span className="hire-row-copy"><strong>{skill.name}{suggested && <small className="hire-optional">Optional</small>}</strong>{skill.description && <em>{skill.description}</em>}</span>
              <Switch checked={skills.has(skill.id)} label={`Use the ${skill.name} skill`} onSave={() => toggleSkill(skill.id)} />
            </div>)}</div>
          </section>}
        </>}
        {projectList}
        {preset && <p className="hire-hint">{nickname.trim() || name} starts on Auto-approve: they ask only before deleting, secret files, leaving the project, and pushing or publishing. You can change that later in their settings.</p>}
      </div>
      {failure && <p className="hire-failure" role="alert">{failure}</p>}
      {leaving ? <footer className="hire-foot" role="group" aria-label="Discard what you typed?">
        <span className="hire-leaving" role="status">Discard what you typed?</span>
        <Button autoFocus onClick={() => { setLeaving(false); dialog.current?.querySelector<HTMLElement>('[data-dialog-initial-focus]')?.focus() }}>Keep editing</Button>
        <Button tone="danger" onClick={() => { discard.current = true; close() }}>Discard</Button>
      </footer> : <footer className="hire-foot">
        {scratch && <button type="button" className="hire-link hire-all-settings" onClick={onAllSettings}>Show all settings</button>}
        <Button onClick={close}>Cancel</Button>
<Button tone="primary" busy={busy} disabled={(!making && chosen.size === 0) || (making && !nickname.trim()) || (scratch && (!runtimeId || taken))} onClick={() => void hire()}>{chosen.size > 1 ? `Hire into ${chosen.size} projects` : `Hire ${nickname.trim() || (scratch ? 'them' : name)}`}</Button>
      </footer>}
    </section>
  </div>, document.body)
}

/** The hire dialog's photo choice: Upload first, then the portraits nobody wears, a page at a time. */
function HirePhotoPicker({ value, color, onChange }: { value: string; color: string; onChange: (photo: string) => void }) {
  const owners = usePhotoOwners()
  const upload = useRef<HTMLInputElement>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const free = PROFILE_PHOTOS.filter((photo) => !owners.has(photo.id))
  const PER = 12
  const cells: Array<'upload' | 'none' | (typeof free)[number]> = ['upload', 'none', ...free]
  const pages = Math.max(1, Math.ceil(cells.length / PER))
  const [page, setPage] = useState(() => Math.max(0, Math.floor(Math.max(0, cells.findIndex((cell) => typeof cell === 'object' && cell.id === value)) / PER)))
  const shown = cells.slice(page * PER, page * PER + PER)
  const uploaded = isUploadedPhoto(asPhoto(value)) ? value : null
  return <div className="hire-photos-wrap">
    <div className="hire-photos" role="radiogroup" aria-label="Photo">
      {shown.map((cell) => cell === 'upload'
        ? <button key="upload" type="button" className={`hire-photo upload${uploaded ? ' on' : ''}`} aria-label="Upload your own photo" title="Upload your own photo" onClick={() => upload.current?.click()}>{uploaded ? <img src={uploaded} alt="" /> : <ImageUp size={20} aria-hidden="true" />}</button>
        : cell === 'none'
          ? <button key="none" type="button" role="radio" aria-checked={!value} className={`hire-photo${!value ? ' on' : ''}`} aria-label="No photo" title="No photo" onClick={() => onChange('')}><BlobCanvas decorative color={color} size={52} look={{ shape: 'circle' }} label="No photo" /></button>
          : <button key={cell.id} type="button" role="radio" aria-checked={value === cell.id} className={`hire-photo${value === cell.id ? ' on' : ''}`} aria-label={`Photo ${cell.id.replace('photo-', '')}`} onClick={() => onChange(cell.id)}><img src={cell.url} alt="" /></button>)}
    </div>
    {pages > 1 && <div className="profile-photo-pager"><button type="button" className="icon-button tiny" aria-label="Previous photos" disabled={page === 0} onClick={() => setPage(page - 1)}><ChevronLeft size={14} /></button><span className="profile-photo-dots">{Array.from({ length: pages }, (_, index) => <button key={index} type="button" aria-label={`Photos page ${index + 1}`} aria-current={index === page ? 'page' : undefined} className={index === page ? 'on' : undefined} onClick={() => setPage(index)} />)}</span><button type="button" className="icon-button tiny" aria-label="More photos" disabled={page >= pages - 1} onClick={() => setPage(page + 1)}><ChevronRight size={14} /></button></div>}
    <input ref={upload} type="file" accept="image/png,image/jpeg,image/webp,image/gif" hidden onChange={(event) => { const file = event.target.files?.[0]; event.target.value = ''; if (!file) return; setProblem(null); void photoFromFile(file).then((next) => onChange(String(next)), (error: unknown) => setProblem(error instanceof Error ? error.message : 'That picture could not be read.')) }} />
    {problem && <p className="hire-hint" role="alert">{problem}</p>}
  </div>
}
