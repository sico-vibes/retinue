// Unfinished answers to an agent's question, kept by the request's id while its card is away: opening another
// conversation, or Next between two requests, removes the card (24 December 2026). In memory only: a question belongs to
// a running turn, and the words are the owner's until sent. Answering or dismissing a request forgets it.
import type { DecisionAnswer } from './kits/designme/decision-prompt/DecisionPrompt'

export type QuestionDraft = {
  /** The lettered card: choices, and words typed in "Type your own answer", by question id. */
  answers?: Record<string, string[]>
  other?: Record<string, string>
  /** The one-at-a-time card: the questions already passed, then what is on screen now. */
  steps?: DecisionAnswer[]
  now?: { typed: string; sel: number }
}

/** A request settled elsewhere (on a phone, or timed out) never says so here, so the oldest drafts make room. */
const MAX_DRAFTS = 40
const drafts = new Map<string, QuestionDraft>()

export const questionDraft = (requestId: string): QuestionDraft => drafts.get(requestId) ?? {}

export function keepQuestionDraft(requestId: string, change: QuestionDraft) {
  const next = { ...drafts.get(requestId), ...change }
  drafts.delete(requestId)
  drafts.set(requestId, next)
  if (drafts.size > MAX_DRAFTS) drafts.delete(drafts.keys().next().value!)
}

export function forgetQuestionDraft(requestId: string) { drafts.delete(requestId) }
