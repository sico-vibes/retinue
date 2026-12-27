// C10: the chat's scroll behavior. A reply should not yank the view down while
// the person is reading further up; a small pill offers to scroll down instead.
// Pure metric helpers so the rule can be tested against a stub element.

/** How far from the bottom still counts as "at the bottom". */
export const CHAT_STICK_THRESHOLD = 48

export type ScrollSource = Pick<HTMLElement, 'scrollTop' | 'scrollHeight' | 'clientHeight'>

export const gapBelow = (node: ScrollSource) => node.scrollHeight - node.scrollTop - node.clientHeight

/**
 * Whether a growing conversation keeps showing its newest line. Any scroll up stops it: it used to take 72 pixels in
 * the main window, so a small one during a reply was pulled straight back down (23 December 2026). Scrolling down to
 * near the end starts it again.
 *
 * `gliding` is the moment after a send, while the view moves down to the new message by itself. Only a step up counts
 * then, because that can only be the reader's: it was ignored, and pulled back down (25 December 2026).
 */
export function followsBottom(following: boolean, previousTop: number, node: ScrollSource, gliding = false): boolean {
  const gap = gapBelow(node)
  if (gap <= 1) return true
  if (gliding && node.scrollTop >= previousTop - 1) return following
  if (node.scrollTop < previousTop - 1 || gap > CHAT_STICK_THRESHOLD) return false
  return node.scrollTop > previousTop + 1 || following
}

/**
 * The chat window: how many of `total` messages are shown (`shown`), whether
 * the "Load earlier" button is needed (`canLoad`), and the count after one more
 * press (`next`, eight more, never past the total).
 */
export function earlierWindow(current: number, total: number, step = 8): { shown: number; canLoad: boolean; next: number } {
  const shown = Math.min(total, Math.max(0, current))
  return { shown, canLoad: shown < total, next: Math.min(total, shown + step) }
}
