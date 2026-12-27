// The strip under the header after a turn changed files: what changed, by how
// much, and an Undo for each file (the daemon reverses that turn's saved diff).
// It stands in for the review card under the reply, so it shows only once that
// card has scrolled away. `ContextTip` says when the context is nearly full.
import { useEffect, useRef, useState } from 'react'
import { ChevronDown, ChevronUp, FileText, X } from 'lucide-react'
import type { JsonRecord, Session } from '../types'
import { newestFirst, reviewFiles, type ReviewFile } from './ChangeReview'
import './changeBanner.css'

const LIVE = ['working', 'starting', 'running', 'cancelling', 'waiting_permission']
/** Above this share of the context window the banner suggests a fresh conversation. */
export const CONTEXT_TIP_PERCENT = 80

/** Every edit the most recent finished turn made, oldest first (none while a turn is running). */
export function lastTurnEdits(session: Session | null): JsonRecord[] {
  if (!session || LIVE.includes(String(session.state ?? ''))) return []
  const files = (session.files ?? []).filter((file) => typeof file.turnId === 'string' && (file.detail as JsonRecord | undefined)?.reverted !== true)
  if (!files.length) return []
  const turns = session.turns ?? []
  const order = (turnId: string) => { const index = turns.findIndex((turn) => turn.id === turnId); return index < 0 ? -1 : index }
  const lastTurn = files.reduce((best, file) => order(String(file.turnId)) >= order(best) ? String(file.turnId) : best, String(files[0].turnId))
  const turn = turns.find((item) => item.id === lastTurn)
  if (turn && LIVE.includes(String(turn.state ?? ''))) return []
  return files.filter((item) => item.turnId === lastTurn)
}

/** One record per path: its latest edit in the last finished turn. */
export function lastTurnChanges(session: Session | null): JsonRecord[] {
  const byPath = new Map<string, JsonRecord>()
  for (const file of lastTurnEdits(session)) byPath.set(String(file.path ?? (file.detail as JsonRecord | undefined)?.path ?? file.id), file)
  return [...byPath.values()]
}

/** The review card under the reply says the same thing, so the strip waits until that card has left the view. */
function useReviewCardInView(root: HTMLElement | null, key: string): boolean {
  const [inView, setInView] = useState(true)
  const seen = useRef(key)
  useEffect(() => {
    if (seen.current !== key) seen.current = key
    const frame = root?.closest('.conversation-pane')
    const list = frame?.querySelector('.message-list')
    if (!list || typeof IntersectionObserver === 'undefined') { setInView(false); return }
    let card: Element | null = null
    const watch = new IntersectionObserver((entries) => setInView(entries.at(-1)?.isIntersecting === true), { root: list })
    const find = () => {
      const cards = list.querySelectorAll('.change-review')
      const next = cards.length ? cards[cards.length - 1]! : null
      if (next === card) return
      if (card) watch.unobserve(card)
      card = next
      if (card) watch.observe(card); else setInView(false)
    }
    find()
    const rows = new MutationObserver(find)
    rows.observe(list, { childList: true, subtree: true })
    return () => { watch.disconnect(); rows.disconnect() }
  }, [root, key])
  return inView
}

export function ChangeBanner({ session, dismissed, onDiff, onUndo, onDismiss }: {
  session: Session | null
  dismissed: readonly string[]
  onDiff: (path: string, diff: string) => void
  /** Asks before reversing these edits, newest first. */
  onUndo: (edits: JsonRecord[], label: string) => void
  onDismiss: (ids: string[]) => void
}) {
  const [open, setOpen] = useState(false)
  const [root, setRoot] = useState<HTMLElement | null>(null)
  // One row per file with its edits summed, the same grouping as the review card under the reply (29 November 2026).
  const edits = lastTurnEdits(session)
  const files = reviewFiles(edits, dismissed, session?.projectPath)
  const cardInView = useReviewCardInView(root, `${session?.id}:${files.map((file) => file.path).join()}`)
  if (!files.length) return null
  const totals = files.reduce<{ added: number; removed: number }>((sum, file) => ({ added: sum.added + file.added, removed: sum.removed + file.removed }), { added: 0, removed: 0 })
  const first = files[0]
  const row = (file: ReviewFile) => {
    const diff = file.edits.map((item) => { const detail = item.detail as JsonRecord | undefined; return typeof detail?.diff === 'string' ? detail.diff : typeof item.diff === 'string' ? item.diff : '' }).filter(Boolean).join('\n')
    return <li key={file.path} className="change-banner-file">
      <button type="button" className="change-banner-name" title={diff ? `View the diff for ${file.path}` : file.path} disabled={!diff} onClick={() => onDiff(file.path, diff)}><FileText size={13} aria-hidden="true" />{file.name}</button>
      <button type="button" className="change-banner-undo" onClick={() => onUndo(newestFirst(file.edits, edits), file.display)} disabled={file.clipped} title={file.clipped ? 'This diff was too large to keep, so it cannot be undone here.' : `Undo this change to ${file.name}`}>Undo</button>
      <span className="change-banner-counts"><em>+{file.added}</em> <i>−{file.removed}</i></span>
    </li>
  }
  return <section ref={setRoot} className="change-strip" aria-label="Latest changes" hidden={cardInView}>
    {!cardInView && <div className="change-banner-main">
      {files.length === 1
        ? <ul className="change-banner-list single">{row(first)}</ul>
        : <div className="change-banner-summary">
          <button type="button" className="change-banner-toggle" aria-expanded={open} onClick={() => setOpen((value) => !value)}><FileText size={13} aria-hidden="true" />{files.length} files changed{open ? <ChevronUp size={13} aria-hidden="true" /> : <ChevronDown size={13} aria-hidden="true" />}</button>
          <span className="change-banner-counts"><em>+{totals.added}</em> <i>−{totals.removed}</i></span>
        </div>}
      <button type="button" className="change-banner-close" aria-label="Hide these changes" title="Hide" onClick={() => onDismiss(files.flatMap((file) => file.edits.map((item) => String(item.id))))}><X size={13} /></button>
    </div>}
    {!cardInView && files.length > 1 && open && <ul className="change-banner-list">{files.map(row)}</ul>}
  </section>
}

/** One quiet line when the open conversation's context is nearly full. */
export function ContextTip({ session, onNewConversation }: { session: Session | null; onNewConversation?: () => void }) {
  const used = typeof session?.contextUsed === 'number' ? session.contextUsed : 0
  const size = typeof session?.contextSize === 'number' ? session.contextSize : 0
  const percent = size > 0 ? Math.round((used / size) * 100) : 0
  const contextTip = percent >= CONTEXT_TIP_PERCENT && !LIVE.includes(String(session?.state ?? ''))
  if (!contextTip) return null
  return <p className="change-banner-tip">This conversation's context is {percent}% full. A new conversation keeps replies fast and lighter on your usage.{onNewConversation && <> <button type="button" className="change-banner-link" onClick={onNewConversation}>New conversation</button></>}</p>
}
