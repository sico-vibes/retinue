// The per-bot conversations column: every conversation the user had with the
// selected bot, grouped by the project each one works in (Phase 1A: bots work
// in every project), newest first, with bot-to-bot conversations branching
// under the conversation that started them.
import { describeMute, type MuteChoice } from './projectMute'
import { useQueueWaiting, waitingLabel } from './queueOverview'
import { Collapse } from './Collapse'
import { Marquee } from './Marquee'
import { useCallback, useEffect, useImperativeHandle, useMemo, useRef, useState, type KeyboardEvent, type Ref } from 'react'
import { MachineBadge } from './MachineBots'
import { McpMark } from './McpMark'
import { attentionOrder, attentionRank, hasSettled, settleOrder, type ConversationNavigation } from './sidebarOrder'
import { isSettled, setSettledChoice, useSettledChoices } from './settledStore'
import { Archive, ArchiveRestore, ArrowLeftRight, CheckCheck, BellOff, BellRing, ChevronDown, ChevronRight, Copy, FolderOpen, FolderPlus, MoreHorizontal, Pencil, Plus, Search, SlidersHorizontal, Smile, Tag, Trash2, MessageSquare } from 'lucide-react'
import type { Agent, Project, Session } from '../types'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentLook } from '../blob/look'
import { agentColorHex } from './agentColor'
import { presentedSessionState } from './sessionOutcome'
import { ancestorIds, conversationsByProject, conversationTree, defaultProjectFor, isEmptyConversation, sessionIsBusy, sideTitle, type ConversationNode } from './teamSelectors'
import { TagEditor, TeamMenu, type MenuItem, type TagTarget } from './TeamSidebar'
import { ProjectIcon, ProjectIconPicker, type ProjectIconChoice } from './ProjectIcon'
import { localRemoteSidebar } from './workMode'
import './conversationsPanel.css'
import './professional.css'
import { EmptyState } from './EmptyState'
import { ProStatusIcon, proBadgeFor } from './ProBadge'
import { WorkTimer, workingSince } from './workTimer'

const COLLAPSED_KEY = 'retinue.collapsedProjects'

function Face({ agent, name }: { agent: Agent | null | undefined; name: string }) {
  return agent
    ? <BlobCanvas decorative color={agentColorHex(agent.color)} size={16} mini mood="idle" look={agentLook(agent)} label={name} />
    : <span className="convo-face-dot" aria-hidden="true">{name.slice(0, 1)}</span>
}

function relativeTime(value: unknown, now: number) {
  const time = Date.parse(String(value ?? ''))
  if (!Number.isFinite(time)) return ''
  const minutes = Math.max(0, Math.round((now - time) / 60_000))
  if (minutes < 1) return 'now'
  if (minutes < 60) return `${minutes}m`
  const hours = Math.round(minutes / 60)
  if (hours < 24) return `${hours}h`
  const days = Math.round(hours / 24)
  return days < 7 ? `${days}d` : new Date(time).toLocaleDateString([], { month: 'short', day: 'numeric' })
}

/** More conversations than this get a filter field. */
const FILTER_THRESHOLD = 7

function countNodes(nodes: readonly ConversationNode[]): number {
  return nodes.reduce((total, node) => total + 1 + countNodes(node.children), 0)
}

/** Keeps a node when its own title matches every word, or when a conversation under it does. */
function filterTree(nodes: readonly ConversationNode[], words: readonly string[], titleOf: (node: ConversationNode) => string): ConversationNode[] {
  if (!words.length) return [...nodes]
  const kept: ConversationNode[] = []
  for (const node of nodes) {
    const children = filterTree(node.children, words, titleOf)
    const title = titleOf(node).toLocaleLowerCase()
    if (words.every((word) => title.includes(word)) || children.length) kept.push({ ...node, children })
  }
  return kept
}

