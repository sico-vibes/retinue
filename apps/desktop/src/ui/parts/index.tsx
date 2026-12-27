// Shared parts (22 December 2026): one switch, one button, one segmented control, one empty state. New screens use
// these; a screen that needs another shape changes the part, not a copy of it.
import { useEffect, useId, useLayoutEffect, useRef, useState, type ButtonHTMLAttributes, type KeyboardEvent, type ReactNode } from 'react'
import { AlertTriangle, Check, Info, X } from 'lucide-react'
import { dismissToast, useToasts } from './toast'
import { STATUS_WORD, type EmployeeStatus } from './status'
import './parts.css'

const cx = (...names: (string | false | null | undefined)[]) => names.filter(Boolean).join(' ')

/**
 * The one switch. It flips at once, saves in the background and flips back with a line under it when the save fails, so
 * one slow save never locks the others. `onSave` may return nothing (a local setting) or a promise.
 */
export function Switch({ checked, onSave, label, labelledBy, describedBy, settingKey, disabled = false, small = false, id, className }: { checked: boolean; onSave: (next: boolean) => unknown; label?: string; labelledBy?: string; describedBy?: string; settingKey?: string; disabled?: boolean; small?: boolean; id?: string; className?: string }) {
  const [shown, setShown] = useState(checked)
  const [state, setState] = useState<'idle' | 'saving' | 'failed'>('idle')
  const [seen, setSeen] = useState(checked)
  const turn = useRef(0)
  const problemId = useId()
  // The stored value moved (another window, an agent, a refresh): follow it.
  if (seen !== checked) { setSeen(checked); if (state !== 'saving') { setShown(checked); setState('idle') } }
  const flip = () => {
    const next = !shown, mine = ++turn.current
    setShown(next); setState('saving')
    const settle = (ok: boolean) => { if (turn.current !== mine) return; if (!ok) setShown(!next); setState(ok ? 'idle' : 'failed') }
    try { Promise.resolve(onSave(next)).then((result) => settle(result !== false), () => settle(false)) } catch { settle(false) }
  }
  const button = <button type="button" id={id} role="switch" aria-checked={shown} aria-label={label} aria-labelledby={labelledBy} aria-describedby={cx(describedBy, state === 'failed' && problemId) || undefined} disabled={disabled} data-setting={settingKey} data-state={state === 'idle' ? undefined : state} className={cx('toggle', shown && 'on', small && 'small', className)} onClick={flip}><i aria-hidden="true" /></button>
  // One wrapper in every state, so the button keeps the keyboard when a save fails; it has no box until then.
  return <span className="part-switch" data-failed={state === 'failed' || undefined}>{button}{state === 'failed' && <span className="part-switch-problem" id={problemId} role="alert">Could not save. Try again.</span>}</span>
}

const TONE = { primary: 'primary-button', neutral: 'secondary-button', quiet: 'ghost-button', danger: 'secondary-button danger' } as const
/** The one button. `busy` keeps its width and its label for screen readers. */
export function Button({ tone = 'neutral', size = 'm', busy = false, icon, className, disabled, children, ...rest }: Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'type'> & { tone?: keyof typeof TONE; size?: 's' | 'm' | 'l'; busy?: boolean; icon?: ReactNode; type?: 'button' | 'submit' }) {
  return <button type="button" {...rest} className={cx(TONE[tone], 'part-button', `size-${size}`, className)} disabled={disabled || busy} aria-busy={busy || undefined}>
    {icon}<span className="part-button-label">{children}</span>{busy && <span className="part-button-spinner" aria-hidden="true"><i /></span>}
  </button>
}

