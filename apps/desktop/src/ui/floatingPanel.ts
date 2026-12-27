// The details panel floats over the conversation in a narrow window (shell.css). While it floats it behaves like a
// popover: Esc or a click outside closes it and the keyboard goes back to its button. Beside the conversation it stays.
import { useEffect, useRef, type RefObject } from 'react'

/** Layers the panel itself opens (menus, dialogs, hints): a click there is not a click outside. */
const LAYERS = '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"], [role="tooltip"], .sheet-backdrop, .menu-surface, .coach'
const floats = (panel: Element | null): panel is HTMLElement => panel instanceof HTMLElement && getComputedStyle(panel).position === 'fixed'

export function useFloatingPanel(open: boolean, selector: string, toggle: RefObject<HTMLElement | null>, onClose: () => void) {
  const close = useRef(onClose)
  close.current = onClose
  useEffect(() => {
    if (!open) return
    const panel = () => document.querySelector(selector)
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented || !floats(panel())) return
      // An open dialog or menu takes its own Esc first.
      if (document.querySelector('[aria-modal="true"], [role="menu"]')) return
      event.preventDefault()
      close.current()
      toggle.current?.focus()
    }
    const onPointer = (event: PointerEvent) => {
      const target = event.target as Element | null
      const box = panel()
      if (event.button !== 0 || !target?.closest || !floats(box) || box.contains(target) || toggle.current?.contains(target) || target.closest(LAYERS)) return
      close.current()
      // A click on something that takes the keyboard keeps it there; a click on nothing gives it back to the button.
      window.setTimeout(() => { if (!document.activeElement || document.activeElement === document.body || document.activeElement.closest(selector)) toggle.current?.focus() }, 0)
    }
    document.addEventListener('keydown', onKey)
    document.addEventListener('pointerdown', onPointer)
    return () => { document.removeEventListener('keydown', onKey); document.removeEventListener('pointerdown', onPointer) }
  }, [open, selector, toggle])
}
