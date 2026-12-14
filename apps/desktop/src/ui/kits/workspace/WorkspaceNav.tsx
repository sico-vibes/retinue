// The Workspace kit (owner, 14 December 2026): a theme that changes the shell, not only its colours. The sidebar opens
// with a list of places, each a full-width button with its icon and name, then a divider, then the team as usual. The
// icon buttons at the top and the "Hire an employee" link it replaces are hidden by workspace.css while the kit is on.
// A theme only names this kit; the component is compiled into Retinue (AGENTS.md, 10 December 2026).
import { BarChart3, CalendarClock, FolderPlus, ListChecks, Search, SquarePen, UserPlus } from 'lucide-react'
import type { ComponentType } from 'react'
import './workspace.css'

export type WorkspacePlace = 'new' | 'search' | 'tasks' | 'scheduled' | 'usage' | 'project' | 'hire'

type Place = { id: WorkspacePlace; label: string; Icon: ComponentType<{ size?: number; 'aria-hidden'?: boolean }>; keys?: string }
export const WORKSPACE_PLACES: readonly Place[] = [
  { id: 'new', label: 'New conversation', Icon: SquarePen, keys: 'Ctrl N' },
  { id: 'search', label: 'Search', Icon: Search, keys: 'Ctrl K' },
  { id: 'tasks', label: 'Tasks', Icon: ListChecks },
  { id: 'scheduled', label: 'Scheduled', Icon: CalendarClock },
  { id: 'usage', label: 'Usage', Icon: BarChart3 },
  { id: 'project', label: 'New project', Icon: FolderPlus },
  { id: 'hire', label: 'Hire an employee', Icon: UserPlus },
]

export function WorkspaceNav({ active, disabled, onOpen, hidden = [] }: { active: Partial<Record<WorkspacePlace, boolean>>; disabled?: boolean; onOpen: (place: WorkspacePlace) => void; hidden?: readonly WorkspacePlace[] }) {
  return <nav className="workspace-nav" aria-label="Places">
    <ul>{WORKSPACE_PLACES.filter((place) => !hidden.includes(place.id)).map(({ id, label, Icon, keys }) => <li key={id}>
      <button type="button" className={`workspace-place${active[id] ? ' is-active' : ''}`} aria-pressed={id === 'tasks' || id === 'scheduled' || id === 'usage' ? !!active[id] : undefined} disabled={disabled && id !== 'search'} onClick={() => onOpen(id)}>
        <Icon size={16} aria-hidden />
        <span>{label}</span>
        {keys && <kbd aria-hidden="true">{keys}</kbd>}
      </button>
    </li>)}</ul>
  </nav>
}
