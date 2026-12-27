// Groups state (14 December 2026): one `group.list` load, then the daemon's content-free group events keep it current. A
// receipt or a reaction changes only its own row. The daemon owns routing, waves and replies; the window reads and sends.
import { useCallback, useEffect, useRef, useState } from 'react'
import { listenForDaemonEvents, rpc } from '../../tauri'
import { rpcFailure } from '../../executionContract'
import { newClientMessageId } from '../busySend'
import { markRead, readMarkers } from './groupRead'
import type { GroupMessage, GroupReaction, GroupReceipt, GroupSendResult, GroupSummary } from './groupTypes'

type GroupEvent = Partial<GroupReceipt> & { groupId?: string; action?: string; authorKind?: string; createdAt?: string; emoji?: string; on?: boolean; sessionId?: string; id?: string }
type GroupEventType = 'group.changed' | 'group.message' | 'group.receipt' | 'group.reaction' | 'session'
const GROUP_EVENTS: readonly string[] = ['group.changed', 'group.message', 'group.receipt', 'group.reaction']

/** At most one call every 600 ms, for lists that follow many small events. */
function useSoon(run: () => void) {
  const pending = useRef<number | null>(null)
  const latest = useRef(run)
  latest.current = run
  useEffect(() => () => { if (pending.current !== null) window.clearTimeout(pending.current) }, [])
  return useCallback(() => { if (pending.current === null) pending.current = window.setTimeout(() => { pending.current = null; latest.current() }, 600) }, [])
}

const withReceipt = (message: GroupMessage, receipt: GroupReceipt): GroupMessage => {
  const receipts = message.receipts ?? []
  const at = receipts.findIndex((item) => item.agentId === receipt.agentId)
  return { ...message, receipts: at < 0 ? [...receipts, receipt] : receipts.map((item, index) => index === at ? receipt : item) }
}
const withReaction = (message: GroupMessage, reaction: GroupReaction, on: boolean): GroupMessage => {
  const others = (message.reactions ?? []).filter((item) => !(item.authorKind === reaction.authorKind && (item.agentId ?? null) === (reaction.agentId ?? null) && item.emoji === reaction.emoji))
  return { ...message, reactions: on ? (others.length === (message.reactions ?? []).length ? [...others, reaction] : message.reactions) : others }
}

function useGroupEvents(active: boolean, handler: (type: GroupEventType, payload: GroupEvent) => void) {
  const latest = useRef(handler)
  latest.current = handler
  useEffect(() => {
    if (!active) return
    let off: (() => void) | null = null
    let cancelled = false
    void listenForDaemonEvents((event) => {
      if (GROUP_EVENTS.includes(event.type)) latest.current(event.type as GroupEventType, (event.payload ?? {}) as GroupEvent)
      else if (event.type.startsWith('session.') || event.type.startsWith('turn.')) latest.current('session', (event.payload ?? {}) as GroupEvent)
    }).then((unlisten) => { if (cancelled) unlisten(); else off = unlisten })
    return () => { cancelled = true; off?.() }
  }, [active])
}

/** Every group, for the sidebar, with what is new in each. -1 means something arrived while this window was closed. */
export function useGroups(connected: boolean, openGroupId: string | null) {
  const [groups, setGroups] = useState<GroupSummary[]>([])
  const [unread, setUnread] = useState<Record<string, number>>({})
  const [loaded, setLoaded] = useState(false)
  const [newSince, setNewSince] = useState<string | null>(null)
  const alive = useRef(true)
  const open = useRef(openGroupId)
  open.current = openGroupId
  useEffect(() => { alive.current = true; return () => { alive.current = false } }, [])
  const load = useCallback(async () => {
    try {
      const result = await rpc<{ groups?: GroupSummary[] }>('group.list', {})
      if (!alive.current) return
      const next = result.groups ?? []
      setGroups(next)
      const read = readMarkers()
      const missed: string[] = []
      for (const group of next) {
        if (!group.lastReplyAt || group.id === open.current) continue
        // A group this computer has never opened starts as read: its history is not news.
        if (!read[group.id]) markRead(group.id, group.lastReplyAt)
        else if (group.lastReplyAt > read[group.id]!) missed.push(group.id)
      }
      setUnread((current) => missed.some((id) => !current[id]) ? { ...Object.fromEntries(missed.map((id) => [id, -1])), ...Object.fromEntries(Object.entries(current).filter(([, count]) => count)) } : current)
    } catch { /* an older daemon has no groups: the section stays empty */ }
    finally { if (alive.current) setLoaded(true) }
  }, [])
  const loadSoon = useSoon(() => void load())
  useEffect(() => { if (connected) void load() }, [connected, load])
  useEffect(() => {
    if (!openGroupId) return
    setNewSince(readMarkers()[openGroupId] ?? null)
    markRead(openGroupId, new Date().toISOString())
    setUnread((current) => current[openGroupId] ? { ...current, [openGroupId]: 0 } : current)
  }, [openGroupId])
  useGroupEvents(connected, (type, payload) => {
    if (type === 'group.changed') void load()
    else if (type === 'group.receipt') loadSoon()
    else if (type === 'group.message' && payload.groupId && payload.authorKind === 'agent') {
      if (payload.groupId === openGroupId) markRead(payload.groupId, payload.createdAt ?? new Date().toISOString())
      else setUnread((current) => ({ ...current, [payload.groupId!]: Math.max(0, current[payload.groupId!] ?? 0) + 1 }))
    }
  })
  return { groups, unread, loaded, newSince, reload: load }
}

