// The model's thinking as one quiet line (owner, 28 November 2026, after T3 Code): off by default behind
// `chat.showThinking`, the newest thought of the running turn, cut to its last sentence. It never leaves this
// computer: the daemon drops thinking for every paired device (remote/policy.rs).
import type { Session } from '../types'

export const SHOW_THINKING_SETTING = 'chat.showThinking'
const THINKING_ROLES = new Set(['thinking', 'reasoning'])

/** The last sentence of a thought, on one line, at most 300 characters. */
export function lastSentence(text: string | null | undefined): string | null {
  const flat = (text ?? '').replace(/\*\*/g, '').replace(/\s+/g, ' ').trim()
  if (!flat) return null
  const sentences = flat.split(/(?<=[.!?…])\s+(?=[A-Z0-9"'“(])/).map((part) => part.trim()).filter(Boolean)
  const last = sentences.at(-1) ?? flat
  return last.length > 300 ? `${last.slice(0, 299)}…` : last
}

/** A turn's thinking: the newest thought, every thought in order, and how long the model thought, when it says. */
export type TurnThought = { text: string; count: number; texts: string[]; seconds: number | null }

/** The newest thought of each turn, how many the turn had, and the span from its first thought to its last. */
export function thoughtsByTurn(session: Pick<Session, 'messages'> | null | undefined): Map<string, TurnThought> {
  const out = new Map<string, TurnThought & { first: number; last: number }>()
  for (const message of (session?.messages ?? []) as Array<Record<string, unknown>>) {
    if (!THINKING_ROLES.has(String(message.role ?? '').toLowerCase())) continue
    const turn = typeof message.turnId === 'string' ? message.turnId : ''
    const content = typeof message.content === 'string' ? message.content : typeof message.text === 'string' ? message.text : ''
    if (!turn || !content.trim()) continue
    const start = Date.parse(String(message.createdAt ?? ''))
    const end = Date.parse(String(message.updatedAt ?? message.completedAt ?? message.createdAt ?? ''))
    const known = out.get(turn)
    const first = Math.min(known?.first ?? Infinity, Number.isFinite(start) ? start : Infinity)
    const last = Math.max(known?.last ?? -Infinity, Number.isFinite(end) ? end : -Infinity)
    out.set(turn, { text: content, count: (known?.count ?? 0) + 1, texts: [...(known?.texts ?? []), content], seconds: null, first, last })
  }
  const result = new Map<string, TurnThought>()
  for (const [turn, { first, last, ...thought }] of out) {
    // A single streamed thought still has a span (created to last updated); one with no stamps has none.
    const seconds = Number.isFinite(first) && Number.isFinite(last) && last >= first ? Math.max(1, Math.round((last - first) / 1000)) : null
    result.set(turn, { ...thought, seconds })
  }
  return result
}

/** "Thought for 12 s", "Thought for 2m 05s", or "Thought" when the agent sent no times. */
export function thoughtLabel(seconds: number | null): string {
  if (seconds === null) return 'Thought'
  if (seconds < 60) return `Thought for ${seconds} s`
  return `Thought for ${Math.floor(seconds / 60)}m ${String(seconds % 60).padStart(2, '0')}s`
}
