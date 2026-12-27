import { useEffect, useId, useRef, useState } from 'react'
import { ArrowUpRight } from 'lucide-react'
import type { ContextCategory } from '../types'
import { quotaRows, quotaTone, resetIn } from './quotaModel'

export function ContextWindowIndicator({ used, size, contextModel, contextEstimated = false, model, isNewConversation = false, quota, onOpenUsage, categories }: {
  /** What fills the window, when the coding agent says. */
  categories?: readonly ContextCategory[] | null
  used?: number | null
  size?: number | null
  contextModel?: string | null
  contextEstimated?: boolean
  model?: string | null
  isNewConversation?: boolean
  /** This conversation's provider quota snapshot, when the daemon has one. */
  quota?: Record<string, unknown> | null
  onOpenUsage?: () => void
}) {
  const [hovered, setHovered] = useState(false)
  const [focused, setFocused] = useState(false)
  const [pinned, setPinned] = useState(false)
  const [dismissed, setDismissed] = useState(false)
  const rootRef = useRef<HTMLDivElement>(null)
  const buttonRef = useRef<HTMLButtonElement>(null)
  const hoverTimer = useRef<number | null>(null)
  const detailsId = useId()
  const open = pinned || hovered || (focused && !dismissed)
  const hasUsed = typeof used === 'number' && Number.isFinite(used) && used >= 0
  const hasSize = typeof size === 'number' && Number.isFinite(size) && size > 0
  const modelMismatch = !!contextModel && !!model && contextModel.toLowerCase() !== model.toLowerCase()
  const modelAttributionUnknown = !!model && (hasUsed || hasSize) && !contextModel
  const percentage = hasUsed && hasSize && !modelMismatch && !modelAttributionUnknown ? Math.round((used / size) * 100) : null
  const detail = modelMismatch
    ? `${hasUsed ? `${contextTokenCount(used)} tokens reported` : 'Context usage unavailable'} for ${contextModel}; current model is ${model}. Percentage withheld.`
    : modelAttributionUnknown
      ? `${hasUsed ? `${contextTokenCount(used)} tokens used` : 'Context usage unavailable'} · measurement model unknown; percentage withheld`
      : hasUsed && hasSize
    ? `${contextTokenCount(used)} of ${contextTokenCount(size)} tokens used, ${percentage}% full`
    : hasUsed
      ? `${contextTokenCount(used)} tokens used · window capacity unavailable`
      : hasSize
        ? `${isNewConversation ? 'New conversation · ' : ''}${contextTokenCount(size)} token capacity · used tokens unavailable`
        : 'Context usage unavailable'
  const label = percentage !== null
    ? `${contextEstimated ? 'Estimated context. ' : ''}${percentage}% of the context window used.${percentage >= 75 ? ' Consider starting a new conversation.' : ''}`
    : `Context window: ${contextEstimated ? 'Estimated context. ' : ''}${detail}`
  const percentDetail = modelMismatch ? 'Context measurement is for another model' : modelAttributionUnknown ? 'Context measurement model is unknown' : percentage === null ? 'Percentage unavailable' : `${percentage}% full`
  const compactDetail = modelMismatch
    ? `Measured for ${contextModel}; selected ${model}`
    : modelAttributionUnknown
      ? `${hasUsed ? `${contextCompactCount(used)} used` : 'Usage unknown'} · model not reported`
      : hasUsed && hasSize
    ? `${contextCompactCount(used)} / ${contextCompactCount(size)} tokens used`
    : hasUsed
      ? `${contextCompactCount(used)} tokens used · capacity unavailable`
      : hasSize
        ? `${contextCompactCount(size)} capacity · usage unavailable`
        : 'Context usage unavailable'
  const provider = quota ? quotaRows([quota])[0] ?? null : null
  const parts = percentage === null ? null : contextParts(categories, used!, size!)

  useEffect(() => {
    if (!open) return
    const onPointerDown = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) {
        setPinned(false)
        setHovered(false)
        setDismissed(true)
      }
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault()
        setPinned(false)
        setHovered(false)
        setDismissed(true)
      }
    }
    document.addEventListener('pointerdown', onPointerDown, true)
    document.addEventListener('keydown', onKeyDown, true)
    return () => {
      document.removeEventListener('pointerdown', onPointerDown, true)
      document.removeEventListener('keydown', onKeyDown, true)
    }
  }, [open])
  useEffect(() => () => { if (hoverTimer.current !== null) window.clearTimeout(hoverTimer.current) }, [])

  const ring = 2 * Math.PI * 7
  const clampedPercent = percentage === null ? null : Math.max(0, Math.min(100, percentage))
  const highUsage = clampedPercent !== null && clampedPercent >= 75
  const tone = clampedPercent === null ? 'unknown' : highUsage ? 'warning' : 'normal'
  return <div ref={rootRef} className="context-window-wrap" data-tour={highUsage ? "context-ring-high" : undefined} onMouseEnter={() => { if (hoverTimer.current !== null) window.clearTimeout(hoverTimer.current); hoverTimer.current = null; setHovered(true); setDismissed(false) }} onMouseLeave={() => { if (hoverTimer.current !== null) window.clearTimeout(hoverTimer.current); hoverTimer.current = window.setTimeout(() => { hoverTimer.current = null; setHovered(false) }, 160) }}>
    <button ref={buttonRef} type="button" className={`context-window-indicator tone-${tone}`} aria-label={label} aria-expanded={open} aria-controls={open ? detailsId : undefined} onClick={() => { setDismissed(false); setPinned((value) => !value) }} onFocus={() => { setFocused(true); setDismissed(false) }} onBlur={(event) => { if (!rootRef.current?.contains(event.relatedTarget as Node | null)) { setFocused(false); setPinned(false); setDismissed(false) } }}>
      <svg viewBox="0 0 18 18" aria-hidden="true" className="context-window-ring">
        <circle className="context-window-ring-track" cx="9" cy="9" r="7" />
        {clampedPercent !== null && clampedPercent > 0 && <circle className="context-window-ring-value" cx="9" cy="9" r="7" strokeDasharray={`${Math.max(1.2, ring * clampedPercent / 100)} ${ring}`} />}
      </svg>
      <span className="sr-only">{detail}</span>
      {percentage !== null && <span className="sr-only" role="progressbar" aria-label="Context window used" aria-valuemin={0} aria-valuemax={100} aria-valuenow={clampedPercent!} aria-valuetext={percentDetail}>{percentDetail}</span>}
    </button>
    {open && <div id={detailsId} className="context-window-popover" role="status" aria-live="polite">
      <div className="context-popover-row"><strong>{contextEstimated ? 'Estimated context' : 'Context window'}</strong><span className="context-popover-value">{percentage !== null ? `${contextCompactCount(used!)} / ${contextCompactCount(size!)} (${percentage}%)` : compactDetail}</span></div>
      <span className="sr-only">{compactDetail}</span>
      {parts
        ? <>
          <i className="context-popover-bar context-parts-bar" aria-hidden="true">{parts.map((part) => <b key={part.name} data-part={part.slot} style={{ width: `${(part.tokens / size!) * 100}%` }} />)}</i>
          <ul className="context-parts" aria-label="What fills the window">{parts.map((part) => <li key={part.name}><i data-part={part.slot} aria-hidden="true" /><span>{part.name}</span><span>{contextCompactCount(part.tokens)}</span></li>)}</ul>
        </>
        : <i className={`context-popover-bar tone-${tone}`} aria-hidden="true"><b style={{ width: `${clampedPercent ?? 0}%` }} /></i>}
      {percentage === null ? <span className="context-popover-note">{percentDetail}</span> : <>{highUsage && <span className="context-popover-note">Consider starting a new conversation</span>}<span className="sr-only">{percentDetail}</span></>}
      {provider && provider.windows.length > 0 && <div className="context-popover-section">
        <span className="context-popover-section-title">Plan usage limits · {provider.name}{provider.stale && <em> · last reading</em>}</span>
        {provider.windows.slice(0, 3).map((window) => {
          const reset = resetIn(window.resetsAt)
          return <div className="context-popover-limit" key={window.key}>
            <div className="context-popover-row"><span>{window.label}</span><span className="context-popover-value">{reset && <small>Resets in {reset}</small>}{window.usedPercent}%</span></div>
            <i className={`context-popover-bar tone-${quotaTone(window.usedPercent)}`} aria-hidden="true"><b style={{ width: `${window.usedPercent}%` }} /></i>
          </div>
        })}
      </div>}
      {onOpenUsage && <button type="button" className="context-popover-link" onClick={() => { setPinned(false); setHovered(false); onOpenUsage() }}>See usage details<ArrowUpRight size={12} aria-hidden="true" /></button>}
    </div>}
  </div>
}

