import type { PermissionRequest } from '../types'

const counted = (count: number, one: string) => count === 1 ? `a ${one}` : `${count} ${one}s`

/**
 * The questions and proposals waiting on a linked machine, in words, or null. Neither can be answered over a link, and until
 * 25 December 2026 both were left out without a word, so the employee looked idle while it waited.
 */
export function waitingThere(cards: readonly Pick<PermissionRequest, 'kind'>[]): string | null {
  const questions = cards.filter((card) => card.kind === 'question').length, proposals = cards.filter((card) => card.kind === 'proposal').length
  return [questions && counted(questions, 'question'), proposals && counted(proposals, 'proposal')].filter(Boolean).join(' and ') || null
}
