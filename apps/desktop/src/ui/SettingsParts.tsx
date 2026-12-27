import { createContext, useContext, useId, useState, type ComponentProps, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { ChevronDown, CircleHelp, FlaskConical, MoreHorizontal } from 'lucide-react'
import { useTooltip } from './useTooltip'
import { CardMenu } from './CardMenu'
import { Segments, Switch } from './parts'
import { Select } from './Select'
import { settingEntry, type SettingKey } from './settingsIndex'
import './tooltipPortal.css'

/** The small "Experiment" badge (12 December 2026). One component, so every
 * experimental surface — a theme pack, the Telemetry tab — looks the same. */
export function ExperimentalTag() {
  return <span className="theme-pack-tag"><FlaskConical size={11} aria-hidden="true" />Experiment</span>
}

/** A titled group of rows in a rounded card. Shared by Settings pages. `quiet` keeps the title for screen readers and
 * for search, where it would only repeat the page's own name. */
export function SettingsGroup({ title, action, quiet = false, className = '', children }: { title: string; action?: ReactNode; quiet?: boolean; className?: string; children: ReactNode }) {
  const id = useId()
  return <section className={`settings-group${quiet ? ' is-quiet' : ''} ${className}`.trim()} aria-labelledby={id}>
    <div className={`settings-group-head${quiet && !action ? ' sr-only' : ''}`}><h3 id={id} className={quiet ? 'sr-only' : undefined}>{title}</h3>{action}</div>
    <div className="settings-card">{children}</div>
  </section>
}

/** A "?" that explains something on hover or keyboard focus, for a place with no room for a line of text.
 *
 * The bubble renders in a portal on document.body and is clamped to the
 * viewport, so the Settings sheet's overflow can no longer clip it.
 */
export function HelpTip({ text, id, about, align = 'center', placement = 'top', bubbleClassName = '' }: { text: ReactNode; id?: string; /** What it explains, for its name: "About Close to tray". */ about?: string; align?: 'center' | 'start' | 'end'; placement?: 'top' | 'bottom'; bubbleClassName?: string }) {
  const fallbackId = useId()
  const bubbleId = id ?? fallbackId
  const { anchor, bubble, point, open, bind } = useTooltip<HTMLSpanElement>(placement, [text])
  return <span ref={anchor} className={`help-tip align-${align} place-${placement}`} {...bind}>
    <button type="button" className="help-tip-trigger" aria-label={about ? `About ${about}` : 'What does this do?'} aria-describedby={bubbleId}><CircleHelp size={14} aria-hidden="true" /></button>
    {createPortal(<span ref={bubble} className={`help-tip-bubble tip-portal ${bubbleClassName}`.trim()} role="tooltip" id={bubbleId} data-open={open ? 'true' : 'false'} style={point}>{text}</span>, document.body)}
  </span>
}

/** The most a row says without being asked (22 December 2026): one line. The rest waits behind "Learn more". */
export const HINT_MAX = 90
/** A long explanation as the sentence that shows and the rest. A text with no sentence break near the start stays whole. */
export function splitHint(hint: string): { short: string; rest: string } {
  if (hint.length <= HINT_MAX) return { short: hint, rest: '' }
  let at = -1
  for (const match of hint.matchAll(/[.:!?]\s+(?=[A-Z"'“])/g)) { if (match.index + 1 > HINT_MAX + 20) break; at = match.index + 1 }
  return at < 0 ? { short: hint, rest: '' } : { short: hint.slice(0, at), rest: hint.slice(at).trim() }
}

/**
 * The title side of a row: the name, then one line under it (22 December 2026, in both looks). A longer explanation
 * opens in place; its full text stays in the page either way, so a screen reader or an agent reads all of it.
 * `detail` is for live values (a version, a folder, a status) that stay visible.
 */
export function RowCopy({ label, labelId, hint, hintId, detail }: { label: ReactNode; labelId?: string; hint?: ReactNode; hintId?: string; detail?: ReactNode; /** Kept for callers from before the "?" went. */ tipAlign?: 'center' | 'start' | 'end' }) {
  const [open, setOpen] = useState(false)
  const { short, rest } = typeof hint === 'string' ? splitHint(hint) : { short: hint, rest: '' }
  return <span className="settings-row-copy">
    <span className="settings-row-title"><strong id={labelId}>{label}</strong></span>
    {hint && <small className="settings-row-desc"><span id={hintId}>{short}{rest && <span hidden={!open}> {rest}</span>}</span>{rest && <>{' '}<button type="button" className="settings-row-more" aria-expanded={open} aria-label={typeof label === 'string' ? `${open ? 'Show less' : 'Learn more'} about ${label}` : undefined} onClick={(event) => { event.stopPropagation(); setOpen(!open) }}>{open ? 'Show less' : 'Learn more'}</button></>}</small>}
    {detail && <small>{detail}</small>}
  </span>
}

type RowFacts = { settingKey?: SettingKey; name?: string; hintId?: string }
const RowContext = createContext<RowFacts>({})

/**
 * One setting. `settingKey` is its name in settingsIndex.ts: it puts `data-setting` on the row, supplies the label when
 * none is given, and reaches the control inside with the row's name and explanation.
 */
export function SettingsRow({ settingKey, label, hint, detail, children, stacked = false }: { settingKey?: SettingKey; label?: ReactNode; hint?: ReactNode; detail?: ReactNode; children?: ReactNode; stacked?: boolean }) {
  const hintId = useId()
  const title = label ?? (settingKey ? settingEntry(settingKey).label : '')
  return <RowContext.Provider value={{ settingKey, name: typeof title === 'string' ? title : settingKey && settingEntry(settingKey).label, hintId: hint ? hintId : undefined }}>
    <div className={stacked ? 'settings-row stacked' : 'settings-row'} data-setting={settingKey}>
      <RowCopy label={title} hint={hint} hintId={hintId} detail={detail} />
      {children && <span className="settings-row-control">{children}</span>}
    </div>
  </RowContext.Provider>
}

/** A row that opens to show the rows behind it: the parts of a page most people never touch. Keep its hint short. */
export function SettingsFold({ settingKey, label, hint, value, startOpen = false, children }: { settingKey?: SettingKey; label?: string; hint?: string; value?: ReactNode; startOpen?: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(startOpen)
  const body = useId()
  const title = label ?? (settingKey ? settingEntry(settingKey).label : '')
  return <div className={`settings-fold${open ? ' is-open' : ''}`} data-setting={settingKey}>
    <button type="button" className="settings-fold-head" aria-expanded={open} aria-controls={body} onClick={() => setOpen(!open)}>
      <span className="settings-row-copy"><strong>{title}</strong>{hint && <small className="settings-row-desc">{hint}</small>}</span>
      {value && <span className="settings-fold-value">{value}</span>}<ChevronDown size={16} aria-hidden="true" />
    </button>
    <div id={body} className="settings-fold-body" hidden={!open}>{open && children}</div>
  </div>
}

/**
 * The switch of a `SettingsRow`: named, explained and keyed by its row. `ask` may take the press over (to open a consent
 * dialog): when it returns true nothing flips, and the switch follows the stored value once the owner has agreed.
 */
export function RowSwitch({ ask, label, ...rest }: Omit<ComponentProps<typeof Switch>, 'settingKey' | 'describedBy' | 'labelledBy'> & { ask?: (next: boolean) => boolean }) {
  const row = useContext(RowContext)
  const control = <Switch {...rest} label={label ?? row.name} settingKey={row.settingKey} describedBy={row.hintId} />
  if (!ask) return control
  return <span className="settings-ask" onClickCapture={(event) => { if (!rest.disabled && ask(!rest.checked)) { event.preventDefault(); event.stopPropagation() } }}>{control}</span>
}

/** Shows a choice at once, saves it in the background and puts it back with a line under it when the save fails. */
function useOptimistic<T>(value: T, onSave: (next: T) => unknown) {
  const [state, setState] = useState<{ seen: T; shown: T; failed: boolean }>({ seen: value, shown: value, failed: false })
  if (state.seen !== value) setState({ seen: value, shown: value, failed: false })
  const save = (next: T) => {
    const before = state.shown
    setState((now) => ({ ...now, shown: next, failed: false }))
    const fail = () => setState((now) => now.shown === next ? { ...now, shown: before, failed: true } : now)
    try { Promise.resolve(onSave(next)).then((result) => { if (result === false) fail() }, fail) } catch { fail() }
  }
  return { shown: state.shown, failed: state.failed, save }
}
const notSaved = <span className="part-switch-problem" role="alert">Could not save. Try again.</span>

/** The dropdown of a `SettingsRow`, with a save state of its own: nothing else on the page waits for it. */
export function RowSelect({ value, onSave, ariaLabel, variant = 'muted', ...rest }: Omit<ComponentProps<typeof Select>, 'onChange' | 'ariaLabel'> & { ariaLabel?: string; onSave: (next: string) => unknown }) {
  const row = useContext(RowContext)
  const { shown, failed, save } = useOptimistic(value, onSave)
  return <span className="part-switch"><Select {...rest} variant={variant} value={shown} ariaLabel={ariaLabel ?? row.name ?? ''} describedBy={rest.describedBy ?? row.hintId} onChange={save} />{failed && notSaved}</span>
}

/** Two to five choices in a `SettingsRow`, with a save state of its own. */
export function RowSegments<T extends string>({ value, onSave, options, label }: { value: T; onSave: (next: T) => unknown; options: ComponentProps<typeof Segments<T>>['options']; label?: string }) {
  const row = useContext(RowContext)
  const { shown, failed, save } = useOptimistic(value, onSave)
  return <span className="part-switch"><Segments<T> label={label ?? row.name ?? ''} value={shown} options={options} settingKey={row.settingKey} onChange={save} />{failed && notSaved}</span>
}

/** The lesser choices of a listed thing, behind one "..." at the end of its row. */
export function RowMenu({ label, children }: { label: string; children: (close: () => void) => ReactNode }) {
  return <CardMenu label={label} icon={<MoreHorizontal size={16} aria-hidden="true" />} className="icon-button settings-row-menu">{children}</CardMenu>
}
