import { useEffect, useRef, type KeyboardEvent } from 'react'

/**
 * What Team, Tasks, Schedules and Usage do besides their shared `Page`: focus lands on the page when it opens, without a
 * ring, and Escape goes back to the conversation unless a field, menu or dialog is using the key.
 */
export function usePageFrame(onBack?: () => void) {
  const ref = useRef<HTMLDivElement>(null)
  useEffect(() => { ref.current?.focus({ preventScroll: true, focusVisible: false } as FocusOptions) }, [])
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== 'Escape' || event.defaultPrevented || !onBack) return
    if ((event.target as Element).closest('[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"], [aria-expanded="true"], input, textarea, select')) return
    event.preventDefault()
    onBack()
  }
  return { ref, tabIndex: -1, onKeyDown }
}