export interface SegmentOption<T extends string> { value: T; label: ReactNode; name?: string; disabled?: boolean }
/** Two to five choices, one always on. Arrow keys move the choice; `as="tabs"` for a control that swaps a panel. */
export function Segments<T extends string>({ label, value, options, onChange, as = 'radio', settingKey, className }: { label: string; value: T; options: readonly SegmentOption<T>[]; onChange: (value: T) => void; as?: 'radio' | 'tabs'; settingKey?: string; className?: string }) {
  const root = useRef<HTMLDivElement>(null)
  const [plate, setPlate] = useState<{ x: number; width: number } | null>(null)
  const [ready, setReady] = useState(false)
  const names = options.map((option) => `${option.value}:${typeof option.label === 'string' ? option.label : ''}`).join('|')
  useLayoutEffect(() => {
    const measure = () => {
      const on = root.current?.querySelector<HTMLElement>('[data-on="true"]')
      setPlate((before) => { if (!on || !on.offsetWidth) return null; return before && before.x === on.offsetLeft && before.width === on.offsetWidth ? before : { x: on.offsetLeft, width: on.offsetWidth } })
    }
    measure()
    if (typeof ResizeObserver === 'undefined' || !root.current) return
    const observer = new ResizeObserver(measure); observer.observe(root.current)
    return () => observer.disconnect()
  }, [value, names])
  // The plate takes its first place without sliding in from the left.
  useEffect(() => { if (plate && !ready) setReady(true) }, [plate, ready])
  const move = (event: KeyboardEvent) => {
    const step = event.key === 'ArrowRight' || event.key === 'ArrowDown' ? 1 : event.key === 'ArrowLeft' || event.key === 'ArrowUp' ? -1 : 0
    const open = options.filter((option) => !option.disabled)
    const at = open.findIndex((option) => option.value === value)
    const next = event.key === 'Home' ? open[0] : event.key === 'End' ? open.at(-1) : step ? open[(at + step + open.length) % open.length] : undefined
    if (!next) return
    event.preventDefault()
    onChange(next.value)
    root.current?.querySelector<HTMLElement>(`[data-value="${CSS.escape(next.value)}"]`)?.focus()
  }
  const tabs = as === 'tabs'
  return <div ref={root} className={cx('part-segments', className)} role={tabs ? 'tablist' : 'radiogroup'} aria-label={label} data-setting={settingKey} onKeyDown={move}>
    {plate && <span className={cx('part-segments-plate', !ready && 'still')} style={{ width: plate.width, transform: `translateX(${plate.x}px)` }} aria-hidden="true" />}
    {options.map((option) => { const on = option.value === value; return <button key={option.value} type="button" role={tabs ? 'tab' : 'radio'} data-value={option.value} data-on={on || undefined} {...(tabs ? { 'aria-selected': on } : { 'aria-checked': on })} aria-label={option.name} tabIndex={on ? 0 : -1} disabled={option.disabled} onClick={() => onChange(option.value)}>{option.label}</button> })}
  </div>
}

/** A screen or section that could not load: what failed, why if known, and a way to try again. */
export function LoadError({ title, detail, onRetry, busy }: { title: string; detail?: ReactNode; onRetry?: () => void; busy?: boolean }) {
  return <div className="part-load-error" role="alert"><AlertTriangle size={16} aria-hidden="true" /><span>{title}{detail && <small>{detail}</small>}</span>{onRetry && <Button onClick={onRetry} busy={busy}>Try again</Button>}</div>
}

/** The frame Team, Tasks, Automations and Usage share: one gutter, one title line, actions on the right. */
export function Page({ title, intro, actions, wide = false, className, children }: { title: string; intro?: ReactNode; actions?: ReactNode; wide?: boolean; className?: string; children: ReactNode }) {
  return <div className={cx('part-page', wide && 'wide', className)}>
    <header className="part-page-head"><div className="part-page-title"><h1>{title}</h1>{intro && <p>{intro}</p>}</div>{actions && <div className="part-page-actions">{actions}</div>}</header>
    {children}
  </div>
}

export function StatusWord({ status, detail, className }: { status: EmployeeStatus; detail?: ReactNode; className?: string }) {
  return <span className={cx('part-status', className)} data-status={status}><i aria-hidden="true" />{STATUS_WORD[status]}{detail && <>{' · '}{detail}</>}</span>
}

export function Toasts() {
  const list = useToasts()
  return <div className="part-toasts" aria-live="polite" aria-relevant="additions">
    {list.map((item) => <div key={item.id} className="part-toast" data-tone={item.tone} role={item.tone === 'danger' ? 'alert' : 'status'}>
      {item.tone === 'danger' ? <AlertTriangle size={14} aria-hidden="true" /> : item.tone === 'success' ? <Check size={14} aria-hidden="true" /> : <Info size={14} aria-hidden="true" />}
      <span>{item.text}</span>
      {item.action && <Button size="s" onClick={() => { item.action!.run(); dismissToast(item.id) }}>{item.action.label}</Button>}
      <button type="button" className="icon-button" aria-label="Dismiss" onClick={() => dismissToast(item.id)}><X size={14} aria-hidden="true" /></button>
    </div>)}
  </div>
}

export { employeeStatus, byStatus, STATUS_WORD, STATUS_ORDER, type EmployeeStatus } from './status'
export { toast, dismissToast } from './toast'
// Two parts the app already had, offered from the same place.
export { EmptyState } from '../EmptyState'
export { Keys } from '../Keys'
