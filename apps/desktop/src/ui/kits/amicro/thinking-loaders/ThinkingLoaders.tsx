'use client'
import { cx } from '../../designme/lib/cx'
import { THINKING_LOADER_IDS, type ThinkingLoaderId } from './ids'
import './thinking-loaders.css'

/** How many pieces each mark draws. One-piece marks are a ring (sweep, breathe). */
const PIECES: Record<ThinkingLoaderId, number> = { pulse: 3, wave: 5, bounce: 3, bars: 5, lines: 3, ring: 8, grid: 9, sweep: 1, breathe: 1, pulsate: 3 }

/**
 * One small mark for what a turn is doing. Decorative: the status line beside it carries the
 * words, so the mark is hidden from assistive technology. `currentColor` follows the pill's ink.
 */
export function ThinkingLoader({ id = 'pulse', className }: { readonly id?: ThinkingLoaderId; readonly className?: string }) {
  return <span data-loader={id} className={cx('dm-tl', `dm-tl-${id}`, className)} aria-hidden="true">
    <span className="dm-tl-art">{Array.from({ length: PIECES[id] }, (_, index) => <i key={index} />)}</span>
  </span>
}

export { THINKING_LOADER_IDS, type ThinkingLoaderId }
