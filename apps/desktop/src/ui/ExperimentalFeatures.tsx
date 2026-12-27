import { useEffect, useRef, useState, type ReactNode } from 'react'
import { Keys } from './Keys'
import { Search, X } from 'lucide-react'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentLook } from '../blob/look'
import type { Agent } from '../types'
import { rpc } from '../tauri'
import { agentColorHex } from './agentColor'
import { CommandKeys, CommandTabs, type CommandTabsProps } from './CommandSurface'
import { useDialogAccessibility } from './dialogFocus'
import { friendlyErrorText } from './errorCopy'
import { shortcutRows } from './experiments'
import type { SendShortcut, ShortcutBindings } from './shortcuts'
import { useEntityNoun } from './vocabulary'
import './experiments.css'

export type MessageSearchResult = { sessionId: string; blobId: string | null; title: string; role: string; messageId: string; createdAt: string; snippet: string; blob?: { id: string; name: string; color: string; look?: unknown; archived?: boolean } | null }
export function highlightMatch(text: string, query: string): ReactNode {
  if (!query.trim()) return text
  const index = text.toLowerCase().indexOf(query.trim().toLowerCase())
  if (index < 0) return text
  const end = index + query.trim().length
  return <>{text.slice(0, index)}<mark>{text.slice(index, end)}</mark>{text.slice(end)}</>
}
export function MessageSearch({ agents, currentSessionId = null, initialQuery = '', tabs, onChoose, onClose }: { agents: Agent[]; initialQuery?: string; tabs?: CommandTabsProps; currentSessionId?: string | null; onChoose: (result: MessageSearchResult) => void; onClose: () => void }) {
  const Noun = useEntityNoun({ capital: true })
  const { ref, close } = useDialogAccessibility(onClose)
  const [query, setQuery] = useState(initialQuery)
  const [results, setResults] = useState<MessageSearchResult[]>([])
  const [truncated, setTruncated] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [loading, setLoading] = useState(false)
  const [activeIndex, setActiveIndex] = useState(0)
  // Narrow to the open conversation (wave 2); the daemon checks the scope itself.
  const [here, setHere] = useState(false)
  const scopeId = here && currentSessionId ? currentSessionId : null
  useEffect(() => {
    let active = true
    setResults([]); setTruncated(false); setError(null); setActiveIndex(0); setLoading(!!query.trim())
    if (!query.trim()) return
    const timer = window.setTimeout(() => {
      void rpc<{ results: MessageSearchResult[]; truncated?: boolean }>('search.messages', { query: query.trim(), ...(scopeId ? { sessionId: scopeId } : {}) }).then((r) => { if (active) { setResults(r.results); setTruncated(r.truncated === true) } }).catch(() => { if (active) setError('Could not search conversations. Try again.') }).finally(() => { if (active) setLoading(false) })
    }, 150)
    return () => { active = false; window.clearTimeout(timer) }
  }, [query, scopeId])
  return <div className="sheet-backdrop quick-switcher-backdrop" onMouseDown={(e) => { if (e.target === e.currentTarget) close() }}><section className="quick-switcher command-surface" ref={ref} role="dialog" aria-modal="true" aria-label="Search messages">
    <label className="quick-switcher-search"><Search size={17} aria-hidden="true" /><input data-dialog-initial-focus aria-label="Search message text" aria-controls="message-search-results" aria-activedescendant={results.length ? `message-search-${activeIndex}` : undefined} value={query} maxLength={200} placeholder={scopeId ? 'Search this conversation' : 'Search all conversations'} onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => { if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && results.length) { e.preventDefault(); setActiveIndex((activeIndex + (e.key === 'ArrowDown' ? 1 : -1) + results.length) % results.length) } if (e.key === 'Enter' && results[activeIndex]) { e.preventDefault(); onChoose(results[activeIndex]); close() } }} /></label>
    <CommandTabs at="messages" query={query} tabs={tabs} />
    {currentSessionId && <div className="message-search-scope" role="radiogroup" aria-label="Where to search">
      <button type="button" role="radio" aria-checked={!here} className={!here ? 'active' : ''} onClick={() => setHere(false)}>All conversations</button>
      <button type="button" role="radio" aria-checked={here} className={here ? 'active' : ''} onClick={() => setHere(true)}>This conversation</button>
    </div>}
    <div id="message-search-results" className="quick-switcher-results" role="listbox" aria-label="Matching messages">{results.map((result, i) => {
      const agent = agents.find((a) => a.id === result.blobId) ?? result.blob
      return <button type="button" role="option" aria-selected={activeIndex === i} id={`message-search-${i}`} key={result.messageId} className={`menu-item quick-switcher-item message-search-result ${activeIndex === i ? 'active' : ''}`} onMouseMove={() => setActiveIndex(i)} onClick={() => { onChoose(result); close() }}>{agent && <BlobCanvas decorative color={agentColorHex(agent.color)} size={28} mood="idle" look={agentLook(agent)} label={agent.name} />}<span className="quick-switcher-copy"><strong>{agent?.name ?? Noun} · {result.title}</strong><small>{highlightMatch(result.snippet, query)}</small><time dateTime={result.createdAt}>{new Date(result.createdAt).toLocaleString()} · {result.role}</time></span></button>
    })}</div>{!results.length && <p className="quick-switcher-empty" role={error ? 'alert' : 'status'}>{error ?? (loading ? 'Searching…' : !query.trim() ? 'Search saved message text.' : `Nothing found for "${query.trim()}".`)}</p>}
    <CommandKeys>{results.length ? truncated ? `The ${results.length} newest matches. Add words to narrow it.` : `${results.length} ${results.length === 1 ? 'message' : 'messages'}` : null}</CommandKeys>
  </section></div>
}

