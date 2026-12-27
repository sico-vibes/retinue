// Agents you can see (22 December 2026): when an agent changes something through Retinue's tools, one quiet line says
// so and offers Undo when the daemon knows a safe way back. More than three in a minute become one line. An agent can
// also ask the owner to look at something: that is a line with a button; nothing ever opens by itself.
import { useEffect, useRef } from 'react'
import { listenForDaemonEvents, rpc } from '../tauri'
import { agentName } from './agentCalls'
import { dismissToast, toast } from './parts'

export type AgentChange = { id: string; name: string; summary: string; fromSessionId: string | null; proposal: boolean; undo: { method: string; params: Record<string, unknown> } | null }
export type AgentPointer = { name: string; why: string; open: { page?: string; conversationId?: string; taskId?: string; groupId?: string } }
const record = (value: unknown): Record<string, unknown> => (value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {})
const text = (value: unknown) => (typeof value === 'string' && value.trim() ? value.trim() : null)

/** The only calls an Undo may make: the ones `undo_of` in external_activity.rs can give. The daemon chooses one; a name that is not here is shown without the button. */
const UNDO = new Set(['session.rename', 'session.archive', 'session.settle', 'session.snooze', 'agent.delete', 'agent.restore', 'agent.lock.set', 'agent.update', 'project.update', 'project.hire', 'group.rename', 'automation.pause', 'automation.resume', 'memory.restore', 'settings.set'])

export function readChange(payload: unknown): AgentChange | null {
  const item = record(payload), who = record(item.who), undo = record(item.undo)
  const summary = text(item.summary), name = text(who.name) ?? text(item.client)
  if (!summary || !name || item.id == null) return null
  const method = text(undo.method)
  return { id: String(item.id), name: who.kind === 'employee' ? name : agentName(name), summary, fromSessionId: text(item.fromSessionId), proposal: item.proposal === true, undo: method && UNDO.has(method) ? { method, params: record(undo.params) } : null }
}
export function readPointer(payload: unknown): AgentPointer | null {
  const item = record(payload), open = record(item.open), why = text(item.why), name = text(item.client)
  const target = Object.fromEntries(['page', 'conversationId', 'taskId', 'groupId'].flatMap((key) => { const value = text(open[key]); return value ? [[key, value]] : [] }))
  return why && name && Object.keys(target).length === 1 ? { name: agentName(name), why, open: target } : null
}

export const GROUP_AFTER = 3, GROUP_WITHIN_MS = 60_000
/** Decides between one line per change and one line for all of them. Kept apart from React so it can be tested by the clock. */
export function createAgentNotices(options: { onSeeAll: () => void; now?: () => number }) {
  const now = options.now ?? Date.now
  let recent: { at: number; toastId: number; name: string }[] = []
  return {
    change(change: AgentChange) {
      const time = now()
      recent = recent.filter((item) => time - item.at < GROUP_WITHIN_MS)
      const crowd = recent.length >= GROUP_AFTER
      if (crowd) for (const item of recent) dismissToast(item.toastId)
      const names = new Set([...recent.map((item) => item.name), change.name])
      const undo = change.undo
      const toastId = crowd
        ? toast(`${names.size === 1 ? change.name : `${names.size} agents`} made ${recent.length + 1} changes in the last minute`, { action: { label: 'See them', run: options.onSeeAll } })
        : toast(`${change.name}: ${change.summary}`, undo ? { action: { label: 'Undo', run: () => { void rpc(undo.method, undo.params).then(() => toast('Undone'), () => toast('That could not be undone. It may have changed again since.', { tone: 'danger' })) } } } : {})
      recent.push({ at: time, toastId, name: change.name })
    },
  }
}

export function useAgentNotices({ watching, onSeeAll, onOpen }: { /** The conversation on screen: its own agent's changes are already in it. */ watching: string | null; onSeeAll: () => void; onOpen: (target: AgentPointer['open']) => void }) {
  const latest = useRef({ watching, onSeeAll, onOpen })
  latest.current = { watching, onSeeAll, onOpen }
  useEffect(() => {
    let live = true, off: (() => void) | null = null
    const notices = createAgentNotices({ onSeeAll: () => latest.current.onSeeAll() })
    void Promise.resolve(listenForDaemonEvents((event) => {
      if (event.type === 'external.activity.added') {
        const change = readChange(event.payload)
        // A proposal is a card already, and a change made in the conversation on screen is a step in it.
        if (change && !change.proposal && !(change.fromSessionId && change.fromSessionId === latest.current.watching)) notices.change(change)
      } else if (event.type === 'attention.show') {
        const pointer = readPointer(event.payload)
        if (pointer) toast(`${pointer.name} would like you to see: ${pointer.why}`, { action: { label: 'Open', run: () => latest.current.onOpen(pointer.open) } })
      }
    })).then((stop) => { if (live) off = stop; else stop?.() }).catch(() => undefined)
    return () => { live = false; off?.() }
  }, [])
}
