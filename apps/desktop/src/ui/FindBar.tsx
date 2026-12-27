import { useEffect, useRef, useState } from 'react'
import { rpc } from '../tauri'
import type { MessageSearchResult } from './ExperimentalFeatures'
import { ChevronDown, ChevronUp, X } from './icons/lucideShim'
import './findBar.css'

/** Ctrl+F in the open conversation. The daemon searches the saved messages, so a match in a page that is not loaded yet is found too. */
export function FindBar({ sessionId, onGo, onClose }: { sessionId: string; onGo: (result: MessageSearchResult) => void; onClose: () => void }) {
  const input = useRef<HTMLInputElement>(null)
  const [query, setQuery] = useState('')
  const [found, setFound] = useState<{ query: string; results: MessageSearchResult[]; more: boolean } | null>(null)
  const [at, setAt] = useState(0)
  const [failed, setFailed] = useState(false)
  const text = query.trim()
  useEffect(() => {
    input.current?.focus()
    const again = (event: KeyboardEvent) => { if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'f') input.current?.select() }
    document.addEventListener('keydown', again)
    return () => document.removeEventListener('keydown', again)
  }, [])
  useEffect(() => {
    setFailed(false)
    if (!text) { setFound(null); return }
    let live = true
    const timer = window.setTimeout(() => {
      void rpc<{ results: MessageSearchResult[]; truncated?: boolean }>('search.messages', { query: text, sessionId }).then(({ results, truncated }) => {
        if (!live) return
        setFound({ query: text, results, more: truncated === true }); setAt(0)
        if (results[0]) onGo(results[0])
      }).catch(() => { if (live) setFailed(true) })
    }, 200)
    return () => { live = false; window.clearTimeout(timer) }
  }, [text, sessionId])
  const results = found && found.query === text ? found.results : []
  /** Newest first, so older is one step further down the list and one step up the conversation. */
  const step = (by: 1 | -1) => {
    if (!results.length) return
    const next = (at + by + results.length) % results.length
    setAt(next); onGo(results[next]!)
  }
  const count = failed ? 'Search did not work' : !text ? '' : !found || found.query !== text ? 'Searching…' : results.length ? `${at + 1} of ${results.length}${found.more ? '+' : ''}` : 'No matches'
  return <div className="find-bar" role="search" aria-label="Find in this conversation" onKeyDown={(event) => {
    if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); onClose() }
    if (event.key === 'Enter' && event.target === input.current && !event.nativeEvent.isComposing) { event.preventDefault(); step(event.shiftKey ? -1 : 1) }
  }}>
    <input ref={input} value={query} maxLength={200} placeholder="Find in this conversation" aria-label="Find in this conversation" onChange={(event) => setQuery(event.target.value)} />
    <span className="find-bar-count" role="status">{count}</span>
    <button type="button" aria-label="Older match" title="Older match (Enter)" disabled={results.length < 2} onClick={() => step(1)}><ChevronUp size={14} aria-hidden="true" /></button>
    <button type="button" aria-label="Newer match" title="Newer match (Shift+Enter)" disabled={results.length < 2} onClick={() => step(-1)}><ChevronDown size={14} aria-hidden="true" /></button>
    <button type="button" aria-label="Close find" title="Close (Esc)" onClick={onClose}><X size={14} aria-hidden="true" /></button>
  </div>
}
