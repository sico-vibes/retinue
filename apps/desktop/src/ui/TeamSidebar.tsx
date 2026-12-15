// Bot-first sidebar (Phase 1A, owner decision 29 October 2026): one list of
// bots, the CEO pinned on top. Bots work in every project; a bot's
// conversations are grouped by project in its conversations panel.
import type { ConversationNavigation } from './sidebarOrder'
import type { Ref } from 'react'
import { ProfessionalSidebar, type ProDevices } from './ProfessionalSidebar'
import { localRemoteSidebar, previewSidebarPlace, useWorkMode } from './workMode'
import { useQueueWaiting, type QueueWaiting } from './queueOverview'
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { ProjectIcon } from './ProjectIcon'
import { Archive, ArrowDownUp, Users, Check, ChevronRight, Copy, Eye, EyeOff, FolderInput, FolderOpen, FolderPlus, Lock, LockOpen, MailOpen, Mail, Pencil, Pin, PinOff, Plus, Settings2, Tag, Trash2, X, Copy as Duplicate, Download, Star, MonitorSmartphone } from 'lucide-react'
import type { Agent, Project, Runtime, Session } from '../types'
import { rpc } from '../tauri'
import { agentLook } from '../blob/look'
import { RuntimeMark } from './providerBrand'
import { BlobCanvas } from '../blob/BlobCanvas'
import { useThemeStyle } from '../blob/retinue'
import { agentColorHex } from './agentColor'
import { deriveCompanionStatus } from './companionStatus'
import { RuntimeProblemMarker, runtimeProblem } from './RuntimeProblemMarker'
import { shortTime } from './rosterSelectors'
import { agentIsBusy, agentWaitingForPermission, busySessionFor, conversationPreview, isManager, mainSessionFor, managerOf, presenceSessionFor, rosterAgents, sessionIsBusy, sessionIsLimited, sidebarSubtitle, unseenFailures } from './teamSelectors'
import { friendlyErrorText } from './errorCopy'
import { readCachedCatalogModels, useCatalogVersion } from './catalogCache'
import { useEntityNoun } from './vocabulary'
import { SubbotRows } from './SubbotViews'
import { SIDEBAR_SORTS, groupBotsByProject, sortBots, storeSidebarGrouping, storeSidebarSort, storeSidebarView, storedSidebarGrouping, storedSidebarSort, storedSidebarView, storeSidebarPlace, storedSidebarPlace, type SidebarPlace, type SidebarView } from './sidebarOrder'
import { ProjectsSidebar } from './ProjectsSidebar'
import { useProjectMembers } from './projectMembers'
import { EmptyState } from './EmptyState'
import { Tip } from './Tip'
import { ProStatusIcon } from './ProBadge'
import { WorkTimer, workingSince } from './workTimer'

export type MenuItem = { label: string; icon?: ReactNode; onSelect?: () => void; disabled?: boolean; danger?: boolean; checked?: boolean; submenu?: MenuItem[] } | 'separator'

/** Where a pointer drag would land: on a row edge. */
export type DropHint = { kind: 'row'; agentId: string; edge: 'before' | 'after' }

export function TeamMenu({ items, position, label, onClose }: { items: MenuItem[]; position: { x: number; y: number }; label: string; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null)
  const [open, setOpen] = useState<number | null>(null)
  useEffect(() => { ref.current?.querySelector<HTMLButtonElement>(':scope > button:not(:disabled)')?.focus() }, [])
  useEffect(() => {
    const onPointer = (event: PointerEvent) => { if (!ref.current?.contains(event.target as Node)) onClose() }
    const onKey = (event: KeyboardEvent) => { if (event.key === 'Escape') { event.preventDefault(); onClose() } }
    document.addEventListener('pointerdown', onPointer, true)
    document.addEventListener('keydown', onKey, true)
    return () => { document.removeEventListener('pointerdown', onPointer, true); document.removeEventListener('keydown', onKey, true) }
  }, [onClose])
  const move = (event: React.KeyboardEvent<HTMLDivElement>, root: HTMLElement | null) => {
    const buttons = Array.from(root?.querySelectorAll<HTMLButtonElement>(':scope > button:not(:disabled)') ?? [])
    const index = buttons.indexOf(document.activeElement as HTMLButtonElement)
    const next = event.key === 'ArrowDown' ? (index + 1) % buttons.length : event.key === 'ArrowUp' ? (index - 1 + buttons.length) % buttons.length : event.key === 'Home' ? 0 : event.key === 'End' ? buttons.length - 1 : -1
    if (next >= 0 && buttons.length) { event.preventDefault(); event.stopPropagation(); buttons[next].focus() }
  }
  const left = Math.max(8, Math.min(position.x, window.innerWidth - 388))
  const top = Math.max(8, Math.min(position.y, window.innerHeight - 40 - items.length * 34))
  // Drawn at the page root: a panel with a transform or backdrop filter would otherwise move a fixed menu away
  // from the button that opened it (owner, 29 November 2026).
  return createPortal(<div ref={ref} className="team-menu" role="menu" aria-label={label} style={{ left, top }} onKeyDown={(event) => move(event, ref.current)}>
    {items.map((item, index) => item === 'separator'
      ? <span key={`sep-${index}`} className="team-menu-separator" role="separator" />
      : <MenuButton key={item.label} item={item} open={open === index} onOpen={() => setOpen(item.submenu ? index : null)} onClose={onClose} />)}
  </div>, document.body)
}

