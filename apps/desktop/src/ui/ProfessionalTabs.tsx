// The tab strip of Professional mode: the conversations you have open, one tab each, with a plus at the end. Closing a tab
// only closes the tab; the conversation keeps its place in the list and nothing running stops. A chat that lives on another
// machine is a tab like any other (owner, 25 November 2026: it must not feel different). See workMode.ts.
import { useEffect, useState } from 'react'
import { FolderPlus, Pin, PinOff, Plus, SquarePen, X } from 'lucide-react'
import type { Agent, Runtime, Session } from '../types'
import { RuntimeMark } from './providerBrand'
import type { Machine, MachineBot } from './machines'
import { previewPolish } from './workMode'
import './professional.css'

const KEY = 'retinue.pro.tabs'
const META_KEY = 'retinue.pro.remoteTabs'
const PIN_KEY = 'retinue.pro.pinnedTabs'
const MAX_TABS = 12
/**
 * Preview polish (owner, 28 November 2026): at most 10 tabs. Opening an eleventh closes the oldest tab that is not pinned;
 * a pinned tab counts toward the 10 but is never closed for room, so at most 9 can be pinned and one place stays free.
 */
export const POLISH_MAX_TABS = 10
export const MAX_PINNED_TABS = POLISH_MAX_TABS - 1
const readList = (key: string): string[] => { try { const raw = JSON.parse(window.localStorage.getItem(key) ?? '[]'); return Array.isArray(raw) ? raw.filter((id): id is string => typeof id === 'string') : [] } catch { return [] } }
const writeList = (key: string, list: string[]) => { try { window.localStorage.setItem(key, JSON.stringify(list)) } catch { /* kept until the window closes */ } }
const load = () => readList(KEY)
const save = (tabs: string[]) => writeList(KEY, tabs)

/** The open tabs after `key` is opened: appended, then the oldest unpinned tabs closed until `limit` remain. */
export function openTab(current: readonly string[], key: string, pinned: readonly string[], limit: number): string[] {
  if (current.includes(key)) return [...current]
  const next = [...current, key]
  while (next.length > limit) {
    const oldest = next.findIndex((item) => item !== key && !pinned.includes(item))
    if (oldest < 0) break
    next.splice(oldest, 1)
  }
  return next
}

/** A tab key for a chat on another machine. Local chats use the plain session id. */
export const remoteTabKey = (machineId: string, botId: string, sessionId: string) => `m|${machineId}|${botId}|${sessionId}`
type RemoteMeta = { title: string; provider: string | null; machineName: string }
const loadMeta = (): Record<string, RemoteMeta> => { try { const raw = JSON.parse(window.localStorage.getItem(META_KEY) ?? '{}'); return raw && typeof raw === 'object' ? raw : {} } catch { return {} } }
/** What a remote tab shows, kept when its chat is opened so the tab can be drawn before the machine answers. */
export function rememberRemoteTab(machineId: string, botId: string, sessionId: string, meta: RemoteMeta) {
  try { window.localStorage.setItem(META_KEY, JSON.stringify({ ...loadMeta(), [remoteTabKey(machineId, botId, sessionId)]: meta })) } catch { /* the tab falls back to a plain title */ }
}

type RemoteView = { machineId: string; botId: string; sessionId?: string }

