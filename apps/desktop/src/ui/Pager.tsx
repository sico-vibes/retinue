// A long list shown a page at a time (owner, 13 December 2026: telemetry and
// the failed requests "need pagination"). The page resets when the list shrinks
// below it, so a cleared queue never leaves the reader on an empty page.
import { useState } from 'react'
import { ChevronLeft, ChevronRight } from 'lucide-react'
import './pager.css'

export type Paged<T> = { rows: T[]; page: number; pages: number; start: number; total: number; setPage: (page: number) => void }

export function usePaged<T>(items: readonly T[], size: number): Paged<T> {
  const [page, setPage] = useState(0)
  const pages = Math.max(1, Math.ceil(items.length / size))
  const current = Math.min(page, pages - 1)
  const start = current * size
  return { rows: items.slice(start, start + size), page: current, pages, start, total: items.length, setPage }
}

/** Previous and next, with the range in view. Hidden when everything fits on one page. */
export function Pager<T>({ paged, label }: { paged: Paged<T>; label: string }) {
  const { page, pages, start, rows, total, setPage } = paged
  if (pages <= 1) return null
  return <nav className="pager" aria-label={label}>
    <span className="pager-range">{start + 1}–{start + rows.length} of {total}</span>
    <span className="pager-controls">
      <button type="button" className="pager-button" aria-label="Previous page" disabled={page === 0} onClick={() => setPage(page - 1)}><ChevronLeft size={15} aria-hidden="true" /></button>
      <span className="pager-page" aria-live="polite">Page {page + 1} of {pages}</span>
      <button type="button" className="pager-button" aria-label="Next page" disabled={page >= pages - 1} onClick={() => setPage(page + 1)}><ChevronRight size={15} aria-hidden="true" /></button>
    </span>
  </nav>
}
