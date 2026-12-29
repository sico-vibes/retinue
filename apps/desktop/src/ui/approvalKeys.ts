// Who has the keyboard when an approval appears (22 December 2026): never the approval while the owner is writing, and no
// Enter that was already on its way may answer it.
import type { PermissionRequest } from '../types'

/** How long after a request appears its keys do nothing: long enough for the Enter that was meant for something else. */
export const APPROVAL_KEY_GUARD_MS = 400
/** The same for the message box when the request brought its conversation with it: the owner was looking at another one and has to see where they are first. */
export const MOVED_APPROVAL_KEY_GUARD_MS = 1500

/** The owner is writing: a field that takes text has the keyboard. */
export function isWriting(active: Element | null = document.activeElement): boolean {
  if (!(active instanceof HTMLElement)) return false
  return active.matches('textarea, select, [contenteditable=""], [contenteditable="true"], input:not([type="button"], [type="checkbox"], [type="radio"], [type="submit"], [type="reset"])')
}

/** A key on the approval card that must not count: Enter held down, or pressed before the request could be read. */
export function isStrayApprovalKey(event: Pick<KeyboardEvent, 'key' | 'repeat'>, shownForMs: number): boolean {
  if (event.key !== 'Enter' && event.key !== ' ') return false
  return event.repeat || shownForMs < APPROVAL_KEY_GUARD_MS
}

const firstWord = (choice: string) => choice.replace(/([a-z])([A-Z])/g, '$1 $2').split(/[\s_/.-]+/)[0]?.toLowerCase() ?? ''
/** The narrowest yes and the no among a request's own choices. */
export function approvalChoices(choices: readonly string[] = []): { allow: string | null; deny: string | null } {
  const yes = choices.filter((choice) => ['allow', 'approve', 'accept'].includes(firstWord(choice)))
  return { allow: yes.find((choice) => /once/i.test(choice)) ?? yes[0] ?? null, deny: choices.find((choice) => ['deny', 'reject', 'decline'].includes(firstWord(choice))) ?? null }
}

/**
 * Answering from the message box: Ctrl+Enter allows once, Ctrl+Backspace denies. Only while the box is empty, because
 * with words in it both keys already mean something there (send, delete a word).
 */
export function composerApprovalChoice(event: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey' | 'repeat'>, permission: PermissionRequest | null | undefined, { empty, shownForMs, moved = false }: { empty: boolean; shownForMs: number; /** The window opened this conversation by itself, for this request. */ moved?: boolean }): string | null {
  if (!permission || !empty || event.repeat || event.altKey || event.shiftKey || !(event.ctrlKey || event.metaKey) || shownForMs < (moved ? MOVED_APPROVAL_KEY_GUARD_MS : APPROVAL_KEY_GUARD_MS)) return null
  if (permission.kind === 'proposal' || permission.kind === 'question') return null
  const { allow, deny } = approvalChoices(permission.choices ?? [])
  return event.key === 'Enter' ? allow : event.key === 'Backspace' ? deny : null
}
