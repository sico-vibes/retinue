// One line for anything that went wrong (owner, 29 December 2026): an icon, the reason in at most two lines, and icon
// buttons at the end for what can be done about it and to dismiss it. It replaces the cards. The whole text is in the
// title when it is cut.
import type { ReactNode, Ref } from 'react'
import { X, type LucideIcon } from 'lucide-react'
import { TONE_ICON, type Tone } from './ToneNote'
import './problemLine.css'

export type LineAction = { key: string; label: string; icon: LucideIcon; onClick: () => void; busy?: boolean; expanded?: boolean; title?: string }

export function ProblemLine({ id, ref, tone = 'danger', icon, text, title, label, role = 'group', className = '', actions = [], menu, onDismiss, dismissLabel = 'Dismiss', children }: {
  id?: string
  ref?: Ref<HTMLDivElement>
  tone?: Tone
  icon?: LucideIcon
  /** The reason, in plain words. Two lines are shown; the rest is in the title. */
  text: ReactNode
  title?: string
  label?: string
  role?: 'group' | 'alert' | 'status'
  className?: string
  /** What can be done next, the best first. */
  actions?: readonly LineAction[]
  /** A menu for what does not deserve a button of its own. */
  menu?: ReactNode
  onDismiss?: () => void
  dismissLabel?: string
  /** Opened under the line by one of its buttons, never shown on its own. */
  children?: ReactNode
}) {
  const Icon = icon ?? TONE_ICON[tone]
  return <div id={id} ref={ref} tabIndex={id ? -1 : undefined} className={`problem-line ${className}`.trim()} data-tone={tone} role={role} aria-label={label}>
    <Icon size={16} aria-hidden="true" />
    <span className="problem-line-text" title={title ?? (typeof text === 'string' ? text : undefined)}>{text}</span>
    <span className="problem-line-end">
      {actions.map(({ key, label: name, icon: ActionIcon, onClick, busy, expanded, title: hint }) => <button key={key} type="button" className="problem-line-button" data-action={key} aria-label={name} title={hint ?? name} aria-expanded={expanded} aria-busy={busy || undefined} disabled={busy} onClick={onClick}><ActionIcon size={16} aria-hidden="true" /></button>)}
      {menu}
      {onDismiss && <button type="button" className="problem-line-button" data-action="dismiss" aria-label={dismissLabel} title={dismissLabel} onClick={onDismiss}><X size={16} aria-hidden="true" /></button>}
    </span>
    {children && <div className="problem-line-more">{children}</div>}
  </div>
}
