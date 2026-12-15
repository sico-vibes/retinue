// Groups state (14 December 2026): one `group.list` load, then the daemon's content-free `group.changed` and
// `group.message` events keep it current. The daemon owns routing, waves and replies; the window only reads and sends.
import { useCallback, useEffect, useRef, useState } from 'react'
import { listenForDaemonEvents, rpc } from '../../tauri'
import { rpcFailure } from '../../executionContract'
import type { GroupMessage, GroupSendResult, GroupSummary } from './groupTypes'

type GroupEvent = { groupId?: string; action?: string; messageId?: string; authorKind?: string }

function useGroupEvents(active: boolean, handler: (type: 'group.changed' | 'group.message' | 'session', payload: GroupEvent) => void) {
  const latest = useRef(handler)
  latest.current = handler
  useEffect(() => {
    if (!active) return
    let off: (() => void) | null = null
    let cancelled = false
    void listenForDaemonEvents((event) => {
      if (event.type === 'group.changed' || event.type === 'group.message') latest.current(event.type, (event.payload ?? {}) as GroupEvent)
      else if (event.type.startsWith('session.') || event.type.startsWith('turn.')) latest.current('session', {})
    }).then((unlisten) => { if (cancelled) unlisten(); else off = unlisten })
    return () => { cancelled = true; off?.() }
  }, [active])
}

/** Every group, for the sidebar, with an unread count kept in this window only. */
export function useGroups(connected: boolean, openGroupId: string | null) {
  const [groups, setGroups] = useState<GroupSummary[]>([])
  const [unread, setUnread] = useState<Record<string, number>>({})
  const [loaded, setLoaded] = useState(false)
  const alive = useRef(true)
  useEffect(() => { alive.current = true; return () => { alive.current = false } }, [])
  const load = useCallback(async () => {
    try {
      const result = await rpc<{ groups?: GroupSummary[] }>('group.list', {})
      if (alive.current) setGroups(result.groups ?? [])
    } catch { /* an older daemon has no groups: the section stays empty */ }
    finally { if (alive.current) setLoaded(true) }
  }, [])
  useEffect(() => { if (connected) void load() }, [connected, load])
  useEffect(() => { if (openGroupId) setUnread((current) => current[openGroupId] ? { ...current, [openGroupId]: 0 } : current) }, [openGroupId])
  useGroupEvents(connected, (type, payload) => {
    if (type === 'group.changed') void load()
    else if (type === 'group.message' && payload.groupId && payload.groupId !== openGroupId && payload.authorKind === 'agent') setUnread((current) => ({ ...current, [payload.groupId!]: (current[payload.groupId!] ?? 0) + 1 }))
  })
  return { groups, unread, loaded, reload: load }
}

/** One open group: its members' live states and its thread. */
export function useGroupThread(groupId: string | null, connected: boolean) {
  const [group, setGroup] = useState<GroupSummary | null>(null)
  const [messages, setMessages] = useState<GroupMessage[]>([])
  const [hasMore, setHasMore] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const current = useRef(groupId)
  current.current = groupId
  const loadGroup = useCallback(async () => {
    if (!groupId) return
    try {
      const result = await rpc<{ group: GroupSummary }>('group.get', { groupId })
      if (current.current === groupId) { setGroup(result.group); setError(null) }
    } catch (reason) { if (current.current === groupId) setError(rpcFailure(reason).message) }
  }, [groupId])
  const loadMessages = useCallback(async () => {
    if (!groupId) return
    try {
      const result = await rpc<{ messages?: GroupMessage[]; hasMore?: boolean }>('group.messages', { groupId, limit: 100 })
      if (current.current !== groupId) return
      // Merged by id, not replaced: a new message must not drop the older pages the owner opened (Wolfie's 0.3.0 audit).
      setMessages((existing) => {
        const newest = result.messages ?? []
        if (!existing.length) return newest
        const byId = new Map(existing.map((item) => [item.id, item]))
        for (const item of newest) byId.set(item.id, item)
        return [...byId.values()].sort((a, b) => a.seq - b.seq)
      })
      setHasMore((had) => had || !!result.hasMore)
    } catch (reason) { if (current.current === groupId) setError(rpcFailure(reason).message) }
  }, [groupId])
  // `before` is a message id, never a `seq`: the daemon refuses a number (Grey's groups edge cases, 15 December 2026).
  const loadOlder = useCallback(async () => {
    const first = messages[0]
    if (!groupId || !first) return
    try {
      const result = await rpc<{ messages?: GroupMessage[]; hasMore?: boolean }>('group.messages', { groupId, before: first.id, limit: 100 })
      if (current.current !== groupId) return
      setMessages((existing) => { const seen = new Set(existing.map((item) => item.id)); return [...(result.messages ?? []).filter((item) => !seen.has(item.id)), ...existing] })
      setHasMore(!!result.hasMore)
    } catch (reason) { if (current.current === groupId) setError(rpcFailure(reason).message) }
  }, [groupId, messages])
  useEffect(() => {
    setGroup(null); setMessages([]); setHasMore(false); setError(null)
    if (groupId && connected) { void loadGroup(); void loadMessages() }
  }, [groupId, connected, loadGroup, loadMessages])
  // A member's state follows its own conversation, so session events refresh the roster; at most every 600 ms.
  const pending = useRef<number | null>(null)
  const refreshSoon = () => { if (pending.current === null) pending.current = window.setTimeout(() => { pending.current = null; void loadGroup() }, 600) }
  useEffect(() => () => { if (pending.current !== null) window.clearTimeout(pending.current) }, [])
  useGroupEvents(!!groupId && connected, (type, payload) => {
    if (type === 'session') { refreshSoon(); return }
    if (payload.groupId !== groupId) return
    if (type === 'group.message') { void loadMessages(); refreshSoon() } else void loadGroup()
  })

  const send = useCallback(async (text: string) => {
    if (!groupId) throw new Error('No group is open.')
    const result = await rpc<GroupSendResult>('group.send', { groupId, text })
    setMessages((existing) => {
      const seen = new Set(existing.map((item) => item.id))
      const next = [result.message, ...(result.systemMessages ?? [])].filter((item) => item && !seen.has(item.id))
      return [...existing, ...next].sort((a, b) => a.seq - b.seq)
    })
    void loadGroup()
    return result
  }, [groupId, loadGroup])
  const call = useCallback(async (method: string, params: Record<string, unknown>) => {
    if (!groupId) return
    const result = await rpc<{ group?: GroupSummary }>(method, { groupId, ...params })
    if (result.group) setGroup((existing) => ({ ...result.group!, members: result.group!.members.map((member) => ({ ...existing?.members.find((item) => item.agentId === member.agentId), ...member })) }))
    void loadGroup()
  }, [groupId, loadGroup])
  return { group, messages, hasMore, error, send, loadOlder, call, reload: () => { void loadGroup(); void loadMessages() } }
}

export async function createGroup(input: { name: string; projectId: string; memberIds: string[]; leadId: string | null }) {
  return (await rpc<{ group: GroupSummary }>('group.create', { ...input })).group
}
