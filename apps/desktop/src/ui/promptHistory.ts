import type { ChatMessage } from '../types'

/** What the owner sent in this conversation, newest first, each text once. */
export function sentPrompts(messages: readonly ChatMessage[] | null | undefined): string[] {
  const texts = (messages ?? []).filter((message) => message.role === 'user' && !(message as { meta?: { kind?: unknown } }).meta?.kind).map((message) => String(message.content ?? '').trim()).filter(Boolean)
  return [...new Set(texts.reverse())]
}

/**
 * The text Up or Down puts in the message box, or null to leave the key alone. The box must be empty or still hold
 * what an earlier press put there, so a draft is never replaced and the arrows keep moving inside typed text.
 */
export function recallPrompt(key: string, text: string, prompts: readonly string[]): string | null {
  const at = text ? prompts.indexOf(text) : -1
  if (text && at < 0) return null
  if (key === 'ArrowUp') return prompts[at + 1] ?? null
  if (key === 'ArrowDown' && at >= 0) return prompts[at - 1] ?? ''
  return null
}
