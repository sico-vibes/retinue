'use client'
import { cx } from '../../designme/lib/cx'
import { THINKING_LOADER_IDS, THINKING_LOADER_PIECES, type ThinkingLoaderId } from './ids'
import './thinking-loaders.css'

/**
 * One small mark for what a turn is doing. Decorative: the status line beside it carries the
 * words, so the mark is hidden from assistive technology. `currentColor` follows the line's ink.
 */
export function ThinkingLoader({ id = 'diamond-grid', className }: { readonly id?: ThinkingLoaderId; readonly className?: string }) {
  return <span data-loader={id} className={cx('dm-tl', `dm-tl-${id}`, className)} aria-hidden="true">
    <span className="dm-tl-art">{Array.from({ length: THINKING_LOADER_PIECES[id] }, (_, index) => <i key={index} />)}</span>
  </span>
}

export { THINKING_LOADER_IDS, type ThinkingLoaderId }
