// One shape for an empty list or page (owner rule, restated 29 November 2026): centred in the space it has, an icon
// above, a short title when there is one, and the text centred below. A note inside a group (one empty project, a
// search with no match on a shelf) stays a quiet line; this is for when the whole area is empty.
import type { ReactNode } from 'react'
import type { LucideIcon } from 'lucide-react'
import './emptyState.css'

export function EmptyState({ icon: Icon, title, children, action, className = '' }: { icon: LucideIcon; title?: string; children?: ReactNode; action?: ReactNode; className?: string }) {
  return <div className={`empty-state ${className}`.trim()} role="status">
    <span className="empty-state-icon" aria-hidden="true"><Icon size={20} /></span>
    {title && <strong className="empty-state-title">{title}</strong>}
    {children && <p className="empty-state-text">{children}</p>}
    {action}
  </div>
}
