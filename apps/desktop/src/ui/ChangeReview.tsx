// What a turn changed, under its reply (owner, 29 November 2026, after Codex, Claude Code, T3 Code and Synara; see
// docs/research/change-review-2026-11-29.md): one row per file, never per edit, with the counts summed, one total in the
// header, and the bulk actions there. A file's own Keep and Undo stay quiet until the row is hovered or focused.
import { useState } from 'react'
import { ArrowUpRight, FileDiff } from 'lucide-react'
import type { JsonRecord } from '../types'
import { parseUnifiedDiff } from './diffParser'
import { projectRelative } from './fileReference'
import './changeReview.css'
import { FileTypeIcon } from './FileTypeIcon'

/** Rows shown before "Show all". */
export const REVIEW_ROWS = 8

export type ReviewFile = {
  path: string
  /** Relative to the conversation's folder when it is inside it, with forward slashes. */
  display: string
  name: string
  folder: string
  /** This file's edits, oldest first. */
  edits: JsonRecord[]
  added: number
  removed: number
  /** A diff was too large to keep, so this file can't be undone here. */
  clipped: boolean
  /** A missing diff: nothing to show. */
  missing: boolean
  change: 'A' | 'M' | 'D'
}

const detailOf = (file: JsonRecord) => file.detail as JsonRecord | undefined
const diffOf = (file: JsonRecord) => { const detail = detailOf(file); return typeof detail?.diff === 'string' ? detail.diff : '' }
const pathOf = (file: JsonRecord) => String(file.path ?? detailOf(file)?.path ?? '')
const changeOf = (file: JsonRecord) => String(detailOf(file)?.change ?? file.change ?? '')

/** Groups a turn's edits by file, in path order. Reverted and kept edits are left out. */
export function reviewFiles(files: readonly JsonRecord[], dismissed: readonly string[], folder?: string): ReviewFile[] {
  const byPath = new Map<string, ReviewFile>()
  for (const file of files) {
    if (dismissed.includes(String(file.id)) || detailOf(file)?.reverted === true) continue
    const path = pathOf(file)
    const diff = diffOf(file)
    const counts = diff ? parseUnifiedDiff(diff) : { additions: 0, deletions: 0 }
    let row = byPath.get(path)
    if (!row) {
      const display = projectRelative(path, folder) ?? path.replace(/\\/g, '/')
      const at = display.lastIndexOf('/')
      row = { path, display, name: at >= 0 ? display.slice(at + 1) : display, folder: at > 0 ? display.slice(0, at) : '', edits: [], added: 0, removed: 0, clipped: false, missing: false, change: 'M' }
      byPath.set(path, row)
    }
    row.edits.push(file)
    row.added += counts.additions
    row.removed += counts.deletions
    if (detailOf(file)?.diffClipped === true) row.clipped = true
    if (!diff) row.missing = true
  }
  for (const row of byPath.values()) {
    const first = changeOf(row.edits[0])
    const last = changeOf(row.edits[row.edits.length - 1])
    row.change = /^del/i.test(last) ? 'D' : /^(add|create|new)/i.test(first) ? 'A' : 'M'
  }
  return [...byPath.values()].sort((a, b) => a.display.localeCompare(b.display, undefined, { sensitivity: 'base' }))
}

const CHANGE_WORD = { A: 'Added', M: 'Modified', D: 'Deleted' } as const

/** Newest edit first, so each reverse applies to the text the next one left. `files` is the conversation's own order, which breaks ties. */
export function newestFirst(edits: readonly JsonRecord[], files: readonly JsonRecord[]): JsonRecord[] {
  const time = (file: JsonRecord) => { const at = Date.parse(String(file.createdAt ?? '')); return Number.isFinite(at) ? at : 0 }
  return [...edits].sort((a, b) => time(b) - time(a) || files.indexOf(b) - files.indexOf(a))
}

/** Five cells split by the share of added and removed lines (owner, 13 December 2026, after chatcn). */
export function sizeCells(added: number, removed: number): Array<'add' | 'del'> {
  const total = added + removed
  if (total <= 0) return []
  const plus = Math.min(5, Math.max(added > 0 ? 1 : 0, Math.round((5 * added) / total)))
  const adds = removed > 0 ? Math.min(plus, 4) : plus
  return Array.from({ length: 5 }, (_, index) => index < adds ? 'add' : 'del')
}

