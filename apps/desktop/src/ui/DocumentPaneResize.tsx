// A drag handle on the left edge of the document panel. The width is clamped so both the chat and the document stay
// usable, persisted in this window's storage, and applied via `--doc-user-w` on `.app-shell`. Double click or Home resets.
import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react'

export const DOC_PANE_STORAGE_KEY = 'retinue.document.width'
export const DOC_PANE_MIN = 360
export const DOC_PANE_MAX = 1200
export const DOC_CHAT_MIN = 320
export const DOC_KEYBOARD_STEP = 24

function clamp(value: number, max = DOC_PANE_MAX): number {
  const ceiling = Math.max(DOC_PANE_MIN, max)
  return Math.round(Math.min(ceiling, Math.max(DOC_PANE_MIN, value)))
}

function stored(): number | null {
  try {
    const value = Number(window.localStorage.getItem(DOC_PANE_STORAGE_KEY))
    return Number.isFinite(value) && value > 0 ? clamp(value) : null
  } catch {
    return null
  }
}

function keep(width: number | null) {
  try {
    if (width === null) window.localStorage.removeItem(DOC_PANE_STORAGE_KEY)
    else window.localStorage.setItem(DOC_PANE_STORAGE_KEY, String(width))
  } catch {
    /* lasts until the window closes */
  }
}

function apply(target: HTMLElement, width: number | null) {
  if (width === null) target.style.removeProperty('--doc-user-w')
  else target.style.setProperty('--doc-user-w', `${width}px`)
}

export function DocumentPaneResize({ expanded, measuredWidth }: { expanded: boolean; measuredWidth?: number | null }) {
  const [width, setWidth] = useState<number | null>(stored)
  const [maxWidth, setMaxWidth] = useState(DOC_PANE_MAX)
  const [dragging, setDragging] = useState(false)
  const drag = useRef<{ x: number; width: number; max: number; latest: number; moved: boolean } | null>(null)
  const ref = useRef<HTMLDivElement>(null)

  const target = () => ref.current?.closest<HTMLElement>('.app-shell') ?? document.documentElement

  const currentTrackWidth = () => {
    const pane = ref.current?.closest<HTMLElement>('.document-pane') ?? ref.current?.parentElement
    const rectW = pane?.getBoundingClientRect().width ?? 0
    if (rectW <= 0) return width ?? DOC_PANE_MIN
    const marginLeft = pane ? parseFloat(window.getComputedStyle(pane).marginLeft) || 0 : 0
    return Math.round(rectW + marginLeft)
  }

  const maxForShell = () => {
    const shell = ref.current?.closest<HTMLElement>('.app-shell')
    const chat = shell?.querySelector<HTMLElement>('.conversation-pane')
    const pane = ref.current?.closest<HTMLElement>('.document-pane') ?? ref.current?.parentElement
    if (chat && pane) {
      const chatW = chat.getBoundingClientRect().width
      const paneW = pane.getBoundingClientRect().width
      if (chatW > 0 && paneW > 0) {
        const chatMargin = parseFloat(window.getComputedStyle(chat).marginLeft) || 0
        const paneMargin = parseFloat(window.getComputedStyle(pane).marginLeft) || 0
        const available = Math.floor(paneW + paneMargin + chatW + chatMargin - DOC_CHAT_MIN)
        return Math.min(DOC_PANE_MAX, Math.max(DOC_PANE_MIN, available))
      }
    }
    return DOC_PANE_MAX
  }

  useEffect(() => {
    if (expanded) return
    const host = target()
    apply(host, width)
    return () => apply(host, null)
  }, [width, expanded])

  useEffect(() => {
    if (expanded) return
    const syncMax = () => setMaxWidth(maxForShell())
    syncMax()
    window.addEventListener('resize', syncMax)
    return () => window.removeEventListener('resize', syncMax)
  }, [expanded, measuredWidth])

  if (expanded) return null

  const set = (next: number | null, persist: boolean) => {
    setWidth(next)
    apply(target(), next)
    if (persist) keep(next)
  }

  const down = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return
    event.currentTarget.setPointerCapture?.(event.pointerId)
    const max = maxForShell()
    const start = clamp(currentTrackWidth(), max)
    setMaxWidth(max)
    drag.current = { x: event.clientX, width: start, max, latest: start, moved: false }
    setDragging(true)
  }

  const move = (event: PointerEvent<HTMLDivElement>) => {
    if (!drag.current) return
    if (event.clientX === drag.current.x && !drag.current.moved) return
    const next = clamp(drag.current.width + (drag.current.x - event.clientX), drag.current.max)
    drag.current.moved = true
    drag.current.latest = next
    set(next, false)
  }

  const up = (event: PointerEvent<HTMLDivElement>) => {
    if (!drag.current) return
    const { latest, moved } = drag.current
    drag.current = null
    setDragging(false)
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId)
    if (moved) keep(latest)
  }

  const key = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Home') {
      event.preventDefault()
      set(null, true)
      return
    }
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return
    event.preventDefault()
    const max = maxForShell()
    setMaxWidth(max)
    const base = width ?? clamp(currentTrackWidth(), max)
    const step = event.shiftKey ? 64 : DOC_KEYBOARD_STEP
    const delta = event.key === 'ArrowLeft' ? step : -step
    set(clamp(base + delta, max), true)
  }

  const valueNow = width ?? (measuredWidth && measuredWidth > 0 ? measuredWidth : undefined)

  return <div ref={ref} className={`document-resize${dragging ? ' dragging' : ''}`} role="separator" aria-orientation="vertical" aria-label="Resize the document panel" aria-valuemin={DOC_PANE_MIN} aria-valuemax={maxWidth} aria-valuenow={valueNow} tabIndex={0} title="Drag to resize. Double click to reset."
    onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up} onDoubleClick={() => set(null, true)} onKeyDown={key} />
}
