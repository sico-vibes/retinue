// Owner, 14 December 2026: a conversation is read for the prompt and the final reply. Status notes (a retry, a
// reconnect, an empty turn, a context reset) and error cards between them clutter it. One alone stays as it is;
// two or more in a row fold into one thin divider that opens to show them. An error the agent recovered from (a
// reply came after it) folds even when it is alone. The newest error that still needs the owner stays in view.

type Item = { kind: string; id: string; value?: Record<string, unknown>; activity?: Record<string, unknown>; activityKind?: string }

export type NoticeRun = { id: string; ids: string[]; notes: number; errors: number; resolved: number }
export type NoticeRuns = { byStart: Map<string, NoticeRun>; member: Map<string, NoticeRun>; recovered: Set<string> }

/** Notice kinds that report on the conversation rather than carry its content. */
const STATUS_NOTICE_KINDS = new Set(['auto_retry', 'auto_resend', 'auto_continue', 'watchdog_continuation', 'empty_turn', 'usage_limit', 'quota_reset', 'overloaded', 'error', 'permission_expired', 'queue_late', 'queue_stale_discarded', 'background_work', 'reconnect', 'resume', 'provider_restart'])
/** Retinue's own messages sent on the owner's behalf, shown as chips. */
const STATUS_USER_KINDS = new Set(['auto_retry', 'auto_resend', 'auto_continue', 'watchdog_continuation', 'empty_turn_continuation'])
/** "Please continue" sent by Retinue itself: a retry, or picking up after a usage limit, a restart or a crash. Never the owner's words. */
export const isAutoContinue = (kind: unknown) => kind === 'auto_retry' || kind === 'watchdog_continuation'
/** Notices that are content in their own right: work handed out, a bot hired, a pull request, a picture. */
const CONTENT_NOTICE_KINDS = new Set(['delegation', 'blob_created', 'pull_request', 'proposal', 'generated_image', 'generated_media', 'image'])
const RELAY_KINDS = new Set(['blob_reply', 'blob_update', 'blob_message', 'delegation', 'auto_retry', 'watchdog_continuation', 'empty_turn_continuation'])

const metaKind = (item: Item) => {
  const meta = item.value?.meta
  return meta && typeof meta === 'object' ? String((meta as Record<string, unknown>).kind ?? '') : ''
}

const isErrorCard = (item: Item) => item.kind === 'activity' && item.activityKind === 'turn' && item.activity?.state !== 'cancelled'

const isStatusNote = (item: Item) => {
  if (item.kind !== 'message') return false
  const role = String(item.value?.role ?? '')
  const kind = metaKind(item)
  if (role === 'user') return STATUS_USER_KINDS.has(kind)
  if (role !== 'notice') return false
  if (CONTENT_NOTICE_KINDS.has(kind)) return false
  const meta = item.value?.meta as Record<string, unknown> | undefined
  if (meta && (meta.mediaId || meta.imageId || meta.attachmentId)) return false
  return kind === '' || STATUS_NOTICE_KINDS.has(kind)
}

const isReply = (item: Item) => item.kind === 'message' && item.value?.role === 'assistant' && !RELAY_KINDS.has(metaKind(item))

/**
 * Which status items fold, from `start` on. `keep` names items the owner may need to act on (the newest stop, the
 * latest usage limit): while no reply has come after one, it stays in view and breaks the run. A run folds when it
 * holds two or more items, or an error the agent recovered from.
 */
export function noticeRuns(items: Item[], start = 0, keep: ReadonlySet<string> = new Set()): NoticeRuns {
  const byStart = new Map<string, NoticeRun>()
  const member = new Map<string, NoticeRun>()
  const recovered = new Set<string>()
  // An error is resolved when a reply follows it anywhere later in the conversation.
  const replyAfter: boolean[] = new Array(items.length).fill(false)
  for (let index = items.length - 2, seen = false; index >= 0; index -= 1) {
    if (isReply(items[index + 1]!)) seen = true
    replyAfter[index] = seen
  }
  let run: Item[] = []
  let runIndexes: number[] = []
  const close = () => {
    if (run.length === 0) return
    const errors = run.filter(isErrorCard).length
    const resolved = runIndexes.filter((index) => isErrorCard(items[index]!) && replyAfter[index]).length
    if (run.length >= 2 || resolved > 0) {
      const entry: NoticeRun = { id: run[0]!.id, ids: run.map((item) => item.id), notes: run.length - errors, errors, resolved }
      byStart.set(entry.id, entry)
      for (const item of run) member.set(item.id, entry)
    }
    run = []
    runIndexes = []
  }
  for (let index = Math.max(0, start); index < items.length; index += 1) {
    const item = items[index]!
    if (isErrorCard(item) && replyAfter[index]) recovered.add(item.id)
    const status = !(keep.has(item.id) && !replyAfter[index]) && (isStatusNote(item) || isErrorCard(item))
    if (status) { run.push(item); runIndexes.push(index) } else close()
  }
  close()
  return { byStart, member, recovered }
}

/** The divider's words: what folded, in the owner's terms. */
export function describeRun(run: NoticeRun): string {
  const parts: string[] = []
  const open = run.errors - run.resolved
  if (run.resolved > 0) parts.push(run.resolved === 1 ? '1 error, recovered' : `${run.resolved} errors, recovered`)
  if (open > 0) parts.push(open === 1 ? '1 error' : `${open} errors`)
  if (run.notes > 0) parts.push(run.notes === 1 ? '1 status update' : `${run.notes} status updates`)
  return parts.join(' · ')
}