/** One open group: its members' live states and its thread. */
export function useGroupThread(groupId: string | null, connected: boolean) {
  const [group, setGroup] = useState<GroupSummary | null>(null)
  const [messages, setMessages] = useState<GroupMessage[]>([])
  const [hasMore, setHasMore] = useState(false)
  /** The newest message of the first page: what came after it arrived while the owner was looking. */
  const [loadedSeq, setLoadedSeq] = useState<number | null>(null)
  const [error, setError] = useState<string | null>(null)
  const current = useRef(groupId)
  current.current = groupId
  const latest = useRef(messages)
  latest.current = messages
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
      const newest = result.messages ?? []
      // More than a page came while nobody listened: start again from the newest page rather than show a hole.
      const held = latest.current
      const gap = held.length > 0 && !!result.hasMore && newest.length > 0 && newest[0]!.seq > held.at(-1)!.seq
      if (!held.length || gap) setHasMore(!!result.hasMore)
      setLoadedSeq((seq) => seq ?? newest.at(-1)?.seq ?? 0)
      setMessages((existing) => {
        if (!existing.length || gap) return newest
        const byId = new Map(existing.map((item) => [item.id, item]))
        for (const item of newest) byId.set(item.id, item)
        return [...byId.values()].sort((a, b) => a.seq - b.seq)
      })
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
    setGroup(null); setMessages([]); latest.current = []; setHasMore(false); setError(null); setLoadedSeq(null)
    if (groupId && connected) { void loadGroup(); void loadMessages() }
  }, [groupId, connected, loadGroup, loadMessages])
  // A member's state follows its own conversation, so that conversation's events refresh the roster, a little later.
  const refreshSoon = useSoon(() => void loadGroup())
  const members = useRef<GroupSummary['members']>([])
  members.current = group?.members ?? []
  const patch = useCallback((messageId: string, change: (message: GroupMessage) => GroupMessage) => setMessages((existing) => existing.map((item) => item.id === messageId ? change(item) : item)), [])
  useGroupEvents(!!groupId && connected, (type, payload) => {
    if (type === 'session') {
      const id = payload.sessionId ?? payload.id
      if (members.current.some((member) => member.conversationId === id)) refreshSoon()
      return
    }
    if (payload.groupId !== groupId) return
    if (type === 'group.receipt') {
      if (payload.messageId && payload.agentId && payload.state) patch(payload.messageId, (message) => withReceipt(message, payload as GroupReceipt))
      refreshSoon()
    } else if (type === 'group.reaction') {
      if (payload.messageId && payload.emoji) patch(payload.messageId, (message) => withReaction(message, { authorKind: payload.authorKind === 'owner' ? 'owner' : 'agent', agentId: payload.agentId ?? null, emoji: payload.emoji! }, payload.on === true))
    } else if (type === 'group.message') { void loadMessages(); refreshSoon() } else void loadGroup()
  })

  // The same words sent again after a failure carry the same key, so an answer that was only lost never sends twice.
  const lastSend = useRef<{ text: string; id: string } | null>(null)
  const send = useCallback(async (text: string) => {
    if (!groupId) throw new Error('No group is open.')
    const key = lastSend.current?.text === text ? lastSend.current : { text, id: newClientMessageId() }
    lastSend.current = key
    const result = await rpc<GroupSendResult>('group.send', { groupId, text, clientMessageId: key.id })
    lastSend.current = null
    if (current.current !== groupId) return result
    setMessages((existing) => {
      const seen = new Set(existing.map((item) => item.id))
      const next = [result.message, ...(result.systemMessages ?? [])].filter((item) => item && !seen.has(item.id))
      return [...existing, ...next].sort((a, b) => a.seq - b.seq)
    })
    void loadGroup()
    return result
  }, [groupId, loadGroup])
  /** Shows at once; the daemon's answer only matters when it refuses. */
  const react = useCallback(async (messageId: string, emoji: string, on: boolean) => {
    const mine: GroupReaction = { authorKind: 'owner', agentId: null, emoji }
    patch(messageId, (message) => withReaction(message, mine, on))
    try { await rpc('group.reaction.set', { groupId, messageId, emoji, on }) } catch (reason) { patch(messageId, (message) => withReaction(message, mine, !on)); throw reason }
  }, [groupId, patch])
  const call = useCallback(async (method: string, params: Record<string, unknown>) => {
    if (!groupId) return
    const result = await rpc<{ group?: GroupSummary }>(method, { groupId, ...params })
    if (result.group) setGroup((existing) => ({ ...result.group!, members: result.group!.members.map((member) => ({ ...existing?.members.find((item) => item.agentId === member.agentId), ...member })) }))
    void loadGroup()
  }, [groupId, loadGroup])
  return { group, messages, hasMore, loadedSeq, error, send, react, loadOlder, call, reload: () => { void loadGroup(); void loadMessages() } }
}

export async function createGroup(input: { name: string; projectId: string; memberIds: string[]; leadId: string | null }) {
  return (await rpc<{ group: GroupSummary }>('group.create', { ...input })).group
}
