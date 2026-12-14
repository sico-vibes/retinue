export type ConversationNotification = { state: 'completed' | 'failed' | 'approval'; body: (title: string, ask?: string) => string }

export function notificationForTransition(previous: string | null | undefined, next: string | null | undefined): ConversationNotification | null {
  if (previous == null) return null
  const prior = (previous ?? '').toLowerCase()
  const state = (next ?? '').toLowerCase()
  if (state === 'completed' && prior !== 'completed') return { state: 'completed', body: (title) => `Finished: ${title}` }
  if ((state === 'error' || state === 'failed') && prior !== state) return { state: 'failed', body: (title) => `Failed: ${title}` }
  if (state === 'waiting_permission' && prior !== 'waiting_permission') return { state: 'approval', body: (title, ask) => ask ? `${title} asks: ${ask}` : `Needs your approval: ${title}` }
  return null
}

export type NotificationLevel = 'all' | 'input' | 'muted'

/** A blob's level decides which transitions may notify: everything, only approvals/questions, or nothing. */
export function notificationAllowed(level: NotificationLevel | null | undefined, state: ConversationNotification['state']): boolean {
  if (level === 'muted') return false
  if (level === 'input') return state === 'approval'
  return true
}

/** What a pending request asks, in a few words for a toast (OpenCode #65325): the question, the rule sentence, the title or the command. */
export function describeAsk(permission: { kind?: string | null; title?: string; command?: string; rememberLabel?: string | null; questions?: Array<{ question?: string }> | null } | null | undefined): string | undefined {
  if (!permission) return undefined
  const question = permission.kind === 'question' ? permission.questions?.find((item) => typeof item?.question === 'string' && item.question.trim())?.question : undefined
  const raw = question ?? permission.rememberLabel ?? permission.title ?? (permission.command ? `Run ${permission.command}` : undefined)
  const text = raw?.replace(/\s+/g, ' ').trim()
  if (!text) return undefined
  return text.length > 110 ? `${text.slice(0, 107)}…` : text
}
