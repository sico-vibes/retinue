import { useId, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { CircleHelp, FlaskConical } from 'lucide-react'
import { useTooltip } from './useTooltip'
import { useLookStyle } from './lookStyle'
import './tooltipPortal.css'

/** The small "Experiment" badge (12 December 2026). One component, so every
 * experimental surface — a theme pack, the Telemetry tab — looks the same. */
export function ExperimentalTag() {
  return <span className="theme-pack-tag"><FlaskConical size={11} aria-hidden="true" />Experiment</span>
}

/** A titled group of rows in a rounded card. Shared by Settings pages. */
export function SettingsGroup({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
  return <section className="settings-group">
    <div className="settings-group-head"><h3>{title}</h3>{action}</div>
    <div className="settings-card">{children}</div>
  </section>
}

/** A "?" that explains something on hover or keyboard focus. Explanations live
 * here rather than as a line of small print under every title.
 *
 * The bubble renders in a portal on document.body and is clamped to the
 * viewport, so the Settings sheet's overflow can no longer clip it.
 */
export function HelpTip({ text, id, align = 'center', placement = 'top', bubbleClassName = '' }: { text: ReactNode; id?: string; align?: 'center' | 'start' | 'end'; placement?: 'top' | 'bottom'; bubbleClassName?: string }) {
  const fallbackId = useId()
  const bubbleId = id ?? fallbackId
  const { anchor, bubble, point, open, bind } = useTooltip<HTMLSpanElement>(placement, [text])
  return <span ref={anchor} className={`help-tip align-${align} place-${placement}`} {...bind}>
    <button type="button" className="help-tip-trigger" aria-label="What does this do?" aria-describedby={bubbleId}><CircleHelp size={14} aria-hidden="true" /></button>
    {createPortal(<span ref={bubble} className={`help-tip-bubble tip-portal ${bubbleClassName}`.trim()} role="tooltip" id={bubbleId} data-open={open ? 'true' : 'false'} style={point}>{text}</span>, document.body)}
  </span>
}

/**
 * The title side of a row: the label, then a "?" for its explanation.
 * `detail` is for live values (a version, a folder, a status) that stay visible.
 */
export function RowCopy({ label, hint, hintId, detail, tipAlign = 'center' }: { label: ReactNode; hint?: ReactNode; hintId?: string; detail?: ReactNode; tipAlign?: 'center' | 'start' | 'end' }) {
  // 22 November 2026 (Zephium-style Haze): Haze states a row's explanation under its name; other looks keep the "?".
  const inline = useLookStyle() === 'haze'
  return <span className="settings-row-copy">
    <span className="settings-row-title"><strong>{label}</strong>{hint && !inline && <HelpTip text={hint} id={hintId} align={tipAlign} />}</span>
    {hint && inline && <small className="settings-row-desc" id={hintId}>{hint}</small>}
    {detail && <small>{detail}</small>}
  </span>
}

export function SettingsRow({ label, hint, detail, children, stacked = false }: { label: ReactNode; hint?: ReactNode; detail?: ReactNode; children?: ReactNode; stacked?: boolean }) {
  return <div className={stacked ? 'settings-row stacked' : 'settings-row'}>
    <RowCopy label={label} hint={hint} detail={detail} />
    {children && <span className="settings-row-control">{children}</span>}
  </div>
}