function SizeCells({ added, removed }: { added: number; removed: number }) {
  const cells = sizeCells(added, removed)
  return cells.length ? <span className="review-cells" aria-hidden="true">{cells.map((cell, index) => <i key={index} className={cell} />)}</span> : null
}

function Counts({ added, removed }: { added: number; removed: number }) {
  return <span className="review-counts" aria-label={`${added} added, ${removed} removed`}><span className="add">+{added}</span><span className="del">−{removed}</span></span>
}

export function ChangeReview({ files, folder, dismissed, onKeep, onRevert, onDiff, onReview }: {
  files: JsonRecord[]
  folder?: string
  dismissed: string[]
  /** Hides these edits from the card; the files stay as they are. */
  onKeep: (ids: string[]) => void
  /** Asks before reversing these edits, newest first. */
  onRevert: (edits: JsonRecord[], label: string) => void
  onDiff: (path: string, content: string) => void
  /** Opens the Changes screen on this turn. */
  onReview?: () => void
}) {
  const [all, setAll] = useState(false)
  const rows = reviewFiles(files, dismissed, folder)
  if (!rows.length) return null
  const added = rows.reduce((sum, row) => sum + row.added, 0)
  const removed = rows.reduce((sum, row) => sum + row.removed, 0)
  const shown = all ? rows : rows.slice(0, REVIEW_ROWS)
  const anyClipped = rows.some((row) => row.clipped)
  const title = `Changed ${rows.length} ${rows.length === 1 ? 'file' : 'files'}`
  return <section className="change-review" aria-label="Review changes">
    <header className="change-review-head">
      <FileDiff size={14} aria-hidden="true" />
      <strong>{title}</strong>
      <Counts added={added} removed={removed} />
      <span className="change-review-actions">
        {onReview && <button type="button" className="change-review-button" onClick={onReview}>Review<ArrowUpRight size={12} aria-hidden="true" /></button>}
        <button type="button" className="change-review-button" onClick={() => onKeep(rows.flatMap((row) => row.edits.map((edit) => String(edit.id))))}>Keep all</button>
        <button type="button" className="change-review-button" disabled={anyClipped} title={anyClipped ? 'A diff here was too large to keep, so the turn cannot be undone here.' : undefined} onClick={() => onRevert(newestFirst(rows.flatMap((row) => row.edits), files), rows.length === 1 ? rows[0].display : `all ${rows.length} files`)}>Undo all</button>
      </span>
    </header>
    <ul>{shown.map((row) => <li key={row.path} data-change={row.change}>
      <button type="button" className="review-path" title={row.path} aria-label={`${CHANGE_WORD[row.change]} ${row.path}${row.edits.length > 1 ? `, ${row.edits.length} edits` : ''}`} disabled={row.missing} onClick={() => onDiff(row.path, row.edits.map(diffOf).join('\n'))}>
        <i className={`review-change change-${row.change}`} aria-hidden="true">{row.change}</i>
        <FileTypeIcon path={row.path} />
        <span className="review-name"><bdi dir="ltr">{row.name}</bdi></span>
        {row.folder && <span className="review-folder"><bdi dir="ltr">{row.folder}</bdi></span>}
      </button>
      {row.missing ? <span className="review-counts" aria-label="Diff unavailable">—</span> : <><Counts added={row.added} removed={row.removed} /><SizeCells added={row.added} removed={row.removed} /></>}
      <span className="review-row-actions">
        <button type="button" className="change-review-button" aria-label={`Keep ${row.display}`} onClick={() => onKeep(row.edits.map((edit) => String(edit.id)))}>Keep</button>
        <button type="button" className="change-review-button" aria-label={`Undo ${row.display}`} disabled={row.clipped} title={row.clipped ? 'This diff was too large to keep, so it cannot be undone here.' : undefined} onClick={() => onRevert(newestFirst(row.edits, files), row.display)}>Undo</button>
      </span>
    </li>)}</ul>
    {rows.length > REVIEW_ROWS && <button type="button" className="change-review-more" aria-expanded={all} onClick={() => setAll((value) => !value)}>{all ? 'Show fewer' : `Show all ${rows.length}`}</button>}
  </section>
}