function MenuButton({ item, open, onOpen, onClose }: { item: Exclude<MenuItem, 'separator'>; open: boolean; onOpen: () => void; onClose: () => void }) {
  const subRef = useRef<HTMLDivElement>(null)
  const buttonRef = useRef<HTMLButtonElement>(null)
  useEffect(() => { if (open) requestAnimationFrame(() => subRef.current?.querySelector<HTMLButtonElement>('button:not(:disabled)')?.focus()) }, [open])
  return <>
    <button ref={buttonRef} type="button" role="menuitem" aria-haspopup={item.submenu ? 'menu' : undefined} aria-expanded={item.submenu ? open : undefined} className={`team-menu-item ${item.danger ? 'danger' : ''}`} disabled={item.disabled}
      onMouseEnter={onOpen}
      onKeyDown={(event) => { if (item.submenu && (event.key === 'ArrowRight' || event.key === 'Enter' || event.key === ' ')) { event.preventDefault(); onOpen() } }}
      onClick={() => { if (item.submenu) { onOpen(); return } onClose(); item.onSelect?.() }}>
      <span className="team-menu-icon" aria-hidden="true">{item.icon}</span>
      <span>{item.label}</span>
      {item.checked && <Check size={14} className="team-menu-check" aria-hidden="true" />}
      {item.submenu && <ChevronRight size={14} className="team-menu-caret" aria-hidden="true" />}
    </button>
    {open && item.submenu && <div ref={subRef} className="team-menu team-submenu" role="menu" aria-label={item.label} style={{ top: Math.max(0, (buttonRef.current?.offsetTop ?? 0) - 6) }}
      onKeyDown={(event) => {
        if (event.key === 'ArrowLeft' || event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); buttonRef.current?.focus(); return }
        const buttons = Array.from(subRef.current?.querySelectorAll<HTMLButtonElement>('button:not(:disabled)') ?? [])
        const index = buttons.indexOf(document.activeElement as HTMLButtonElement)
        const next = event.key === 'ArrowDown' ? (index + 1) % buttons.length : event.key === 'ArrowUp' ? (index - 1 + buttons.length) % buttons.length : -1
        if (next >= 0) { event.preventDefault(); event.stopPropagation(); buttons[next]?.focus() }
      }}>
      {item.submenu.map((sub, index) => sub === 'separator' ? <span key={`sub-sep-${index}`} className="team-menu-separator" role="separator" /> : <button key={sub.label} type="button" role="menuitemradio" aria-checked={sub.checked === true} className="team-menu-item" disabled={sub.disabled} onClick={() => { onClose(); sub.onSelect?.() }}>
        <span className="team-menu-icon" aria-hidden="true">{sub.icon}</span><span>{sub.label}</span>{sub.checked && <Check size={14} className="team-menu-check" aria-hidden="true" />}
      </button>)}
    </div>}
  </>
}

/** FIX39 item 21: what a tag editor is opened for. */
export type TagTarget = { kind: 'project' | 'bot'; id: string; name: string; tags: string[] }

/**
 * The small tag editor behind a project's or a bot's right-click menu. Tags are
 * the routing vocabulary the CEO matches a job to; the owner edits them here
 * (`project.update` / `agent.team.update`), and the CEO sets them through its
 * own tools. Self-contained: it saves with `rpc` and lets the usual
 * `project.changed`/`agent.changed` events update the sidebar.
 */
export function TagEditor({ target, onClose }: { target: TagTarget; onClose: () => void }) {
  const [tags, setTags] = useState<string[]>(target.tags)
  const [draft, setDraft] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const inputRef = useRef<HTMLInputElement>(null)
  useEffect(() => { inputRef.current?.focus() }, [])
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => { if (event.key === 'Escape') { event.preventDefault(); onClose() } }
    document.addEventListener('keydown', onKey, true)
    return () => document.removeEventListener('keydown', onKey, true)
  }, [onClose])
  const add = () => {
    const tag = draft.trim().toLocaleLowerCase()
    if (!tag) return
    if (tag.length > 24) { setError('A tag can be at most 24 characters.'); return }
    if (!tags.includes(tag) && tags.length >= 8) { setError('At most 8 tags.'); return }
    if (!tags.includes(tag)) setTags([...tags, tag])
    setDraft('')
    setError(null)
  }
  const save = async () => {
    setBusy(true)
    setError(null)
    try {
      if (target.kind === 'project') await rpc('project.update', { projectId: target.id, tags })
      else await rpc('agent.team.update', { agentId: target.id, tags })
      onClose()
    } catch (reason) {
      setError(friendlyErrorText(typeof reason === 'string' ? reason : reason instanceof Error ? reason.message : null))
    } finally {
      setBusy(false)
    }
  }
  return <div className="tag-editor-backdrop" role="presentation" onMouseDown={(event) => { if (event.target === event.currentTarget) onClose() }}>
    <section className="tag-editor" role="dialog" aria-modal="true" aria-label={`Tags for ${target.name}`}>
      <header className="tag-editor-head"><strong>Tags for {target.name}</strong><button type="button" className="icon-button tiny" aria-label="Close" onClick={onClose}><X size={15} /></button></header>
      <p className="tag-editor-hint">Tags help the CEO pick the right employee and project for a job. Up to 8, one or two words each.</p>
      <div className="tag-chips">
        {tags.map((tag) => <span key={tag} className="tag-chip">{tag}<button type="button" aria-label={`Remove ${tag}`} onClick={() => setTags((current) => current.filter((item) => item !== tag))}><X size={11} /></button></span>)}
        {tags.length === 0 && <span className="tag-empty">No tags yet.</span>}
      </div>
      <div className="tag-editor-add">
        <input ref={inputRef} value={draft} maxLength={24} aria-label="New tag" placeholder="Add a tag" onChange={(event) => setDraft(event.target.value)} onKeyDown={(event) => { if (event.key === 'Enter') { event.preventDefault(); add() } }} />
        <button type="button" className="secondary-button small" onClick={add}>Add</button>
      </div>
      {error && <p className="tag-editor-error" role="alert">{error}</p>}
      <footer className="tag-editor-actions">
        <button type="button" className="ghost-button small" onClick={onClose}>Cancel</button>
        <button type="button" className="primary-button small" disabled={busy} onClick={() => void save()}>Save tags</button>
      </footer>
    </section>
  </div>
}