const SHORTCUT_GROUPS = ['Go to', 'Write', 'Answer', 'Window'] as const
export function ShortcutSheet({ speechEnabled, bindings, sendShortcut, onClose }: { speechEnabled: boolean; bindings?: ShortcutBindings; sendShortcut?: SendShortcut; onClose: () => void }) {
  const { ref, close } = useDialogAccessibility(onClose)
  const rows = shortcutRows(speechEnabled, bindings, sendShortcut)
  return <div className="sheet-backdrop quick-switcher-backdrop" onMouseDown={(e) => { if (e.target === e.currentTarget) close() }}><section ref={ref} className="quick-switcher shortcut-sheet" role="dialog" aria-modal="true" aria-label="Keyboard shortcuts"><header><h2>Keyboard shortcuts</h2><button type="button" className="icon-button" data-dialog-initial-focus aria-label="Close keyboard shortcuts" onClick={close}><X size={16} /></button></header><div className="shortcut-groups">{SHORTCUT_GROUPS.map((group) => <section key={group}><h3>{group}</h3><dl>{rows.filter((row) => row[2] === group).map(([keys, label]) => <div key={label}><dt><Keys keys={keys} /></dt><dd>{label}</dd></div>)}</dl></section>)}</div></section></div>
}

export type UndoToast = { id: string; text: string; deadline: number; undo: () => Promise<void> }
export function UndoToasts({ toasts, onRemove, onError }: { toasts: UndoToast[]; onRemove: (id: string) => void; onError: (error: string) => void }) {
  const [pending, setPending] = useState<string[]>([])
  const [paused, setPaused] = useState<string[]>([])
  const pauseAt = useRef<Record<string, number>>({})
  const pausedFor = useRef<Record<string, number>>({})
  /** A paused toast keeps its remaining time instead of expiring underneath you. */
  const effectiveDeadline = (toast: UndoToast) => toast.deadline + (pausedFor.current[toast.id] ?? 0)
  const pause = (id: string) => {
    if (pauseAt.current[id] !== undefined) return
    pauseAt.current[id] = Date.now()
    setPaused((current) => current.includes(id) ? current : [...current, id])
  }
  const resume = (id: string) => {
    const at = pauseAt.current[id]
    if (at === undefined) return
    pausedFor.current[id] = (pausedFor.current[id] ?? 0) + (Date.now() - at)
    delete pauseAt.current[id]
    setPaused((current) => current.filter((item) => item !== id))
  }
  const dismiss = (id: string) => { delete pauseAt.current[id]; delete pausedFor.current[id]; onRemove(id) }
  useEffect(() => {
    const active = toasts.filter((toast) => pauseAt.current[toast.id] === undefined)
    if (!active.length) return
    const timer = window.setTimeout(() => {
      for (const toast of toasts) if (pauseAt.current[toast.id] === undefined && effectiveDeadline(toast) <= Date.now()) onRemove(toast.id)
    }, Math.max(0, Math.min(...active.map(effectiveDeadline)) - Date.now()))
    return () => window.clearTimeout(timer)
  }, [toasts, paused, onRemove])
  return <div className="undo-toasts" role="region" aria-label="Recent actions">{toasts.map((toast) => <div className="undo-toast" role="status" key={toast.id} tabIndex={0}
    onMouseEnter={() => pause(toast.id)} onMouseLeave={() => resume(toast.id)}
    onFocus={() => pause(toast.id)} onBlur={() => resume(toast.id)}
    onKeyDown={(event) => { if (event.key === 'Escape') { event.stopPropagation(); dismiss(toast.id) } }}>
    <span>{toast.text}</span><button type="button" className="ghost-button small" disabled={pending.includes(toast.id)} onClick={() => {
      setPending((p) => [...p, toast.id])
      void Promise.resolve().then(() => toast.undo()).then(() => onRemove(toast.id))
        .catch((reason) => onError(friendlyErrorText(reason instanceof Error ? reason.message : reason)))
        .finally(() => setPending((p) => p.filter((id) => id !== toast.id)))
    }}>Undo</button></div>)}</div>
}