export type ProjectActions = {
  onCreateProject: () => Promise<Project | undefined | null> | void
  /** Phase 1: the project's model, approvals and setup script. */
  onOpenProjectSettings?: (project: Project) => void
  /** Adds a folder that already exists as a project. */
  onImportProject?: () => Promise<Project | undefined | null> | void
  onRenameProject: (project: Project) => void
  /** Sets or, with null, clears the project's own icon. */
  onSetProjectIcon?: (project: Project, icon: ProjectIconChoice | null) => void
  onChangeProjectFolder: (project: Project) => void
  onDeleteProject: (project: Project) => void
  /** Per-project notification mute: the stored end (`"always"` or an ISO time) while a mute is on, else undefined. */
  projectMute?: (project: Project) => string | undefined
  onMuteProject?: (project: Project, choice: MuteChoice | null) => void
}

export function ConversationsPanel({ agent, agents, projects = [], sessions, selectedSessionId, sideSessionId, approvalSessionIds, unreadSessionIds, navigationRef, canCreate, onSelect, onOpenSide, onNew, projectActions, onRename, onArchive, onSnooze, onDelete }: {
  agent: Agent
  agents: readonly Agent[]
  projects?: readonly Project[]
  sessions: readonly Session[]
  selectedSessionId: string | null
  sideSessionId: string | null
  approvalSessionIds?: ReadonlySet<string>
  /** Conversations with a result nobody has read: the only ones that draw the done tick. */
  unreadSessionIds?: ReadonlySet<string>
  navigationRef?: Ref<() => ConversationNavigation[]>
  canCreate: boolean
  onSelect: (session: Session) => void
  onOpenSide: (sessionId: string) => void
  /** Starts a conversation in a project: an id, null for no project, or undefined for the bot's default. */
  onNew: (projectId?: string | null) => void
  projectActions?: ProjectActions
  onRename: (session: Session, title: string) => Promise<unknown> | void
  /** Hides the conversation from this list; it can be restored on the bot's page. */
  onArchive?: (session: Session) => void
  /** Snoozes a conversation until it needs the owner, or wakes it. */
  onSnooze?: (session: Session, snoozed: boolean) => void
  onDelete: (session: Session) => void
  /** Kept for callers; hiding the panel now lives in the main header (28 October 2026). */
  onClose?: () => void
}) {
  const waitingQueues = useQueueWaiting()
  // Conversations nothing was said in are not listed, except the open one.
  const tree = useMemo(() => conversationTree(sessions.filter((session) => session.id === selectedSessionId || !isEmptyConversation(session)), agent.id), [sessions, agent.id, selectedSessionId])
  const activeId = sideSessionId ?? selectedSessionId
  const [query, setQuery] = useState('')
  const titleOf = (node: ConversationNode) => node.kind === 'side' ? sideTitle(node.session, agents as Agent[]) : (node.session.title?.trim() || 'New chat')
  const total = useMemo(() => countNodes(tree), [tree])
  const words = query.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean)
  const shown = words.length ? filterTree(tree, words, titleOf) : tree
  const [expanded, setExpanded] = useState<Set<string>>(() => new Set())
  const [renaming, setRenaming] = useState<string | null>(null)
  const [now, setNow] = useState(() => Date.now())
  const choices = useSettledChoices()
  const [settledOpen, setSettledOpen] = useState<ReadonlySet<string>>(() => new Set())
  // 26 November 2026 (owner): every settled conversation docks in one shelf at the foot of the column,
  // as in Professional mode, instead of a fold under each project.
  const docked = localRemoteSidebar()
  const [shelfOpen, setShelfOpen] = useState(false)
  const [shelfQuery, setShelfQuery] = useState('')
  useEffect(() => { const timer = window.setInterval(() => setNow(Date.now()), 60_000); return () => window.clearInterval(timer) }, [])
  // Opening a conversation deep in the tree opens the branches above it.
  useEffect(() => {
    const above = ancestorIds(tree, activeId)
    if (above.length) setExpanded((current) => { const next = new Set(current); for (const id of above) next.add(id); return next })
  }, [tree, activeId])
  const toggle = (id: string) => setExpanded((current) => { const next = new Set(current); if (next.has(id)) next.delete(id); else next.add(id); return next })
  // Phase 6: a finished conversation settles below the live ones in its project.
  const needsAttention = useCallback((session: Session) => attentionRank(session, approvalSessionIds?.has(session.id) ?? false) === 0, [approvalSessionIds])
  const groups = useMemo(() => conversationsByProject(shown, projects).map((group) => {
    const nodes = settleOrder(attentionOrder(group.nodes, (node) => attentionRank(node.session, needsAttention(node.session))), (node) => hasSettled(node.session, now, needsAttention(node.session)))
    const settled = new Set(nodes.filter((node) => node.kind === 'main' && !needsAttention(node.session) && isSettled(node.session, now, choices)))
    return { ...group, nodes, settled: [...settled], live: nodes.filter((node) => !settled.has(node)) }
  }), [shown, projects, now, choices, needsAttention])
  const fallback = defaultProjectFor(agent, projects)
  const [collapsedProjects, setCollapsedProjects] = useState<ReadonlySet<string>>(() => { try { return new Set<string>(JSON.parse(window.localStorage.getItem(COLLAPSED_KEY) ?? '[]')) } catch { return new Set<string>() } })
  const toggleProject = (key: string) => setCollapsedProjects((current) => { const next = new Set(current); if (next.has(key)) next.delete(key); else next.add(key); try { window.localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...next])) } catch { /* a remembered fold is a convenience only */ } return next })
  const [menu, setMenu] = useState<{ items: MenuItem[]; label: string; x: number; y: number; trigger: HTMLElement } | null>(null)
  const lastTrigger = useRef<HTMLElement | null>(null)
  const [tagTarget, setTagTarget] = useState<TagTarget | null>(null)
  const [iconTarget, setIconTarget] = useState<{ projectId: string; x: number; y: number } | null>(null)
  const closeMenu = () => { const trigger = menu?.trigger; setMenu(null); requestAnimationFrame(() => trigger?.focus()) }
  const openMenu = (trigger: HTMLElement, label: string, items: MenuItem[]) => { lastTrigger.current = trigger; const rect = trigger.getBoundingClientRect(); setMenu({ items, label, x: rect.left, y: rect.bottom + 4, trigger }) }
  const openMenuAt = (trigger: HTMLElement, label: string, items: MenuItem[], x: number, y: number) => { lastTrigger.current = trigger; setMenu({ items, label, x, y, trigger }) }
  const copyIdItem = (session: Session): MenuItem => ({ label: 'Copy conversation ID', icon: <Copy size={15} />, onSelect: () => { void navigator.clipboard?.writeText(session.id).catch(() => undefined) } })
  const rowItems = (session: Session, title: string, busy: boolean, needsYou: boolean, node?: ConversationNode): MenuItem[] => [
    { label: 'Rename', icon: <Pencil size={15} />, onSelect: () => setRenaming(session.id) },
    ...(onSnooze && !needsYou ? [{ label: session.snoozed ? 'Wake' : 'Snooze until it needs you', icon: session.snoozed ? <BellRing size={15} /> : <BellOff size={15} />, onSelect: () => onSnooze(session, session.snoozed !== true) } as MenuItem] : []),
    ...(!needsYou ? [{ label: isSettled(session, now, choices) ? 'Move back to active' : 'Settle', icon: isSettled(session, now, choices) ? <ArchiveRestore size={15} /> : <CheckCheck size={15} />, disabled: busy, onSelect: () => setSettledChoice(session.id, isSettled(session, now, choices) ? 'active' : 'settled') } as MenuItem] : []),
    ...(node ? clearFinishedItem(node) : []),
    copyIdItem(session),
    'separator',
    ...(onArchive ? [{ label: 'Archive', icon: <Archive size={15} />, disabled: busy, onSelect: () => onArchive(session) } as MenuItem] : []),
    { label: `Delete ${title.length > 28 ? 'conversation' : `“${title}”`}`, icon: <Trash2 size={15} />, danger: true, disabled: busy, onSelect: () => onDelete(session) },
  ]
  // Issue #16: a side conversation settles the same way a main one does. Archive hides it
  // (it stays readable, and restorable, from the bot's archived conversations).
  const sideFailed = (session: Session) => ['error', 'failed'].includes(String(presentedSessionState(session) ?? '').toLowerCase())
  const sideItems = (session: Session, busy: boolean): MenuItem[] => [
    ...(onArchive ? [{ label: sideFailed(session) ? 'Dismiss' : 'Archive', icon: <Archive size={15} />, disabled: busy, onSelect: () => onArchive(session) } as MenuItem] : []),
    copyIdItem(session),
  ]
  /** Side conversations under `node` (at any depth) that have finished or failed and need nothing. */
  const finishedSides = (node: ConversationNode): Session[] => node.children.flatMap((child) => [
    ...(child.kind === 'side' && !sessionIsBusy(child.session) && !needsAttention(child.session) ? [child.session] : []),
    ...finishedSides(child),
  ])
  const clearFinishedItem = (node: ConversationNode): MenuItem[] => {
    const finished = onArchive ? finishedSides(node) : []
    return finished.length ? [{ label: `Clear finished side conversations (${finished.length})`, icon: <CheckCheck size={15} />, onSelect: () => { for (const session of finished) onArchive?.(session) } }] : []
  }
  const pickerItems = (): MenuItem[] => [
    ...projects.map((project): MenuItem => ({ label: project.name, icon: <ProjectIcon project={project} size={15} />, checked: project.id === fallback?.id, disabled: !project.path, onSelect: () => onNew(project.id) })),
    { label: 'No project', icon: <FolderOpen size={15} />, checked: !fallback, onSelect: () => onNew(null) },
    ...(projectActions ? ['separator', { label: 'New project…', icon: <FolderPlus size={15} />, onSelect: () => void Promise.resolve(projectActions.onCreateProject()).then((project) => { if (project?.id) onNew(project.id) }) }, ...(projectActions.onImportProject ? [{ label: 'Use an existing folder…', icon: <FolderOpen size={15} />, onSelect: () => void Promise.resolve(projectActions.onImportProject?.()).then((project) => { if (project?.id) onNew(project.id) }) }] : [])] as MenuItem[] : []),
  ]
  // The heading's menu puts "New conversation here" first, so these start at Rename.
  const projectItems = (project: Project): MenuItem[] => projectActions ? [
    { label: 'Rename project', icon: <Pencil size={15} />, onSelect: () => projectActions.onRenameProject(project) },
    { label: 'Change folder…', icon: <FolderOpen size={15} />, onSelect: () => projectActions.onChangeProjectFolder(project) },
    ...(projectActions.onSetProjectIcon ? [{ label: 'Change icon…', icon: <Smile size={15} />, onSelect: () => setIconTarget({ projectId: project.id, x: lastTrigger.current?.getBoundingClientRect().left ?? 80, y: (lastTrigger.current?.getBoundingClientRect().bottom ?? 80) + 4 }) }] : []),
    ...(projectActions.onOpenProjectSettings ? [{ label: 'Project settings…', icon: <SlidersHorizontal size={15} />, onSelect: () => projectActions.onOpenProjectSettings?.(project) }] : []),
    ...(projectActions.onMuteProject ? (() => {
      const until = projectActions.projectMute?.(project)
      return until
        ? [{ label: `Turn notifications back on (muted ${describeMute(until)})`, icon: <BellRing size={15} />, onSelect: () => projectActions.onMuteProject?.(project, null) }] as MenuItem[]
        : [
          { label: 'Mute notifications for 1 hour', icon: <BellOff size={15} />, onSelect: () => projectActions.onMuteProject?.(project, 'hour') },
          { label: 'Mute notifications until tomorrow morning', icon: <BellOff size={15} />, onSelect: () => projectActions.onMuteProject?.(project, 'morning') },
          { label: 'Mute notifications until I turn them back on', icon: <BellOff size={15} />, onSelect: () => projectActions.onMuteProject?.(project, 'always') },
        ] as MenuItem[]
    })() : []),
    // FIX39 item 21: the CEO matches jobs to a project's tags; they moved here with the project headings.
    { label: 'Tags…', icon: <Tag size={15} />, onSelect: () => setTagTarget({ kind: 'project', id: project.id, name: project.name, tags: [...(project.tags ?? [])] }) },
    'separator',
    { label: 'Delete project', icon: <Trash2 size={15} />, danger: true, onSelect: () => projectActions.onDeleteProject(project) },
  ] : []

  const renderNode = (node: ConversationNode, depth: number, projectName?: string, projectNode?: Project | null) => {
    const { session } = node
    const open = expanded.has(session.id) || words.length > 0
    const busy = sessionIsBusy(session)
    const state = String(presentedSessionState(session) ?? '').toLowerCase()
    const needsYou = needsAttention(session)
    const failed = state === 'error' || state === 'failed'
    const active = session.id === activeId
    const peer = node.kind === 'side' ? agents.find((item) => item.id === (node.role === 'sender' ? session.agentId : session.link?.peerAgentId)) : undefined
    const peerName = peer?.name ?? (node.role === 'receiver' ? session.link?.peerName : undefined) ?? 'Teammate'
    const title = node.kind === 'side' ? sideTitle(session, agents as Agent[]) : (session.title?.trim() || 'New chat')
    const open_ = () => node.kind === 'side' ? onOpenSide(session.id) : onSelect(session)
    return <li key={session.id} className="convo-item" data-state={needsYou ? 'needs-you' : failed ? 'failed' : busy ? 'working' : 'idle'}>
      <div data-session-id={session.id} className={`convo-row ${active ? 'active' : ''} ${node.kind}${node.children.length > 0 ? ' branch' : ''}`} style={{ ['--depth' as string]: depth }} onContextMenu={(event) => { if (renaming === session.id) return; event.preventDefault(); openMenuAt(event.currentTarget as HTMLElement, `Actions for ${title}`, node.kind === 'main' ? rowItems(session, title, busy, needsYou, node) : sideItems(session, busy), event.clientX, event.clientY) }}>
        {node.children.length > 0
          ? <button type="button" className={`convo-twisty ${open ? 'open' : ''}`} aria-label={open ? `Hide conversations under ${title}` : `Show ${node.children.length} conversation${node.children.length === 1 ? '' : 's'} under ${title}`} onClick={() => toggle(session.id)}><ChevronRight size={12} aria-hidden="true" /></button>
          : <span className="convo-twisty-space" aria-hidden="true" />}
        {renaming === session.id
          ? <RenameField initial={session.title?.trim() || ''} onDone={async (value) => { setRenaming(null); if (value && value !== session.title?.trim()) await onRename(session, value) }} />
          : <button type="button" className="convo-open marquee-host" aria-current={active ? 'true' : undefined} onClick={open_} onDoubleClick={() => { if (node.kind === 'main') setRenaming(session.id) }} title={title}>
            {node.kind === 'side' && <span className="convo-pair" aria-hidden="true"><Face agent={node.role === 'sender' ? agent : peer} name={node.role === 'sender' ? agent.name : peerName} /><ArrowLeftRight size={10} /><Face agent={node.role === 'sender' ? peer : agent} name={node.role === 'sender' ? peerName : agent.name} /></span>}
            <span className="convo-copy">
              <span className="convo-title-line">{session.origin?.kind === 'mcp' && <McpMark client={session.origin.client} />}<Marquee className="convo-title" text={title} active={active} /></span>
              {node.kind === 'side'
                ? <span className="convo-sub">{node.role === 'sender' ? `Asked ${peerName}` : `From ${peerName}`}</span>
                : <span className="convo-sub convo-meta"><time>{relativeTime(session.lastMessageAt ?? session.updatedAt ?? session.createdAt, now)}</time>{projectName !== undefined && <><span aria-hidden="true">·</span><span className="convo-shelf-project"><ProjectIcon project={projectNode ?? null} size={11} /><span>{projectName}</span></span></>}{waitingQueues.get(session.id) && <><span aria-hidden="true">·</span><span className={`convo-waiting${waitingQueues.get(session.id)!.paused ? ' paused' : ''}`}>{waitingLabel(waitingQueues.get(session.id)!)}</span></>}{(() => {
                // Status on the second line's right edge, small, as Professional mode draws it (owner, 29 November 2026).
                const badge = proBadgeFor({ ...session, state: presentedSessionState(session) }, needsYou, { unread: unreadSessionIds?.has(session.id) === true })
                const since = badge.tone === 'working' ? workingSince(session) : null
                return <span className="convo-state">{since && <WorkTimer since={since} />}<ProStatusIcon tone={badge.tone} label={badge.label} /></span>
              })()}</span>}
            </span>
            {session.link?.movedTo ? <MachineBadge name={session.link.movedTo.name} /> : node.kind !== 'side' ? null : needsYou ? <span className="convo-flag needs">Needs you</span> : failed ? <span className="convo-flag failed">Failed</span> : busy ? <i className="convo-dot" aria-label="Working" /> : node.kind === 'side' ? <time className="convo-time">{relativeTime(session.lastMessageAt ?? session.updatedAt ?? session.createdAt, now)}</time> : null}
          </button>}
        {node.kind === 'main' && renaming !== session.id && <span className="convo-actions">
          <button type="button" className="convo-action" aria-label={`Actions for ${title}`} title="More" aria-haspopup="menu" onClick={(event) => openMenu(event.currentTarget, `Actions for ${title}`, rowItems(session, title, busy, needsYou, node))}><MoreHorizontal size={13} aria-hidden="true" /></button>
        </span>}
      </div>
      {node.children.length > 0 && <Collapse open={open}><ul className="convo-children" style={{ ['--parent-depth' as string]: depth }}>{node.children.map((child) => renderNode(child, depth + 1))}</ul></Collapse>}
    </li>
  }

  const shelfItems = docked ? groups.flatMap(({ project, settled }) => settled.map((node) => ({ node, project, name: project?.name ?? 'No project' })))
    .sort((a, b) => Date.parse(String(b.node.session.lastMessageAt ?? b.node.session.updatedAt ?? '')) - Date.parse(String(a.node.session.lastMessageAt ?? a.node.session.updatedAt ?? ''))) : []
  const shelfWords = shelfQuery.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean)
  const shelfShown = shelfWords.length ? shelfItems.filter(({ node, name }) => { const hay = `${titleOf(node)} ${name}`.toLocaleLowerCase(); return shelfWords.every((word) => hay.includes(word)) }) : shelfItems
  const shelfVisible = shelfOpen || shelfItems.some(({ node }) => node.session.id === activeId || ancestorIds([node], activeId).length > 0)
  useImperativeHandle(navigationRef, () => () => {
    const visit = (node: ConversationNode): ConversationNavigation[] => [{
      id: node.session.id,
      needsYou: !node.session.link?.movedTo && needsAttention(node.session),
      open: () => node.kind === 'side' ? onOpenSide(node.session.id) : onSelect(node.session),
    }, ...node.children.flatMap(visit)]
    return [
      ...groups.flatMap(({ live, settled }) => (docked ? live : [...live, ...settled]).flatMap(visit)),
      ...shelfShown.flatMap(({ node }) => visit(node)),
    ]
  })

  return <aside className="conversations-panel" aria-label={`${agent.name}'s conversations`}>
    {/* Owner, 28 October 2026: the title alone up top; hiding the panel lives beside the bot's name in the main
        header, and a new conversation starts from one clear button under the title. */}
    <div className="convo-head">
      <strong>Conversations</strong>
    </div>
    <div className="convo-new-row">
      <div className="convo-new-split">
        <button type="button" className="convo-new" aria-label="New conversation" title={fallback ? `Start a conversation in ${fallback.name}` : 'Start a conversation with no project'} disabled={!canCreate} onClick={() => onNew()}><Plus size={14} aria-hidden="true" />New conversation</button>
        <button type="button" className="convo-new-pick" aria-label="Choose the project for a new conversation" aria-haspopup="menu" title="Choose a project" disabled={!canCreate} onClick={(event) => openMenu(event.currentTarget, 'Start a conversation in', pickerItems())}><ChevronDown size={13} aria-hidden="true" /></button>
      </div>
    </div>
    {total > FILTER_THRESHOLD && <label className="convo-filter"><Search size={13} aria-hidden="true" /><input type="search" value={query} placeholder="Find a conversation" aria-label="Find a conversation" spellCheck={false} onChange={(event) => setQuery(event.target.value)} onKeyDown={(event) => { if (event.key === 'Escape' && query) { event.preventDefault(); event.stopPropagation(); setQuery('') } }} /></label>}
    <div className="convo-scroll">
      {tree.length > 0 && shown.length === 0 && <EmptyState icon={Search}>No conversation matches “{query.trim()}”.</EmptyState>}
      {tree.length === 0 && <EmptyState icon={MessageSquare}>No conversations with {agent.name} yet.</EmptyState>}
      {groups.map(({ key, project, nodes, live, settled }) => {
        const name = project?.name ?? 'No project'
        const folded = collapsedProjects.has(key)
        // A week idle, or settled by hand, files a conversation under Settled; the open one and a search keep it in view.
        const settledShown = settledOpen.has(key) || words.length > 0 || settled.some((node) => node.session.id === activeId || ancestorIds([node], activeId).length > 0)
        return <section key={key} className="convo-project" aria-label={name} data-project-id={project?.id ?? 'none'}>
          <h3 className="convo-group convo-project-head">
            <button type="button" className="convo-project-fold" aria-expanded={!folded} aria-label={`${folded ? 'Expand' : 'Collapse'} ${name}`} title={folded ? 'Show conversations' : 'Hide conversations'} onClick={() => toggleProject(key)}>
              <ChevronRight size={12} aria-hidden="true" className={`fold-chevron${folded ? '' : ' open'}`} />
              {/* A project with a conversation at work says so on its icon (owner, 29 November 2026), while its rows are folded away: open, each row says it itself. */}
              <span className={`project-icon-wrap${folded && nodes.some((node) => ['working', 'starting', 'cancelling'].includes(String(node.session.state))) ? ' working' : ''}`} title={folded && nodes.some((node) => ['working', 'starting', 'cancelling'].includes(String(node.session.state))) ? 'A conversation here is working' : undefined}><ProjectIcon project={project} size={13} /></span>
              <span className="convo-project-name" title={project?.path ?? undefined}>{name}</span>
              {project && projectActions?.projectMute?.(project) && <BellOff size={12} className="convo-project-muted" aria-label={`Notifications muted ${describeMute(projectActions.projectMute(project)!)}`} role="img" />}
            </button>
            {project?.tags && project.tags.length > 0 && <span className="project-tags" title={project.tags.join(', ')}>{project.tags.map((tag) => <span key={tag} className="project-tag">{tag}</span>)}</span>}
            {/* One slot on the right, as on Professional's device rows (owner, 29 November 2026): the count at rest, the ⋯ menu on
                hover or focus, which also starts a conversation here. */}
            <span className="convo-project-end">
              <span className="convo-project-count" aria-hidden="true">{nodes.length}</span>
              <span className="convo-project-tools">
                <button type="button" className="convo-action" aria-label={`${name} options`} aria-haspopup="menu" title="Options" onClick={(event) => openMenu(event.currentTarget, `${name} actions`, [
                  { label: 'New conversation here', icon: <Plus size={15} />, disabled: !canCreate || (!!project && !project.path), onSelect: () => onNew(project?.id ?? null) },
                  ...(project && projectActions ? ['separator' as const, ...projectItems(project)] : []),
                ])}><MoreHorizontal size={12} aria-hidden="true" /></button>
              </span>
            </span>
          </h3>
          <Collapse open={!folded}><ul className="convo-list">{live.map((node) => renderNode(node, 0))}</ul>
            {docked && live.length === 0 && settled.length > 0 && <p className="convo-empty convo-all-settled">Everything here is settled.</p>}
            {!docked && settled.length > 0 && <div className="convo-settled">
              <button type="button" className="convo-settled-head" aria-expanded={settledShown} onClick={() => setSettledOpen((current) => { const next = new Set(current); if (settledShown) next.delete(key); else next.add(key); return next })}>
                <ChevronRight size={12} aria-hidden="true" className={`fold-chevron${settledShown ? ' open' : ''}`} /><CheckCheck size={13} aria-hidden="true" /><span>Settled</span><span className="convo-settled-count">{settled.length}</span>
              </button>
              <Collapse open={settledShown}><ul className="convo-list convo-list-settled">{settled.map((node) => renderNode(node, 0))}</ul></Collapse>
            </div>}</Collapse>
        </section>
      })}
    </div>
    {shelfItems.length > 0 && <div className={`pro-shelf convo-shelf${shelfVisible ? ' open' : ''}`}>
      <button type="button" className="pro-settled-head" aria-expanded={shelfVisible} onClick={() => setShelfOpen(!shelfVisible)}>
        <span className="pro-shelf-icon" aria-hidden="true"><CheckCheck size={13} /></span><span className="pro-shelf-title">Settled</span><span className="pro-shelf-count">{shelfItems.length}</span>
        <ChevronRight size={13} aria-hidden="true" className={`pro-shelf-chevron${shelfVisible ? ' open' : ''}`} />
      </button>
      <Collapse open={shelfVisible}>
        <label className="pro-shelf-search"><Search size={13} aria-hidden="true" /><input type="search" value={shelfQuery} onChange={(event) => setShelfQuery(event.target.value)} onKeyDown={(event) => { if (event.key === 'Escape' && shelfQuery) { event.stopPropagation(); setShelfQuery('') } }} placeholder="Search settled conversations" aria-label="Search settled conversations" spellCheck={false} /></label>
        <ul className="convo-list pro-list-settled">{shelfShown.map(({ node, project, name }) => renderNode(node, 0, name, project))}</ul>
        {shelfShown.length === 0 && <p className="pro-empty">No settled conversation matches “{shelfQuery.trim()}”.</p>}
      </Collapse>
    </div>}
    {iconTarget && projects.find((project) => project.id === iconTarget.projectId) && projectActions?.onSetProjectIcon && <ProjectIconPicker project={projects.find((project) => project.id === iconTarget.projectId)!} position={iconTarget} onChange={(icon) => projectActions.onSetProjectIcon?.(projects.find((project) => project.id === iconTarget.projectId)!, icon)} onClose={() => { setIconTarget(null); requestAnimationFrame(() => lastTrigger.current?.focus()) }} />}
    {menu && <TeamMenu label={menu.label} position={menu} items={menu.items} onClose={closeMenu} />}
    {tagTarget && <TagEditor target={tagTarget} onClose={() => { setTagTarget(null); requestAnimationFrame(() => lastTrigger.current?.focus()) }} />}
  </aside>
}

function RenameField({ initial, onDone }: { initial: string; onDone: (value: string) => void }) {
  const [value, setValue] = useState(initial)
  const ref = useRef<HTMLInputElement>(null)
  const done = useRef(false)
  useEffect(() => { ref.current?.focus(); ref.current?.select() }, [])
  const finish = (save: boolean) => { if (done.current) return; done.current = true; onDone(save ? value.trim().slice(0, 120) : '') }
  return <input ref={ref} className="convo-rename" aria-label="Conversation name" value={value} maxLength={120}
    onChange={(event) => setValue(event.target.value)}
    onKeyDown={(event: KeyboardEvent<HTMLInputElement>) => { if (event.key === 'Enter') { event.preventDefault(); finish(true) } if (event.key === 'Escape') { event.preventDefault(); finish(false) } }}
    onBlur={() => finish(true)} />
}
