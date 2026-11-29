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

/** The newest thought of each turn, and how many the turn had. */
export function thoughtsByTurn(session: Pick<Session, 'messages'> | null | undefined): Map<string, { text: string; count: number }> {
  const out = new Map<string, { text: string; count: number }>()
  for (const message of (session?.messages ?? []) as Array<Record<string, unknown>>) {
    if (!THINKING_ROLES.has(String(message.role ?? '').toLowerCase())) continue
    const turn = typeof message.turnId === 'string' ? message.turnId : ''
    const content = typeof message.content === 'string' ? message.content : typeof message.text === 'string' ? message.text : ''
    if (!turn || !content.trim()) continue
    out.set(turn, { text: content, count: (out.get(turn)?.count ?? 0) + 1 })
  }
  return out
}