export function ProfessionalTabs({ sessions, agents, runtimes, selectedSessionId, onOpen, onNew, onNewProject, openNonce = 0, machines = [], machineView = null, onOpenRemote, onCloseRemote }: {
  sessions: readonly Session[]; agents: readonly Agent[]; runtimes: readonly Runtime[]
  selectedSessionId: string | null
  onOpen: (agent: Agent, session: Session) => void
  onNew: () => void
  /** Preview polish: the empty page's "Start a project". */
  onNewProject?: () => void
  /** Bumped each time a chat is opened, so opening the chat whose tab was just closed brings its tab back. */
  openNonce?: number
  machines?: readonly Machine[]
  machineView?: RemoteView | null
  onOpenRemote?: (machine: Machine, bot: MachineBot, sessionId: string) => void
  onCloseRemote?: () => void
}) {
  const polish = previewPolish()
  const [open, setOpen] = useState<string[]>(load)
  const [pinned, setPinned] = useState<string[]>(() => polish ? readList(PIN_KEY) : [])
  const remoteActive = machineView?.sessionId ? remoteTabKey(machineView.machineId, machineView.botId, machineView.sessionId) : null
  // The conversation you are in always has a tab, and only that one is selected.
  const activeKey = remoteActive ?? selectedSessionId
  useEffect(() => {
    if (!activeKey) return
    setOpen((current) => {
      if (current.includes(activeKey)) return current
      const next = polish ? openTab(current, activeKey, pinned, POLISH_MAX_TABS) : [...current, activeKey].slice(-MAX_TABS)
      save(next)
      return next
    })
  }, [activeKey, openNonce])
  const byId = new Map(sessions.map((session) => [session.id, session]))
  const meta = loadMeta()
  type Tab = { key: string; title: string; provider: string | null | undefined; hint: string; activate: (() => void) | null }
  // Pinned tabs sit first, in the order they were pinned; the rest keep the order they were opened in.
  const ordered = polish ? [...pinned.filter((key) => open.includes(key)), ...open.filter((key) => !pinned.includes(key))] : open
  const tabs: Tab[] = ordered.flatMap((key): Tab[] => {
    if (key.startsWith('m|')) {
      const [, machineId, botId, sessionId] = key.split('|')
      const machine = machines.find((item) => item.id === machineId)
      const bot = machine?.bots.find((item) => item.id === botId)
      const info = meta[key]
      if (!machine || !bot || !sessionId) return []
      const title = info?.title?.trim() || 'Chat'
      return [{ key, title, provider: info?.provider ?? bot.provider, hint: `${title} (on ${machine.name})`, activate: onOpenRemote ? () => onOpenRemote(machine, bot, sessionId) : null }]
    }
    const session = byId.get(key)
    if (!session || session.archived) return []
    const agent = agents.find((item) => item.id === session.agentId)
    const runtime = runtimes.find((item) => item.id === (session.runtimeId ?? agent?.runtimeId))
    const title = session.title?.trim() || 'New chat'
    return [{ key, title, provider: runtime?.provider, hint: title, activate: agent ? () => onOpen(agent, session) : null }]
  })
  const close = (key: string) => {
    const index = tabs.findIndex((tab) => tab.key === key)
    const next = open.filter((item) => item !== key)
    setOpen(next)
    save(next)
    if (pinned.includes(key)) { const rest = pinned.filter((item) => item !== key); setPinned(rest); writeList(PIN_KEY, rest) }
    if (key === activeKey) {
      const neighbour = tabs[index + 1] ?? tabs[index - 1]
      if (neighbour?.activate) neighbour.activate()
      else if (remoteActive) onCloseRemote?.()
    }
  }
  const togglePin = (key: string) => {
    const next = pinned.includes(key) ? pinned.filter((item) => item !== key) : pinned.length >= MAX_PINNED_TABS ? pinned : [...pinned, key]
    setPinned(next)
    writeList(PIN_KEY, next)
  }
  // Preview polish (owner, 28 November 2026): with every tab closed, an empty page replaces the conversation.
  const empty = previewPolish() && tabs.length === 0
  return <><div className="pro-tabs" role="tablist" aria-label="Open chats">
    {tabs.map((tab) => { const isPinned = pinned.includes(tab.key); const pinFull = !isPinned && pinned.length >= MAX_PINNED_TABS; return <div key={tab.key} role="tab" tabIndex={0} aria-selected={tab.key === activeKey} className={`pro-tab${isPinned ? ' pinned' : ''}`} title={tab.hint}
      onClick={() => tab.activate?.()} onKeyDown={(event) => { if ((event.key === 'Enter' || event.key === ' ') && tab.activate) { event.preventDefault(); tab.activate() } }}>
      <RuntimeMark provider={tab.provider} size={14} />
      <span className="pro-tab-title">{tab.title}</span>
      {polish && <button type="button" className="pro-tab-pin" aria-label={isPinned ? `Unpin ${tab.title}` : `Pin ${tab.title}`} aria-pressed={isPinned} disabled={pinFull} title={isPinned ? 'Unpin tab' : pinFull ? `Up to ${MAX_PINNED_TABS} tabs can be pinned` : 'Pin tab: it stays open when the oldest tabs close'} tabIndex={-1} onClick={(event) => { event.stopPropagation(); togglePin(tab.key) }}>{isPinned ? <PinOff size={12} aria-hidden="true" className="pro-tab-pin-off" /> : null}<Pin size={12} aria-hidden="true" className="pro-tab-pin-on" /></button>}
      <button type="button" className="pro-tab-close" aria-label={`Close ${tab.title}`} tabIndex={-1} onClick={(event) => { event.stopPropagation(); close(tab.key) }}><X size={12} aria-hidden="true" /></button>
    </div> })}
    <button type="button" className="pro-tab-add" aria-label="New chat" title="New chat" onClick={onNew}><Plus size={14} aria-hidden="true" /></button>
  </div>
  {empty && <ProEmptyPage onNew={onNew} onNewProject={onNewProject} />}</>
}

/** What the conversation area shows when no chat is open: start a chat, or start a project. */
export function ProEmptyPage({ onNew, onNewProject }: { onNew: () => void; onNewProject?: () => void }) {
  return <div className="pro-empty-page" role="region" aria-label="No chat open">
    <div className="pro-empty-card">
      <h2>No chat open</h2>
      <p>Start a conversation, or set up a project for your next piece of work.</p>
      <div className="pro-empty-actions">
        <button type="button" className="primary-button" onClick={onNew}><SquarePen size={14} aria-hidden="true" />New conversation</button>
        {onNewProject && <button type="button" className="secondary-button" onClick={onNewProject}><FolderPlus size={14} aria-hidden="true" />Start a project</button>}
      </div>
    </div>
  </div>
}