const PARTS_SHOWN = 5
export type ContextPart = { name: string; tokens: number; slot: string }
/**
 * The parts to draw, in the coding agent's own order so a part keeps its colour from one reading to the next: the
 * largest few, the small ones as "Other", then what is kept back for compaction. Null when there are none, or when they
 * do not add up to the use shown above them (a list from an older measurement).
 */
export function contextParts(categories: readonly ContextCategory[] | null | undefined, used: number, size: number): ContextPart[] | null {
  const taken = (categories ?? []).filter((part) => part.kind === 'used' && part.tokens > 0)
  const total = taken.reduce((sum, part) => sum + part.tokens, 0)
  if (!taken.length || Math.abs(total - used) > size * .02) return null
  const room = taken.length > PARTS_SHOWN ? PARTS_SHOWN - 1 : PARTS_SHOWN
  const large = new Set([...taken].sort((a, b) => b.tokens - a.tokens).slice(0, room))
  const parts: ContextPart[] = taken.filter((part) => large.has(part)).map((part, index) => ({ name: part.name, tokens: part.tokens, slot: String(index + 1) }))
  const rest = taken.filter((part) => !large.has(part)).reduce((sum, part) => sum + part.tokens, 0)
  if (rest) parts.push({ name: 'Other', tokens: rest, slot: 'other' })
  const kept = (categories ?? []).filter((part) => part.kind === 'buffer').reduce((sum, part) => sum + part.tokens, 0)
  if (kept) parts.push({ name: 'Kept for compaction', tokens: kept, slot: 'buffer' })
  return parts
}

function contextTokenCount(value: number) {
  return Math.round(value).toLocaleString()
}

function contextCompactCount(value: number) {
  if (value >= 1_000_000) return `${Number((value / 1_000_000).toFixed(value % 1_000_000 === 0 ? 0 : 1))}M`
  if (value >= 1_000) return `${Number((value / 1_000).toFixed(value >= 10_000 ? 0 : 1))}k`
  return Math.round(value).toString()
}
