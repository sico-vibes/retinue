// The Desk layout's one navigation column (22 December 2026): people on top as portraits, then one list of
// conversations in order of attention. Choosing a portrait narrows the list in place. Folded, the column is a strip of
// portraits. It replaces the Employees and Conversations columns only while the owner chose Desk.
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { AlertCircle, Archive, ChevronDown, ChevronRight, Clock3, Eye, Hash, ListChecks, MessageSquarePlus, PanelLeftClose, PanelLeftOpen, Pencil, Search, Trash2, Users, X } from 'lucide-react'
import type { Agent, BoardTask, PermissionRequest, Project, Session } from '../../types'
import { BlobCanvas } from '../../blob/BlobCanvas'
import { agentLook } from '../../blob/look'
import { agentColorHex } from '../agentColor'
import { Keys, STATUS_WORD, type EmployeeStatus } from '../parts'
import { shortTime } from '../rosterSelectors'
import { TagEditor, TeamMenu, type MenuItem, type TagTarget, type TeamSidebarActions } from '../TeamSidebar'
import { employeeMenu } from '../employeeMenu'
import { sessionIsBusy } from '../teamSelectors'
import { useEntityNoun } from '../vocabulary'
import { WorkTimer } from '../workTimer'
import { DESK_SECTIONS, deskPeople, deskRows, type DeskRow } from './deskModel'
import { deskFilter, setDeskFilter, useDeskFilter, useDeskFold } from './deskState'
import './desk.css'

/** Rows before "Show more", and how many each press adds: portraits are drawn, so a long history arrives in steps. */
const FIRST = 12, STEP = 30
type Place = 'team' | 'tasks' | 'schedules'
export type DeskSidebarProps = {
  agents: readonly Agent[]; sessions: readonly Session[]; projects: readonly Project[]; permissions: readonly PermissionRequest[]
  /** The board, for the ones only the owner can move on. */
  tasks?: readonly BoardTask[]
  unread: ReadonlySet<string>; pinnedIds: readonly string[]; now: number; selectedSessionId: string | null; connected: boolean
  onOpen: (session: Session) => void; onOpenEmployee: (agent: Agent) => void; onNew: (agent: Agent | null) => void; onSearch: () => void; onPlace: (place: Place) => void; place: Place | null
  /** The same actions the Classic sidebar has. */
  actions: TeamSidebarActions; botLock?: boolean
  onRename: (session: Session) => void; onArchive: (session: Session) => void; onDelete: (session: Session) => void
  /** Groups, other machines and setup, exactly as the classic column draws them. */
  banner?: ReactNode; extras?: ReactNode
}

function Portrait({ agent, status, size, chosen, label, onClick, onContextMenu }: { agent: Agent; status: EmployeeStatus; size: number; chosen: boolean; label: string; onClick: () => void; onContextMenu: (event: React.MouseEvent<HTMLButtonElement>) => void }) {
  return <button type="button" className="desk-person" data-status={status} aria-pressed={chosen} aria-label={label} title={label} onClick={onClick} onContextMenu={onContextMenu}>
    <span className="desk-person-art"><BlobCanvas decorative color={agentColorHex(agent.color)} size={size} mini mood="idle" look={agentLook(agent)} label={agent.name} /></span>
    <span className="desk-person-name">{agent.name}</span>
  </button>
}

function Row({ row, face, selected, onOpen, onMenu }: { row: DeskRow; face: boolean; selected: boolean; onOpen: () => void; onMenu: (x: number, y: number, trigger: HTMLElement) => void }) {
  const place = row.session.projectName || row.session.workspaceLabel
  return <li>
    <button type="button" className={`desk-row${selected ? ' selected' : ''}${row.unread ? ' unread' : ''}`} data-section={row.section} data-failed={row.failed || undefined} data-session-id={row.session.id} aria-current={selected ? 'page' : undefined} onClick={onOpen}
      onContextMenu={(event) => { event.preventDefault(); onMenu(event.clientX, event.clientY, event.currentTarget) }}
      onKeyDown={(event) => { if (event.key === 'ContextMenu' || (event.shiftKey && event.key === 'F10')) { event.preventDefault(); const box = event.currentTarget.getBoundingClientRect(); onMenu(box.left + 24, box.bottom, event.currentTarget) } }}>
      {face && <span className="desk-row-face" aria-hidden="true">{row.agent ? <BlobCanvas decorative color={agentColorHex(row.agent.color)} size={24} mini mood="idle" look={agentLook(row.agent)} label={row.agent.name} /> : <i />}</span>}
      <span className="desk-row-copy">
        <span className="desk-row-top"><strong dir="auto">{row.title}</strong><span className="desk-row-time">{row.section === 'working' && row.status === 'working' && row.since ? <WorkTimer since={row.since} /> : row.since ? shortTime(row.since) : ''}</span></span>
        <span className="desk-row-line" dir="auto">{row.failed && <AlertCircle size={14} aria-hidden="true" />}<span className="sr-only">{row.agent?.name ?? 'Employee'}, {row.failed ? 'failed' : STATUS_WORD[row.status]}. </span>{row.line || place || ''}{row.section === 'earlier' && row.line && place ? <em>{place}</em> : null}</span>
      </span>
    </button>
  </li>
}

