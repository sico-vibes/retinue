// The menu a card keeps its lesser choices in (22 December 2026): the "more ways to allow" beside Allow once, and the "..." on
// a failure. It opens toward the side with room, grows from its button, and stays still when the keyboard opened it.
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import './cardMenu.css'

type Place = { side: 'top' | 'bottom'; room: number }

/** Where the menu fits: inside the scrolling pane it sits in, or the window. `below` keeps off what is above the button:
 *  a pane that scrolls moves to show the menu instead. In a frame that cannot scroll, a menu nobody can reach is worse. */
function placeFor(button: HTMLElement, height: number, below: boolean): Place {
  const box = button.getBoundingClientRect()
  let top = 0, bottom = window.innerHeight, scrolls = false
  for (let node = button.parentElement; node; node = node.parentElement) {
    const overflow = getComputedStyle(node).overflowY
    if (!/auto|scroll|hidden|clip/.test(overflow)) continue
    if (/auto|scroll/.test(overflow)) scrolls = true
    const frame = node.getBoundingClientRect()
    if (frame.height) { top = Math.max(top, frame.top); bottom = Math.min(bottom, frame.bottom) }
  }
  if (below && scrolls) return { side: 'bottom', room: (bottom - top) * .6 }
  const over = box.top - top - 12, under = bottom - box.bottom - 12
  return under >= height || under >= over ? { side: 'bottom', room: under } : { side: 'top', room: over }
}

export function CardMenu({ label, icon, className = '', title, disabled, below = false, children }: {
  /** What the button and the menu are called. */
  label: string
  icon: ReactNode
  className?: string
  title?: string
  disabled?: boolean
  /** Open downward wherever the pane can scroll: what stands above the button must stay readable while the menu is open. */
  below?: boolean
  /** The items: buttons with `role="menuitem"`. `close` puts the keyboard back on the button. */
  children: (close: () => void) => ReactNode
}) {
  const root = useRef<HTMLSpanElement>(null)
  const button = useRef<HTMLButtonElement>(null)
  const menu = useRef<HTMLDivElement>(null)
  const [open, setOpen] = useState<false | 'pointer' | 'keyboard'>(false)
  const [place, setPlace] = useState<Place>({ side: 'bottom', room: 0 })
  const items = () => [...(menu.current?.querySelectorAll<HTMLElement>('[role^="menuitem"]:not(:disabled)') ?? [])]
  const close = (refocus = true) => { setOpen(false); if (refocus) button.current?.focus({ preventScroll: true }) }
  useLayoutEffect(() => {
    if (!open || !button.current || !menu.current) return
    setPlace(placeFor(button.current, menu.current.scrollHeight, below))
    items()[0]?.focus({ preventScroll: true, focusVisible: open === 'keyboard' } as FocusOptions)
  }, [open, below])
  useEffect(() => { if (open && below) menu.current?.scrollIntoView?.({ block: 'nearest' }) }, [open, below, place])
  useEffect(() => {
    if (!open) return
    const outside = (event: Event) => { if (!root.current?.contains(event.target as Node)) setOpen(false) }
    document.addEventListener('pointerdown', outside, true)
    return () => document.removeEventListener('pointerdown', outside, true)
  }, [open])
  const onKeyDown = (event: KeyboardEvent) => {
    if (!open) {
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp') { event.preventDefault(); event.stopPropagation(); setOpen('keyboard') }
      return
    }
    // Escape closes the menu and nothing else: on an approval the same key denies.
    if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); event.nativeEvent.stopImmediatePropagation(); close(); return }
    if (event.key === 'Tab') { setOpen(false); return }
    const list = items()
    const at = list.indexOf(document.activeElement as HTMLElement)
    const next = event.key === 'ArrowDown' ? list[(at + 1) % list.length] : event.key === 'ArrowUp' ? list[(at - 1 + list.length) % list.length] : event.key === 'Home' ? list[0] : event.key === 'End' ? list.at(-1) : undefined
    if (next) { event.preventDefault(); next.focus() }
    if (event.key !== 'Enter' && event.key !== ' ') event.stopPropagation()
  }
  return <span ref={root} className="card-menu" onKeyDown={onKeyDown}>
    <button ref={button} type="button" className={className} title={title} aria-label={label} aria-haspopup="menu" aria-expanded={!!open} disabled={disabled} onClick={(event) => setOpen(open ? false : event.detail === 0 ? 'keyboard' : 'pointer')}>{icon}</button>
    {open && <div ref={menu} className="menu-surface card-menu-list" role="menu" aria-label={label} data-side={place.side} data-still={open === 'keyboard' || undefined} style={place.room ? { maxHeight: Math.max(120, place.room) } : undefined}>{children(() => close())}</div>}
  </span>
}
