// Opening a long conversation should not cost its whole transcript (T3 Code
// numbers 48472 and 48506, December 2026): `session.get` takes an opt-in `page`
// and returns the newest SESSION_PAGE_LIMIT messages, the page's own turns,
// tools and files, and settled tool rows with a small preview instead of their
// body (`tool.detail` fetches it when a row opens). These merges put a page back
// into the conversation the window already holds, so opening, scrolling up and
// re-reading the newest part never drops rows that were already there.
import type { ChatMessage, JsonRecord, Session, Snapshot } from '../types'

/** What the window asks for when it opens a conversation, and for each step up. */
export const SESSION_PAGE_LIMIT = 120

/** Where a page sits against what the window holds: the newest part, or history above it. */
export type SessionPagePosition = 'newest' | 'older'

const record = (value: unknown): JsonRecord | null => value && typeof value === 'object' && !Array.isArray(value) ? value as JsonRecord : null
const rows = (value: unknown): JsonRecord[] | null => Array.isArray(value) ? value as JsonRecord[] : null
const idOf = (row: JsonRecord): string | null => typeof row.id === 'string' && row.id ? row.id : null

/** Oldest first, when every row says how to order it; otherwise the order they arrived in. */
function ordered(messages: JsonRecord[]): JsonRecord[] {
  if (messages.every((message) => typeof message.sequence === 'number' && Number.isFinite(message.sequence))) {
    return [...messages].sort((left, right) => Number(left.sequence) - Number(right.sequence))
  }
  if (messages.every((message) => typeof message.createdAt === 'string' && message.createdAt)) {
    return [...messages].sort((left, right) => String(left.createdAt).localeCompare(String(right.createdAt)))
  }
  return messages
}

/**
 * One message list from two parts of a conversation, each id once and oldest
 * first. The incoming page's copy of a message wins over the one already held
 * (it is the newer read); a message only one side has is kept.
 */
export function mergeSessionMessages(existing: unknown, incoming: unknown, position: SessionPagePosition): ChatMessage[] | undefined {
  const prior = rows(existing)
  const next = rows(incoming)
  if (!next) return prior as ChatMessage[] | undefined
  if (!prior) return next as ChatMessage[]
  const byId = new Map<string, JsonRecord>()
  const loose: JsonRecord[] = []
  const add = (row: JsonRecord, override: boolean) => {
    const id = idOf(row)
    if (!id) { loose.push(row); return }
    if (override || !byId.has(id)) byId.set(id, row)
  }
  if (position === 'older') { next.forEach((row) => add(row, false)); prior.forEach((row) => add(row, true)) }
  else { prior.forEach((row) => add(row, false)); next.forEach((row) => add(row, true)) }
  return ordered([...byId.values(), ...loose]) as ChatMessage[]
}

/**
 * One list of turns, tools or files from two parts of a conversation, each id
 * once. The copy already held wins, because a live event made it newer than a
 * page's read; a row only the page has is added. Ordered by `order` when every
 * row carries it, otherwise history goes above and the newest page below.
 */
export function mergeSessionRows(existing: unknown, incoming: unknown, position: SessionPagePosition, order: 'createdAt' | 'startedAt'): JsonRecord[] | undefined {
  const prior = rows(existing)
  const next = rows(incoming)
  if (!next) return prior ?? undefined
  if (!prior) return next
  const byId = new Map<string, JsonRecord>()
  const loose: JsonRecord[] = []
  const add = (row: JsonRecord, override: boolean) => {
    const id = idOf(row)
    if (!id) { loose.push(row); return }
    if (override || !byId.has(id)) byId.set(id, row)
  }
  if (position === 'older') { next.forEach((row) => add(row, false)); prior.forEach((row) => add(row, true)) }
  else { prior.forEach((row) => add(row, true)); next.forEach((row) => add(row, false)) }
  const merged = [...byId.values(), ...loose]
  if (merged.every((row) => typeof row[order] === 'string' && row[order])) {
    return [...merged].sort((left, right) => String(left[order]).localeCompare(String(right[order])))
  }
  return merged
}

/**
 * A page of one conversation merged into a snapshot. Row fields stay the
 * window's (a live event may be newer than the read); the transcript lists are
 * the union, and `messagesTruncated`/`messagesCursor` follow the page, so the
 * last page of history clears them.
 */
export function mergeSessionPage(snapshot: Snapshot, id: string, page: Session, position: SessionPagePosition): Snapshot {
  if (snapshot.deletedSessionIds?.includes(id)) return snapshot
  const sessions = snapshot.sessions ?? []
  const existing = sessions.find((session) => session.id === id)
  if (!existing) return snapshot
  const merged: Session = {
    ...page,
    ...existing,
    messages: mergeSessionMessages(existing.messages, page.messages, position) ?? existing.messages,
    turns: mergeSessionRows(existing.turns, page.turns, position, 'createdAt') ?? existing.turns,
    tools: mergeSessionRows(existing.tools, page.tools, position, 'startedAt') ?? existing.tools,
    files: mergeSessionRows(existing.files, page.files, position, 'createdAt') ?? existing.files,
  }
  if (page.messagesTruncated === true) {
    merged.messagesTruncated = true
    merged.messagesCursor = page.messagesCursor
  } else if (Array.isArray(page.messages)) {
    delete merged.messagesTruncated
    delete merged.messagesCursor
  }
  // In place, so the list keeps its order (a page arriving must not move the conversation).
  return { ...snapshot, sessions: sessions.map((session) => session.id === id ? merged : session) }
}

/** The tool row whose body a bounded page left out, when its expand should fetch. */
export function omittedToolDetail(item: { activity?: JsonRecord }): { sessionId: string; toolCallId: string } | null {
  const activity = record(item.activity)
  if (!activity || activity.detailOmitted !== true) return null
  const sessionId = typeof activity.sessionId === 'string' ? activity.sessionId : ''
  const toolCallId = typeof activity.id === 'string' ? activity.id : ''
  return sessionId && toolCallId ? { sessionId, toolCallId } : null
}