export function DeskSidebar(props: DeskSidebarProps) {
  const { agents, sessions, permissions, unread, tasks, pinnedIds, now, selectedSessionId, connected, onOpen, onNew } = props
  const [folded, setFolded] = useDeskFold()
  const filter = useDeskFilter()
  const [limit, setLimit] = useState(FIRST)
  const [menu, setMenu] = useState<{ items: MenuItem[]; x: number; y: number; label: string; trigger: HTMLElement } | null>(null)
  const list = useRef<HTMLDivElement>(null)
  const facts = useMemo(() => ({ agents, sessions, permissions, unread, now, tasks }), [agents, sessions, permissions, unread, now, tasks])
  const [showHidden, setShowHidden] = useState(false)
  const hidden = agents.filter((agent) => agent.hidden && !agent.archived && !agent.parentAgentId).length
  const people = useMemo(() => deskPeople(facts, pinnedIds, showHidden), [facts, pinnedIds, showHidden])
  const chosen = people.find((person) => person.agent.id === filter)?.agent ?? null
  const rows = useMemo(() => deskRows(facts, chosen?.id ?? null), [facts, chosen?.id])
  const waiting = rows.filter((row) => row.section === 'needs-you').length
  // The person the filter named is gone (archived, hidden): show everyone again.
  useEffect(() => { if (filter && !chosen && people.length) setDeskFilter(null) }, [filter, chosen, people.length])
  useEffect(() => { setLimit(FIRST) }, [chosen?.id])

  const closeMenu = () => { const trigger = menu?.trigger; setMenu(null); requestAnimationFrame(() => trigger?.focus()) }
  const noun = useEntityNoun()
  const [tags, setTags] = useState<TagTarget | null>(null)
  const personMenu = (agent: Agent): MenuItem[] => [
    { label: 'New conversation', icon: <MessageSquarePlus size={15} />, disabled: !connected, onSelect: () => onNew(agent) }, 'separator',
    ...employeeMenu(agent, { sessions, projects: props.projects, unreadSessionIds: unread, pinnedIds, noun, botLock: props.botLock === true, actions: props.actions, onTags: setTags }),
  ]
  const rowMenu = (session: Session): MenuItem[] => [
    { label: 'Rename', icon: <Pencil size={15} />, onSelect: () => props.onRename(session) },
    { label: 'Copy conversation ID', icon: <Hash size={15} />, onSelect: () => void navigator.clipboard.writeText(session.id).catch(() => undefined) },
    'separator',
    { label: 'Archive', icon: <Archive size={15} />, disabled: sessionIsBusy(session), onSelect: () => props.onArchive(session) },
    { label: 'Delete…', icon: <Trash2 size={15} />, danger: true, disabled: sessionIsBusy(session), onSelect: () => props.onDelete(session) },
  ]
  const openPersonMenu = (agent: Agent) => (event: React.MouseEvent<HTMLButtonElement>) => { event.preventDefault(); setMenu({ items: personMenu(agent), x: event.clientX, y: event.clientY, label: agent.name, trigger: event.currentTarget }) }
  const pick = (agent: Agent) => { if (deskFilter() === agent.id && !folded) { setDeskFilter(null); return } setDeskFilter(agent.id); props.onOpenEmployee(agent) }
  const arrows = (event: React.KeyboardEvent) => {
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return
    const buttons = Array.from(list.current?.querySelectorAll<HTMLButtonElement>('.desk-row') ?? [])
    const at = buttons.indexOf(document.activeElement as HTMLButtonElement)
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? buttons.length - 1 : at < 0 ? 0 : Math.min(buttons.length - 1, Math.max(0, at + (event.key === 'ArrowDown' ? 1 : -1)))
    if (buttons[next]) { event.preventDefault(); buttons[next].focus() }
  }

  const menuNode = <>{menu && <TeamMenu items={menu.items} position={{ x: menu.x, y: menu.y }} label={menu.label} onClose={closeMenu} />}{tags && <TagEditor target={tags} onClose={() => setTags(null)} />}</>
  if (folded) return <nav className="desk desk-folded" aria-label="Employees">
    <button type="button" className="icon-button" aria-label="Open the sidebar" title="Open the sidebar" onClick={() => setFolded(false)}><PanelLeftOpen size={16} /></button>
    <button type="button" className="icon-button" aria-label="Search" title="Search" onClick={props.onSearch}><Search size={16} /></button>
    <div className="desk-strip">{people.map(({ agent, status }) => <Portrait key={agent.id} agent={agent} status={status} size={36} chosen={sessions.find((session) => session.id === selectedSessionId)?.agentId === agent.id} label={`${agent.name}, ${STATUS_WORD[status]}`} onClick={() => pick(agent)} onContextMenu={openPersonMenu(agent)} />)}</div>
    {menuNode}
  </nav>

  let shown = 0
  return <div className="desk">
    <div className="desk-tools">
      <button type="button" className="desk-search" onClick={props.onSearch}><Search size={14} aria-hidden="true" /><span>Search</span><Keys keys="Ctrl+K" /></button>
      <button type="button" className="icon-button" aria-label="Fold the sidebar" title="Fold the sidebar" onClick={() => setFolded(true)}><PanelLeftClose size={16} /></button>
    </div>
    <nav className="desk-places" aria-label="Pages">
      {([['team', 'Team', Users], ['tasks', 'Tasks', ListChecks], ['schedules', 'Schedules', Clock3]] as const).map(([id, label, Icon]) => <button key={id} type="button" aria-current={props.place === id ? 'page' : undefined} disabled={!connected} onClick={() => props.onPlace(id)}><Icon size={14} aria-hidden="true" />{label}</button>)}
    </nav>
    {props.banner}
    <div className="desk-people" role="group" aria-label="Employees">
      {people.map(({ agent, status }) => <Portrait key={agent.id} agent={agent} status={status} size={36} chosen={agent.id === chosen?.id} label={`${agent.name}, ${STATUS_WORD[status]}`} onClick={() => pick(agent)} onContextMenu={openPersonMenu(agent)} />)}
    </div>
    {hidden > 0 && <button type="button" className="desk-more desk-hidden" aria-pressed={showHidden} onClick={() => setShowHidden((value) => !value)}><Eye size={14} aria-hidden="true" />{showHidden ? 'Hide them again' : `Show ${hidden} hidden`}</button>}
    <div className="desk-list-head">
      <h2>{chosen ? chosen.name : 'Conversations'}</h2>
      {chosen && <button type="button" className="desk-clear" onClick={() => setDeskFilter(null)}>Show all<X size={12} aria-hidden="true" /></button>}
      <button type="button" className="icon-button" aria-label={chosen ? `New conversation with ${chosen.name}` : 'New conversation'} title={chosen ? `New conversation with ${chosen.name}` : 'New conversation'} disabled={!connected} onClick={() => onNew(chosen)}><MessageSquarePlus size={16} /></button>
    </div>
    <div className="sr-only" aria-live="polite">{waiting ? `${waiting} ${waiting === 1 ? 'conversation needs' : 'conversations need'} you` : ''}</div>
    <div className="desk-list" ref={list} onKeyDown={arrows}>
      {DESK_SECTIONS.map((section) => {
        const own = rows.filter((row) => row.section === section.id)
        if (!own.length) return null
        const visible = section.id === 'earlier' ? own.slice(0, Math.max(3, limit - shown)) : own
        shown += visible.length
        return <section key={section.id} aria-label={section.label} data-section={section.id}>
          <h3>{section.label}<span>{own.length}</span></h3>
          <ul>{visible.map((row) => <Row key={row.session.id} row={row} face={!chosen} selected={row.session.id === selectedSessionId} onOpen={() => onOpen(row.session)} onMenu={(x, y, trigger) => setMenu({ items: rowMenu(row.session), x, y, label: row.title, trigger })} />)}</ul>
        </section>
      })}
      {!rows.length && <p className="desk-none">{chosen ? `No conversations with ${chosen.name} yet.` : 'No conversations yet.'}{connected && <button type="button" className="secondary-button" onClick={() => onNew(chosen)}>Start one</button>}</p>}
      {limit > FIRST || shown < rows.length ? <button type="button" className="desk-more" onClick={() => setLimit((value) => (shown < rows.length ? value + STEP : FIRST))}>{shown < rows.length ? <ChevronRight size={14} aria-hidden="true" /> : <ChevronDown size={14} aria-hidden="true" />}{shown < rows.length ? `Show ${Math.min(STEP, rows.length - shown)} more` : 'Show fewer'}</button> : null}
      {!chosen && props.extras}
    </div>
    {menuNode}
  </div>
}
