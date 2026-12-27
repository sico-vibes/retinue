// The menu of one employee, the same in the Classic sidebar and in the Desk column (22 December 2026).
import { Archive, Copy, Copy as Duplicate, Download, Eye, EyeOff, FolderInput, FolderOpen, FolderPlus, Lock, LockOpen, Mail, MailOpen, Pencil, Pin, PinOff, Settings2, Tag, Trash2 } from 'lucide-react'
import type { Agent, Project, Session } from '../types'
import { ProjectIcon } from './ProjectIcon'
import type { MenuItem, TagTarget, TeamSidebarActions } from './TeamSidebar'
import { isManager, mainSessionFor, sessionIsBusy } from './teamSelectors'

export type EmployeeMenuContext = {
  sessions: readonly Session[]; projects: readonly Project[]; unreadSessionIds: ReadonlySet<string>; pinnedIds: readonly string[]
  noun: string; botLock: boolean; actions: TeamSidebarActions; onTags: (target: TagTarget) => void
}

export function employeeMenu(agent: Agent, { sessions, projects, unreadSessionIds, pinnedIds, noun, botLock, actions, onTags }: EmployeeMenuContext): MenuItem[] {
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
    { label: 'Tags…', icon: <Tag size={15} />, disabled: locked, onSelect: () => onTags({ kind: 'bot', id: agent.id, name: agent.name, tags: [...(agent.tags ?? [])] }) },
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
