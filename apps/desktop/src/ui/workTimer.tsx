// How long a conversation has been working, counted up live (shared by both modes' lists, 29 November 2026).
import { useEffect, useState } from 'react'
import type { Session } from '../types'
import { formatElapsed } from './CompanionPanels'

export function WorkTimer({ since }: { since: string }) {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => { const id = window.setInterval(() => setNow(Date.now()), 1000); return () => window.clearInterval(id) }, [])
  const start = Date.parse(since)
  const text = Number.isFinite(start) ? formatElapsed(Math.max(0, now - start)) : '—'
  // A band of light crosses the digits (owner, 14 December 2026: "just a casual shimmer", not a bounce). The band is a
  // window that slides one way while the bright copy inside it slides back, so the digits stay put and only transforms
  // move: nothing repaints (see professional.css).
  return <time className="pro-row-time pro-row-timer" dateTime={since} aria-label="Working for">{text}<span className="pro-timer-sheen" aria-hidden="true"><span>{text}</span></span></time>
}

/** Messages a Bot relayed into the conversation; they are not the owner's prompt (same filter as App's ownerUserCount). */
const RELAY_KINDS = new Set(['blob_reply', 'blob_update', 'blob_message', 'delegation', 'auto_retry', 'empty_turn_continuation'])

const stamp = (value: unknown): number | null => {
  if (typeof value !== 'string') return null
  const time = Date.parse(value)
  return Number.isFinite(time) ? time : null
}

/**
 * When the Bot started on the owner's latest prompt (issue #12): the newer of the owner's newest
 * prompt (a steer or a queued message restarts it) and the newest turn's start, each chosen by time,
 * never by position. A sidebar row carries only the summary (no turns, no messages); it keeps the
 * summary's own stamps, since that is all it has. A session with detail never falls back to them.
 */
export const workingSince = (session: Session): string | null => {
  type Row = Record<string, unknown>
  const turns = (Array.isArray(session.turns) ? session.turns : []) as Row[]
  const messages = (Array.isArray(session.messages) ? session.messages : turns.flatMap((turn) => Array.isArray(turn.messages) ? turn.messages as Row[] : [])) as Row[]
  let best: { time: number; value: string } | null = null
  const consider = (value: unknown) => {
    const time = stamp(value)
    if (time !== null && (!best || time > best.time)) best = { time, value: value as string }
  }
  for (const turn of turns) consider(turn.startedAt ?? turn.createdAt)
  for (const message of messages) {
    if (String(message.role ?? message.kind ?? '').toLowerCase() !== 'user') continue
    const kind = String((message.meta as Row | undefined)?.kind ?? '')
    if (RELAY_KINDS.has(kind)) continue
    consider(message.createdAt)
  }
  if (best) return (best as { value: string }).value
  if (turns.length || messages.length) return null
  const fallback = session.lastMessageAt ?? session.updatedAt
  return typeof fallback === 'string' ? fallback : null
}