export type TeamSidebarActions = {
  onSelect: (agent: Agent) => void
  onCreate: (projectId: string | null) => void
  onCreateProject: () => void
  onEdit: (agent: Agent) => void
  onArchive: (agent: Agent) => void
  onDeleteBot?: (agent: Agent) => void
  onDuplicate: (agent: Agent) => void
  onExportBlob: (agent: Agent) => void
  onRename: (agent: Agent) => void
  onTogglePin: (agentId: string) => void
  onMove: (agent: Agent, projectId: string | null) => void
  /** Keyboard move one step inside the blob's own project. */
  onReorder: (agent: Agent, direction: -1 | 1) => void
  /** Pointer drop: place the blob before or after another blob (same or another project). */
  onPlace: (agent: Agent, target: Agent, edge: 'before' | 'after') => void
  onSetHidden: (agent: Agent, hidden: boolean) => void
  /** FIX39 item 13: lock or unlock the bot's settings. */
  onToggleLock: (agent: Agent) => void
  onToggleUnread: (agent: Agent, session: Session | null, unread: boolean) => void
  onCopyConversationId: (agent: Agent, session: Session | null) => void
  onDeleteConversation: (agent: Agent, session: Session) => void
  onRenameProject: (project: Project) => void
  onChangeProjectFolder: (project: Project) => void
  onDeleteProject: (project: Project) => void
  onToggleProjectCollapsed: (project: Project) => void
  onOpenRuntimeSettings: () => void
}

