// One shape for an empty list or page (owner rule, restated 29 November 2026): centred in the space it has, an icon
// above, a short title when there is one, and the text centred below. A note inside a group (one empty project, a
// search with no match on a shelf) stays a quiet line; this is for when the whole area is empty. `art` takes the
// icon's place where the page has something of its own to show (SleepingFaces on Team and Tasks).
import type { ReactNode } from 'react'
import type { LucideIcon } from 'lucide-react'
import './emptyState.css'

export function EmptyState({ icon: Icon, art, title, children, action, className = '' }: { icon: LucideIcon; art?: ReactNode; title?: string; children?: ReactNode; action?: ReactNode; className?: string }) {
  return <div className={`empty-state ${className}`.trim()} role="status">
    {art ? <span className="empty-state-art" aria-hidden="true">{art}</span> : <span className="empty-state-icon" aria-hidden="true"><Icon size={20} /></span>}
    {title && <strong className="empty-state-title">{title}</strong>}
    {children && <p className="empty-state-text">{children}</p>}
    {action}
  </div>
}