export function TeamSidebar({ agents, projects, sessions, runtimes, runtimeLogos = false, sidebarModel = false, botLock = false, connected, now, pinnedIds, unreadSessionIds, approvalSessionIds, selectedAgentId, onOpenSearch, actions, banner, machines, groupsSection, proDevices, navigationRef, onOpenSubbot, selectedSessionId, onOpenConversation, onStartInProject, canCreate = true, onOpenTeam, teamOpen = false, onHire, onAskCeo, remoteCount = 0 }: {
  /** Local | Remote sidebar: how many linked devices the Remote side lists. */
  remoteCount?: number
  /** Opens the Team page: the hiring list (or who works where). */
  onOpenTeam?: (tab: 'team' | 'hire') => void
  teamOpen?: boolean
  /** Opens hiring for one project. */
  onHire?: (projectId: string) => void
  /** Starts a CEO conversation about staffing one project. */
  onAskCeo?: (projectId: string) => void
  /** The Projects view: opens one conversation of a bot. */
  onOpenConversation?: (agent: Agent, session: Session) => void
  /** The Projects view: a new conversation with a bot in a project. */
  onStartInProject?: (agent: Agent, projectId: string | null) => void
  canCreate?: boolean
  /** Phase 8: opens a sub-bot's conversation. */
  onOpenSubbot?: (sessionId: string) => void
  selectedSessionId?: string | null
  /** Phase 4: other machines' bots, under their names. */
  machines?: ReactNode
  /** Groups (14 December 2026): the Groups section, under the employees. */
  groupsSection?: ReactNode
  /** Professional mode: the same machines as data, so the sidebar can draw them as chat rows. */
  proDevices?: ProDevices
  /** A card shown between the search box and the bots (Manager setup). */
  banner?: ReactNode
  agents: Agent[]
  projects: Project[]
  sessions: Session[]
  runtimes: Runtime[]
  /** Show each blob's runtime logo before its name. */
  runtimeLogos?: boolean
  /** Show the bot's model and effort instead of the preview when idle. */
  sidebarModel?: boolean
  /** Offer Lock bot in the context menu (Unlock is always offered). */
  botLock?: boolean
  connected: boolean
  now: number
  pinnedIds: string[]
  unreadSessionIds: ReadonlySet<string>
  approvalSessionIds: ReadonlySet<string>
  navigationRef?: Ref<() => ConversationNavigation[]>
  selectedAgentId: string | null
  onOpenSearch: () => void
  actions: TeamSidebarActions
}) {
  const pro = useWorkMode() === 'professional'
  const haze = useThemeStyle() === 'haze'
  const noun = useEntityNoun()
  const nouns = useEntityNoun({ plural: true })
  const Nouns = useEntityNoun({ plural: true, capital: true })
  // FIX39 item 12 / P5 audit S7: subscribe to the shared catalog cache so a row
  // painted before the catalog arrived shows the model's display name once it
  // lands (the value below is still read synchronously).
  useCatalogVersion()
  const [showHidden, setShowHidden] = useState(false)
  const [menu, setMenu] = useState<{ kind: 'blob'; agent: Agent; x: number; y: number } | { kind: 'move'; agent: Agent; x: number; y: number } | null>(null)
  // FIX39 item 21: the tag editor is opened from a project's or a bot's menu.
  const [tagTarget, setTagTarget] = useState<TagTarget | null>(null)
  const [dragId, setDragId] = useState<string | null>(null)
  const [dropHint, setDropHint] = useState<DropHint | null>(null)
  const [announcement, setAnnouncement] = useState('')
  const drag = useRef<{ id: string; pointerId: number; fromX: number; fromY: number; moved: boolean } | null>(null)
  const dropHintRef = useRef<DropHint | null>(null)
  dropHintRef.current = dropHint
  const suppressClick = useRef(false)
  const [runtimeTooltipAgentId, setRuntimeTooltipAgentId] = useState<string | null>(null)
  const menuTrigger = useRef<HTMLElement | null>(null)
  const roster = useMemo(() => rosterAgents(agents, showHidden), [agents, showHidden])
  const manager = managerOf(agents)
  const pinned = pinnedIds.map((id) => agents.find((agent) => agent.id === id && !agent.archived && (showHidden || !agent.hidden))).filter((agent): agent is Agent => !!agent)
  const hiddenCount = agents.filter((agent) => !agent.archived && agent.hidden && !agent.parentAgentId).length
  const hasSubbots = (id: string) => agents.some((agent) => agent.parentAgentId === id && !agent.archived)
  const withSubbots = (agent: Agent) => hasSubbots(agent.id) && onOpenSubbot ? <div key={agent.id}>{renderRow(agent)}<SubbotRows parent={agent} onOpen={onOpenSubbot} selectedSessionId={selectedSessionId} /></div> : renderRow(agent)
  const [sort, setSort] = useState(storedSidebarSort)
  const [grouped, setGrouped] = useState(storedSidebarGrouping)
  // 8 November 2026: Projects is the main view. The Team button swaps in the
  // bot roster (with all its menus); the Team page holds hiring.
  const [view, setView] = useState<SidebarView>(storedSidebarView)
  // 26 November 2026 (owner): no Projects view; Local (this computer's team) | Remote (linked devices).
  const placeSwitch = localRemoteSidebar()
  const [place, setPlace] = useState<SidebarPlace>(() => previewSidebarPlace() ?? storedSidebarPlace())
  const choosePlace = (next: SidebarPlace) => { setPlace(next); storeSidebarPlace(next) }
  const remoteView = placeSwitch && place === 'remote'
  const projectsView = !placeSwitch && view === 'projects' && !!onOpenConversation && !!onStartInProject
  const chooseView = (next: SidebarView) => { setView(next); storeSidebarView(next) }
  const projectIds = useMemo(() => projects.map((project) => project.id), [projects])
  const members = useProjectMembers(projectsView ? projectIds : [], agents.length)
  const employeeCount = agents.filter((agent) => !agent.archived && !agent.parentAgentId && !isManager(agent)).length
  const [sortMenu, setSortMenu] = useState<{ x: number; y: number } | null>(null)
  const rows = sortBots(roster.filter((agent) => !pinnedIds.includes(agent.id)), sessions, sort)
  const groups = grouped ? groupBotsByProject(rows, projects) : null
  const rowOrder = [...pinned, ...(groups ? groups.flatMap((group) => group.agents) : rows)]
  const closeMenu = () => { setMenu(null); requestAnimationFrame(() => menuTrigger.current?.focus()) }

  const openBlobMenu = (agent: Agent, x: number, y: number, trigger: HTMLElement | null) => { menuTrigger.current = trigger; setMenu({ kind: 'blob', agent, x, y }) }
  const blobMenu = (agent: Agent): MenuItem[] => {
    const session = mainSessionFor(sessions, agent.id)
    const unread = !!session && unreadSessionIds.has(session.id)
    const isPinned = pinnedIds.includes(agent.id)
    // The CEO can never be locked, so its menu never shows a lock entry.
    const locked = agent.locked === true && !isManager(agent)
    // The CEO stays pinned at the top, works across every project and can't be removed.
    if (isManager(agent)) return [
      { label: unread ? 'Mark as read' : 'Mark as unread', icon: unread ? <MailOpen size={15} /> : <Mail size={15} />, disabled: !session, onSelect: () => actions.onToggleUnread(agent, session, !unread) },
      'separator',
      { label: 'Rename CEO', icon: <Pencil size={15} />, onSelect: () => actions.onRename(agent) },
      { label: 'Edit CEO', icon: <Settings2 size={15} />, onSelect: () => actions.onEdit(agent) },
      { label: 'Copy conversation ID', icon: <Copy size={15} />, disabled: !session, onSelect: () => actions.onCopyConversationId(agent, session) },
    ]
    return [
      { label: isPinned ? 'Unpin' : 'Pin', icon: isPinned ? <PinOff size={15} /> : <Pin size={15} />, onSelect: () => actions.onTogglePin(agent.id) },
      { label: 'Default project', icon: <FolderInput size={15} />, disabled: locked, submenu: [
        ...projects.map((project) => ({ label: project.name, icon: <ProjectIcon project={project} size={15} />, checked: agent.projectId === project.id, onSelect: () => actions.onMove(agent, project.id) })),
        { label: 'No project', icon: <FolderOpen size={15} />, checked: !agent.projectId, onSelect: () => actions.onMove(agent, null) },
        'separator',
        { label: 'New project…', icon: <FolderPlus size={15} />, onSelect: actions.onCreateProject },
      ] },
      { label: unread ? 'Mark as read' : 'Mark as unread', icon: unread ? <MailOpen size={15} /> : <Mail size={15} />, disabled: !session, onSelect: () => actions.onToggleUnread(agent, session, !unread) },
      'separator',
      { label: `Rename ${noun}`, icon: <Pencil size={15} />, disabled: locked, onSelect: () => actions.onRename(agent) },
      { label: `Edit ${noun}`, icon: <Settings2 size={15} />, disabled: locked, onSelect: () => actions.onEdit(agent) },
      { label: 'Duplicate', icon: <Duplicate size={15} />, onSelect: () => actions.onDuplicate(agent) },
      // FIX39 item 21: tags are a settings change, so a locked bot refuses them.
      { label: 'Tags…', icon: <Tag size={15} />, disabled: locked, onSelect: () => setTagTarget({ kind: 'bot', id: agent.id, name: agent.name, tags: [...(agent.tags ?? [])] }) },
      { label: `Export ${noun}…`, icon: <Download size={15} />, onSelect: () => actions.onExportBlob(agent) },
      { label: 'Copy conversation ID', icon: <Copy size={15} />, disabled: !session, onSelect: () => actions.onCopyConversationId(agent, session) },
      'separator',
      { label: 'Delete conversation…', icon: <Trash2 size={15} />, danger: true, disabled: !session || sessionIsBusy(session), onSelect: () => { if (session) actions.onDeleteConversation(agent, session) } },
      { label: agent.hidden ? 'Show in sidebar' : 'Hide from sidebar', icon: agent.hidden ? <Eye size={15} /> : <EyeOff size={15} />, onSelect: () => actions.onSetHidden(agent, !agent.hidden) },
      ...(locked || botLock ? [
        { label: locked ? `Unlock ${noun}` : `Lock ${noun}`, icon: locked ? <LockOpen size={15} /> : <Lock size={15} />, onSelect: () => actions.onToggleLock(agent) },
      ] as MenuItem[] : []),
      ...(actions.onDeleteBot ? [{ label: 'Delete employee…', icon: <Trash2 size={15} />, danger: true, disabled: locked || isManager(agent), onSelect: () => actions.onDeleteBot?.(agent) }] : []),
      { label: 'Archive', icon: <Archive size={15} />, danger: true, disabled: locked, onSelect: () => actions.onArchive(agent) },
    ]
  }
  /** The keyboard "Default project" menu: where this bot's new conversations start. */
  const moveMenu = (agent: Agent): MenuItem[] => [
    ...projects.map((project) => ({ label: project.name, icon: <ProjectIcon project={project} size={15} />, checked: agent.projectId === project.id, onSelect: () => { actions.onMove(agent, project.id); setAnnouncement(`${agent.name}'s new conversations start in ${project.name}.`) } })),
    { label: 'No project', icon: <FolderOpen size={15} />, checked: !agent.projectId, onSelect: () => { actions.onMove(agent, null); setAnnouncement(`${agent.name}'s new conversations start with no project.`) } },
  ]
  /** What sits under the pointer during a drag: a row edge, or nothing. */
  const hintFromPoint = (x: number, y: number, selfId: string): DropHint | null => {
    const hit = typeof document.elementFromPoint === 'function' ? document.elementFromPoint(x, y) as HTMLElement | null : null
    const row = hit?.closest?.('.team-row[data-agent-id]') as HTMLElement | null
    const targetId = row?.dataset.agentId
    if (row && targetId && targetId !== selfId) {
      const rect = row.getBoundingClientRect()
      return { kind: 'row', agentId: targetId, edge: y < rect.top + rect.height / 2 ? 'before' : 'after' }
    }
    return null
  }
  const finishDrag = (agent: Agent) => {
    const hint = dropHintRef.current
    setDragId(null)
    setDropHint(null)
    if (hint?.kind === 'row') {
      const target = agents.find((item) => item.id === hint.agentId)
      if (target) { actions.onPlace(agent, target, hint.edge); setAnnouncement(`${agent.name} moved next to ${target.name}.`) }
    }
  }

  const waitingQueues = useQueueWaiting()
  const renderRow = (agent: Agent) => {
    const session = mainSessionFor(sessions, agent.id)
    // Presence counts every conversation the employee runs, not only its main one: a delegated task runs in a side
    // conversation, and its main one is idle meanwhile (owner, 30 November 2026). The lists, preview and badges still read `session`.
    const presence = presenceSessionFor(sessions, agent.id)
    const workingSession = busySessionFor(sessions, agent.id)
    const runtime = runtimes.find((item) => item.id === agent.runtimeId)
    const status = deriveCompanionStatus({ connected, runtime, session: workingSession ?? presence, now })
    // Idle, the main conversation still decides the error/limit copy as it always has.
    const mainStatus = session && session.id !== (workingSession ?? presence)?.id ? deriveCompanionStatus({ connected, runtime, session, now }) : status
    const selected = agent.id === selectedAgentId
    const unread = !!session && unreadSessionIds.has(session.id)
    const approval = !!session && approvalSessionIds.has(session.id)
    const waiting = agentWaitingForPermission(sessions, agent.id)
    const working = agentIsBusy(sessions, agent.id) && !waiting
    const preview = !connected ? 'Offline' : (mainStatus.mood === 'offline' || mainStatus.mood === 'error' || sessionIsLimited(session) || session?.state === 'retrying') ? mainStatus.label : waiting ? 'Waiting for you' : working ? status.label : sidebarModel ? sidebarSubtitle(agent, runtime?.provider, readCachedCatalogModels(agent.runtimeId)) : conversationPreview(session) ?? (agent.description?.trim() || 'Say hi to get started')
    const runtimeIssue = runtimeProblem(runtime)
    // Any unopened failure counts, not only the newest conversation's (owner, 17 November 2026).
    const otherFailures = connected ? unseenFailures(sessions, agent.id, unreadSessionIds).filter((item) => item.id !== session?.id) : []
    const failed = connected && (mainStatus.mood === 'error' || otherFailures.length > 0)
    const failedPreview = otherFailures.length && !waiting && !working ? (otherFailures.length === 1 ? 'A conversation stopped with an error' : `${otherFailures.length} conversations stopped with an error`) : null
    // Messages waiting in a queue, in any of this employee's conversations (22 November 2026).
    const queued = sessions.filter((item) => item.agentId === agent.id).map((item) => waitingQueues.get(item.id)).filter((entry): entry is QueueWaiting => !!entry)
    const queuedCount = queued.reduce((sum, entry) => sum + entry.count, 0)
    const queuedPreview = queuedCount && !waiting && !working && !failedPreview ? `${queuedCount === 1 ? '1 message' : `${queuedCount} messages`} waiting${queued.some((entry) => entry.paused) ? ' · paused' : ''}` : null
    return <button key={agent.id} type="button" role="treeitem" data-agent-id={agent.id} aria-current={selected ? 'true' : undefined} aria-selected={selected} aria-describedby={runtimeIssue ? `runtime-problem-${runtime!.id}-${agent.id}` : undefined}
      aria-label={`${agent.name}${agent.role ? `, ${agent.role}` : ''}${isManager(agent) ? ', Manager' : ''}${approval ? ', needs approval' : failedPreview ? `, ${failedPreview.toLowerCase()}` : unread ? ', unread' : ''}`}
      tabIndex={selected || (!selectedAgentId && rowOrder[0]?.id === agent.id) ? 0 : -1}
      className={`bot-row team-row ${selected ? 'selected' : ''} ${agent.hidden ? 'hidden-blob' : ''} ${dragId === agent.id ? 'dragging' : ''} ${dropHint?.kind === 'row' && dropHint.agentId === agent.id ? `drop-${dropHint.edge}` : ''}`}
      onMouseEnter={() => { if (runtimeIssue) setRuntimeTooltipAgentId(agent.id) }}
      onMouseLeave={() => setRuntimeTooltipAgentId((current) => current === agent.id ? null : current)}
      onFocus={() => { if (runtimeIssue) setRuntimeTooltipAgentId(agent.id) }}
      onBlur={(event) => { if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setRuntimeTooltipAgentId((current) => current === agent.id ? null : current) }}
      onClick={() => { if (suppressClick.current) { suppressClick.current = false; return } actions.onSelect(agent) }}
      onContextMenu={(event) => { event.preventDefault(); openBlobMenu(agent, event.clientX, event.clientY, event.currentTarget) }}
      onPointerDown={(event) => {
        // FIX39 item 13 / P5 audit F2: a locked bot is not draggable.
        if (event.button !== 0 || agent.locked === true) return
        drag.current = { id: agent.id, pointerId: event.pointerId, fromX: event.clientX, fromY: event.clientY, moved: false }
        try { event.currentTarget.setPointerCapture(event.pointerId) } catch { /* capture may be unavailable */ }
      }}
      onPointerMove={(event) => {
        const state = drag.current
        if (!state || state.id !== agent.id || state.pointerId !== event.pointerId) return
        if (!state.moved) {
          if (Math.abs(event.clientX - state.fromX) < 5 && Math.abs(event.clientY - state.fromY) < 5) return
          state.moved = true
          setDragId(agent.id)
        }
        setDropHint(hintFromPoint(event.clientX, event.clientY, agent.id))
      }}
      onPointerUp={(event) => {
        const state = drag.current
        drag.current = null
        try { event.currentTarget.releasePointerCapture(event.pointerId) } catch { /* already released */ }
        if (!state || state.id !== agent.id) return
        if (!state.moved) { setDropHint(null); return }
        suppressClick.current = true
        finishDrag(agent)
      }}
      onPointerCancel={() => { drag.current = null; setDragId(null); setDropHint(null) }}
      onKeyDown={(event) => {
        if (event.altKey && !event.shiftKey && (event.key === 'ArrowUp' || event.key === 'ArrowDown')) {
          event.preventDefault()
          const direction: -1 | 1 = event.key === 'ArrowUp' ? -1 : 1
          actions.onReorder(agent, direction)
          setAnnouncement(`Moved ${agent.name} ${direction === -1 ? 'up' : 'down'}.`)
          return
        }
        if (event.altKey && event.shiftKey && event.key === 'ArrowRight') {
          event.preventDefault()
          const rect = event.currentTarget.getBoundingClientRect()
          menuTrigger.current = event.currentTarget
          setMenu({ kind: 'move', agent, x: rect.left + 24, y: rect.bottom + 4 })
          return
        }
        if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); actions.onSelect(agent); return }
        if ((event.key === 'F10' && event.shiftKey) || event.key === 'ContextMenu') { event.preventDefault(); const rect = event.currentTarget.getBoundingClientRect(); openBlobMenu(agent, rect.left + 24, rect.bottom, event.currentTarget); return }
        if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
          event.preventDefault()
          const index = rowOrder.findIndex((item) => item.id === agent.id)
          const next = rowOrder[index + (event.key === 'ArrowDown' ? 1 : -1)]
          if (next) document.querySelector<HTMLButtonElement>(`.team-row[data-agent-id="${CSS.escape(next.id)}"]`)?.focus()
        }
      }}>
      <span className="team-row-avatar">
        <BlobCanvas color={agentColorHex(agent.color)} size={haze ? 40 : 50} mood={waiting ? 'permission' : status.mood} look={agentLook(agent)} label={agent.name} track={selected} presence />
        {agent.locked === true && <span className="lock-badge" title="Locked" aria-hidden="true"><Lock size={9} /></span>}
      </span>
      <span className="bot-row-copy">
        <span className="bot-row-line">
          <span className="team-row-name">{runtimeLogos && !haze && <span className="team-row-runtime"><RuntimeMark provider={runtime?.provider} /></span>}{/* The CEO badge sits before the name: a star centred in a small square, named on hover (owner, 29 November 2026). */}{isManager(agent) && <Tip text="CEO: runs the team" className="leader-star-tip"><span className="leader-star" aria-label="CEO" role="img"><Star size={10} fill="currentColor" strokeWidth={0} /></span></Tip>}<strong>{agent.name}</strong><RuntimeProblemMarker runtime={runtime} inline idSuffix={agent.id} showTooltip={runtimeTooltipAgentId === agent.id} />{agent.role?.trim() && <span className="role-chip">{agent.role.trim()}</span>}</span>
          {(unread || approval || failedPreview) && !(waiting || failed || working) && <i className={`unread-dot ${approval ? 'approval' : failedPreview || (unread && failed) ? 'failed' : ''}`} aria-hidden="true" />}
          {/* The same status icons as Professional mode, with the word as a tooltip; working counts up live (owner, 29 November 2026). */}
          {(waiting || failed || working) ? <span className="team-row-state">{working && !waiting && !failed && workingSession && workingSince(workingSession) && <WorkTimer since={workingSince(workingSession)!} />}<ProStatusIcon tone={waiting ? 'needs' : failed ? 'bad' : 'working'} label={waiting ? 'Needs you' : failed ? 'Failed' : 'Working'} /></span> : (session?.lastMessageAt ?? session?.updatedAt) && <time>{shortTime((session.lastMessageAt ?? session.updatedAt)!)}</time>}
        </span>
        <span className="bot-row-line"><span className={`bot-row-preview ${waiting ? 'waiting' : working ? 'active' : failedPreview ? 'failed' : queuedPreview ? 'queued' : ''}`}>{failedPreview ?? queuedPreview ?? preview}</span></span>
      </span>
    </button>
  }

  return <div className="team-sidebar">
    <button type="button" className="sidebar-search" aria-label={`Search ${nouns}, conversations, projects, and actions`} aria-haspopup="dialog" aria-keyshortcuts="Control+k" onClick={onOpenSearch}>
      <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true"><circle cx="11" cy="11" r="7" /><path d="m20 20-3.5-3.5" /></svg>
      <span>Search</span><kbd aria-hidden="true">Ctrl K</kbd>
    </button>
    {banner}
    <nav className="sidebar-scroll" aria-label={Nouns} data-tour="roster">{pro && onOpenConversation && onStartInProject ? <ProfessionalSidebar navigationRef={navigationRef} agents={agents} projects={projects} sessions={sessions} runtimes={runtimes} selectedSessionId={selectedSessionId ?? null} approvalSessionIds={approvalSessionIds} canCreate={connected && canCreate} onOpenConversation={onOpenConversation} onStartInProject={onStartInProject} onCreateProject={actions.onCreateProject} devices={proDevices} /> : <>
      <div role="tree" aria-label={Nouns}>
      {manager && <section className="team-group manager-group" aria-label="CEO">
        <div className="team-group-rows">{withSubbots(manager)}</div>
      </section>}
      {pinned.length > 0 && <section className="team-group" aria-label="Pinned">
        <div className="team-group-head static"><Pin size={13} aria-hidden="true" /><span>Pinned</span></div>
        <div className="team-group-rows">{pinned.map(withSubbots)}</div>
      </section>}
      {placeSwitch && <div className="sidebar-view-switch" role="group" aria-label="Sidebar view">
        <button type="button" aria-pressed={!remoteView} onClick={() => choosePlace('local')}><Users size={13} aria-hidden="true" />Local<small>{employeeCount}</small></button>
        <button type="button" aria-pressed={remoteView} onClick={() => choosePlace('remote')}><MonitorSmartphone size={13} aria-hidden="true" />Remote<small>{remoteCount}</small></button>
      </div>}
      {!placeSwitch && onOpenConversation && onStartInProject && <div className="sidebar-view-switch" role="group" aria-label="Sidebar view">
        <button type="button" aria-pressed={projectsView} onClick={() => chooseView('projects')}><FolderOpen size={13} aria-hidden="true" />Projects</button>
        <button type="button" aria-pressed={!projectsView} onClick={() => chooseView('bots')}><Users size={13} aria-hidden="true" />Team<small>{employeeCount}</small></button>
      </div>}
      {projectsView && <ProjectsSidebar agents={agents} projects={projects} sessions={sessions} members={members} approvalSessionIds={approvalSessionIds} selectedSessionId={selectedSessionId ?? null} canCreate={connected && canCreate} onOpenConversation={onOpenConversation!} onStartInProject={onStartInProject!} onCreateProject={actions.onCreateProject} onHire={onHire} onAskCeo={onAskCeo} />}
      {!projectsView && !remoteView && <section className="team-group" aria-label={Nouns}>
        <div className="team-group-head static">
          <span className="team-group-title"><span>{Nouns}</span></span>
          <span className="team-group-actions"><button type="button" className="icon-button tiny" aria-label={`Sort ${nouns}`} title={`Sort ${nouns}`} aria-haspopup="menu" onClick={(event) => { menuTrigger.current = event.currentTarget; const rect = event.currentTarget.getBoundingClientRect(); setSortMenu({ x: rect.left, y: rect.bottom + 4 }) }}><ArrowDownUp size={13} /></button></span>
        </div>
        {groups
          ? groups.map((group) => <div key={group.id} role="group" aria-label={group.name}><div className="team-subgroup-head">{group.name}</div><div className="team-group-rows">{group.agents.map(withSubbots)}</div></div>)
          : <div className="team-group-rows" role="group">{rows.map(withSubbots)}</div>}
      </section>}
      {!remoteView && agents.filter((agent) => !agent.archived).length === 0 && <EmptyState icon={Users}>No {nouns} yet. Create one to start chatting.</EmptyState>}
      {!projectsView && !remoteView && <button type="button" className="team-hidden-toggle" data-place="hire" aria-pressed={teamOpen} onClick={() => onOpenTeam ? onOpenTeam('hire') : actions.onCreate(null)}><Plus size={13} aria-hidden="true" />Hire an employee</button>}
      {!projectsView && !remoteView && groupsSection}
      </div>
      {placeSwitch ? remoteView && (machines ?? <EmptyState icon={MonitorSmartphone} title="No other devices">Pair a computer in Settings, Machines, or a phone in Settings, Remote.</EmptyState>) : machines}
      {hiddenCount > 0 && !remoteView && <button type="button" className="team-hidden-toggle" onClick={() => setShowHidden((value) => !value)}>{showHidden ? <EyeOff size={13} /> : <Eye size={13} />}{showHidden ? `Hide hidden ${nouns}` : `Show ${hiddenCount} hidden ${noun}${hiddenCount === 1 ? '' : 's'}`}</button>}
    </>}</nav>
    {sortMenu && <TeamMenu label={`Sort ${nouns}`} position={sortMenu} onClose={() => { setSortMenu(null); requestAnimationFrame(() => menuTrigger.current?.focus()) }} items={[
      ...SIDEBAR_SORTS.map((item): MenuItem => ({ label: item.label, checked: sort === item.id, onSelect: () => { setSort(item.id); storeSidebarSort(item.id) } })),
      'separator',
      { label: 'Group by project', checked: grouped, onSelect: () => { setGrouped(!grouped); storeSidebarGrouping(!grouped) } },
    ]} />}
    {menu?.kind === 'blob' && <TeamMenu label={`${menu.agent.name} actions`} position={menu} items={blobMenu(menu.agent)} onClose={closeMenu} />}
    {menu?.kind === 'move' && <TeamMenu label={`${menu.agent.name}'s default project`} position={menu} items={moveMenu(menu.agent)} onClose={closeMenu} />}
    {tagTarget && <TagEditor target={tagTarget} onClose={() => { setTagTarget(null); requestAnimationFrame(() => menuTrigger.current?.focus()) }} />}
    <div className="sr-only" role="status" aria-live="polite">{announcement}</div>
  </div>
}
