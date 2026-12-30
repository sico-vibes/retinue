import type { JsonRecord, Session } from '../types'
import { friendlyError } from './errorCopy'
import { isAutoContinue } from './noticeGroups'

export type ConversationItem = { kind: 'message' | 'activity'; id: string; value?: JsonRecord; activity?: JsonRecord; activityKind?: 'tool' | 'file' | 'turn'; children?: ConversationItem[] }
export type ActivityGroup = {
  kind: 'activity-group'; id: string; turnId: string | null; items: ConversationItem[]
  subagents?: number; commands: number; tools: number; searches: number; files: number; failed: number; runningTitle: string | null
}
export type GroupedConversationItem = ConversationItem | ActivityGroup

/** Phase 8: a row where a provider's CLI started its own sub-agent. */
export function isSubagentItem(item: ConversationItem): boolean {
  const detail = item.activity?.detail
  return Boolean(detail && typeof detail === 'object' && (detail as JsonRecord).subagent)
}

/** Phase 8: the steps a provider's own sub-agent took, under the row that started it. A step whose parent isn't there stays visible at the top. */
export function nestSubagentSteps(tools: readonly JsonRecord[]): { top: JsonRecord[]; children: Map<string, JsonRecord[]> } {
  const ids = new Set(tools.map((tool) => String(tool.id ?? '')))
  const children = new Map<string, JsonRecord[]>()
  const top: JsonRecord[] = []
  for (const tool of tools) {
    const parent = typeof tool.parentToolCallId === 'string' ? tool.parentToolCallId : ''
    if (parent && ids.has(parent) && parent !== tool.id) children.set(parent, [...(children.get(parent) ?? []), tool])
    else top.push(tool)
  }
  return { top, children }
}

/** A sub-agent row's output, without the lines the CLI writes for its own use, which aren't the sub-agent's words. */
export function subagentOutput(output: string): string {
  const internal = /^(Async agent launched successfully|agentId: |The agent is working in the background|Do not duplicate|output_file: |Do NOT Read|If the user asks)/
  return output.split(/\r?\n/).filter((line) => !internal.test(line)).join('\n').trim()
}

/** Provider steps that are not user-facing activity (reasoning carries no visible content). */
const HIDDEN_TOOL_KINDS = new Set(['reasoning'])
const HIDDEN_MESSAGE_ROLES = new Set(['thinking', 'reasoning'])
const COMMAND_KINDS = new Set(['commandexecution', 'exec', 'execute', 'shell', 'bash', 'command', 'terminal'])
const SEARCH_KINDS = new Set(['websearch', 'search', 'web_search', 'fetch', 'webfetch'])
const READ_KINDS = new Set(['read', 'imageview', 'notebook_read', 'notebookread', 'list', 'ls'])
const EDIT_KINDS = new Set(['edit', 'write', 'file_edit', 'file_write', 'filechange', 'notebookedit'])

/** Stored inputs can be objects, JSON text, or clipped JSON from older turns. */
export function activityInput(item: ConversationItem): JsonRecord {
  const detail = item.activity?.detail as JsonRecord | undefined
  let input = detail?.input ?? detail?.arguments
  if (typeof input === 'string') { try { input = JSON.parse(input) } catch { return {} } }
  return input && typeof input === 'object' && !Array.isArray(input) ? input as JsonRecord : {}
}

export function activityToolName(item: ConversationItem): string {
  const detail = item.activity?.detail as JsonRecord | undefined
  return String(detail?.tool ?? item.activity?.kind ?? detail?.kind ?? '').split(' · ').pop()!.toLowerCase()
}

type Ordered = ConversationItem & { sequence: number | null; timestamp: number | null; tie: number; turnId: string | null }

function orderOf(value: JsonRecord) {
  const sequence = Number(value.sequence)
  const time = Date.parse(String(value.createdAt ?? value.startedAt ?? value.completedAt ?? value.updatedAt ?? value.timestamp ?? ''))
  return { sequence: Number.isFinite(sequence) && sequence > 0 ? sequence : null, timestamp: Number.isFinite(time) ? time : null }
}

const turnOf = (value: JsonRecord): string | null => typeof value.turnId === 'string' && value.turnId ? value.turnId : null
const isErrorMessage = (message: JsonRecord) => message.role === 'error' || message.kind === 'error'

export function turnStopCopy(activity: JsonRecord) {
  const error = activity.error as JsonRecord | undefined
  const firstText = (...values: unknown[]) => values.find((value): value is string => typeof value === 'string' && !!value.trim())?.trim()
  const code = firstText(activity.failureClass, error?.code)
  const message = firstText(activity.failureMessage, activity.message, error?.message, activity.summary)
  const parts = message?.split(/\r?\n/, 2) ?? []
  const diagnostic = firstText(activity.detail, error?.detail, parts[1])
  const friendly = friendlyError({ code, message: [message, diagnostic].filter(Boolean).join('\n') })
  const reason = diagnostic ?? firstText(parts[0], friendly.detail) ?? friendly.title
  return { ...friendly, reason }
}

export function latestTurnStop(session: Session) {
  return buildConversationItems(session).reverse().find((item) => item.activityKind === 'turn')
}

/** The original mixed ordering: one clock when timestamps exist, else sequence. */
function legacySort(items: Ordered[]) {
  const hasTimestamps = items.some((item) => item.timestamp !== null)
  return [...items].sort((left, right) => {
    // Sequence counters and epoch timestamps have unrelated units. Use one
    // clock when available; sequence orders entries only when no timestamps exist.
    if (hasTimestamps) {
      if (left.timestamp !== null && right.timestamp !== null) return left.timestamp - right.timestamp || left.tie - right.tie
      if (left.timestamp !== null) return -1
      if (right.timestamp !== null) return 1
      return (left.sequence ?? 0) - (right.sequence ?? 0) || left.tie - right.tie
    }
    return (left.sequence ?? Number.MAX_SAFE_INTEGER) - (right.sequence ?? Number.MAX_SAFE_INTEGER) || left.tie - right.tie
  })
}

/**
 * The conversation in order. Messages follow the daemon's per-session
 * sequence, which is authoritative (live events may arrive without a
 * timestamp). A turn's tools and file changes sit right after that turn's
 * last message, so the summary reads under the reply it produced; older
 * records without a turn keep their position from the mixed ordering.
 */
const isContextNotice = (message: JsonRecord) => message.role === 'notice' && (message.meta as JsonRecord | undefined)?.kind === 'context_reset'

/**
 * A context divider only means something after the conversation has said
 * something: drop the ones before the first message, and any that repeat the
 * divider right before it word for word.
 */
export function withoutStaleContextNotices<T extends JsonRecord>(messages: readonly T[]): T[] {
  let spoken = false
  let lastNotice: string | null = null
  const out: T[] = []
  for (const message of messages) {
    if (isContextNotice(message)) {
      const text = String(message.content ?? message.text ?? '')
      if (!spoken || lastNotice === text) continue
      lastNotice = text
      out.push(message)
      continue
    }
    if (message.role === 'user' || message.role === 'assistant') { spoken = true; lastNotice = null }
    out.push(message)
  }
  return out
}

/** A stopped turn with no line of its own: a usage limit, or one the owner dismissed. */
const hiddenStop = (turn: JsonRecord) => isUsageLimitStop(turn) || (typeof turn.dismissedAt === 'string' && turn.dismissedAt !== '')

/** A usage limit is a wait, never a failed turn: one line above the message box shows it (owner, 21 and 29 December 2026). */
export function isUsageLimitStop(value: JsonRecord): boolean {
  const error = value.error as JsonRecord | undefined
  if (String(value.failureClass ?? value.code ?? error?.class ?? '').toLowerCase() === 'usage_limit') return true
  // Rows recorded before the class existed carry the limited retry decision instead.
  const decision = value.retryDecision as JsonRecord | undefined
  return !!decision && typeof decision === 'object' && decision.decision === 'limited'
}

/**
 * Notes that say nothing the owner needs any more (owner, 29 December 2026: "why we are getting so many of those grey
 * boxed text"): the coding agent's own start-up warnings, which Settings › Coding agents lists; every usage limit but the
 * last, and that one too while the line above the message box shows it; "picking up" beside the continuation itself; and
 * background steps once the conversation has moved on.
 */
function withoutSpentNotices(messages: JsonRecord[], limitShown: boolean): JsonRecord[] {
  const kindOf = (message: JsonRecord) => String((message.meta as JsonRecord | null | undefined)?.kind ?? '')
  const kept: JsonRecord[] = []
  let limited = limitShown, continued = false, spoken = false
  for (const message of [...messages].reverse()) {
    const role = String(message.role ?? '')
    const kind = kindOf(message)
    if (role === 'notice') {
      if ((message.meta as JsonRecord | null | undefined)?.noticeKind === 'config') continue
      if (kind === 'usage_limit') { if (limited) continue; limited = true }
      if (kind === 'watchdog_continuation' && continued) continue
      if (kind === 'background_work' && spoken) continue
    } else if (role === 'user' && isAutoContinue(kind)) continued = true
    else if (role === 'user' || role === 'assistant') { spoken = true; continued = false; if (role === 'user') limited = false }
    kept.push(message)
  }
  return kept.reverse()
}

/** `limitShown`: a line outside the transcript already says this conversation is at its usage limit. */
export function buildConversationItems(session: Session, { limitShown = false }: { limitShown?: boolean } = {}): ConversationItem[] {
  const all = session.messages ?? session.turns?.flatMap((turn) => Array.isArray(turn.messages) ? turn.messages as JsonRecord[] : []) ?? session.events ?? []
  // A model's private reasoning (OpenCode stores it as a 'thinking' message) is not part of the conversation.
  const messages = withoutSpentNotices(withoutStaleContextNotices(all.filter((message) => !HIDDEN_MESSAGE_ROLES.has(String(message.role ?? '').toLowerCase()))), limitShown)
  const turns = session.turns ?? []
  const errorTurnIds = new Set<string>()
  const messageItems: Ordered[] = messages.flatMap((message, index): Ordered[] => {
    const id = `message:${String(message.id ?? `${message.turnId ?? ''}:${message.role ?? ''}:${index}`)}`
    const order = { ...orderOf(message), tie: index, turnId: turnOf(message) }
    if (!isErrorMessage(message)) return [{ kind: 'message', id, value: message, ...order }]
    // The conversation reader also exposes synthesized errors as <turn id>-error.
    const turn = turns.find((entry) => order.turnId ? entry.id === order.turnId : `${entry.id}-error` === message.id)
    const turnId = typeof turn?.id === 'string' ? turn.id : order.turnId
    if (turnId) errorTurnIds.add(turnId)
    const activity: JsonRecord = { ...turn, id: turnId, state: 'error', failureClass: turn?.failureClass ?? message.code, failureMessage: message.text ?? message.content ?? turn?.failureMessage, createdAt: message.createdAt }
    if (hiddenStop(activity)) return []
    return [{ kind: 'activity', id, activityKind: 'turn', activity, ...order, turnId }]
  })
  // A bounded conversation read sends a settled tool row's preview instead of its
  // body (December 2026). The preview stands in as the row's detail, so every
  // reader of `detail` (sub-agent grouping, the tool name, its category and input)
  // sees what the collapsed row needs; `detailOmitted` still tells the row to fetch
  // the body when it opens.
  const tools = (session.tools ?? []).map((tool) => tool.detail === undefined && tool.detailPreview && typeof tool.detailPreview === 'object' ? { ...tool, detail: tool.detailPreview } : tool)
  const nested = nestSubagentSteps(tools.filter((tool) => !HIDDEN_TOOL_KINDS.has(String(tool.kind ?? '').toLowerCase())))
  const childItems = (id: unknown): ConversationItem[] | undefined => {
    const rows = nested.children.get(String(id ?? ''))
    return rows?.map((activity, index) => ({ kind: 'activity', id: `tool:${String(activity.id ?? index)}`, activity, activityKind: 'tool', children: childItems(activity.id) }))
  }
  const activities: Ordered[] = [
    ...nested.top.map((activity, index): Ordered => ({ kind: 'activity', id: `tool:${String(activity.id ?? `${activity.turnId ?? ''}:${index}`)}`, activity, activityKind: 'tool', children: childItems(activity.id), ...orderOf(activity), tie: 10_000 + index, turnId: turnOf(activity) })),
    ...(session.files ?? []).map((activity, index): Ordered => ({ kind: 'activity', id: `file:${String(activity.id ?? activity.path ?? index)}`, activity, activityKind: 'file', ...orderOf(activity), tie: 20_000 + index, turnId: turnOf(activity) })),
    ...turns.filter((turn) => !errorTurnIds.has(String(turn.id)) && !hiddenStop(turn) && ['error', 'failed', 'cancelled'].includes(String(turn.state))).map((turn, index): Ordered => ({ kind: 'activity', id: `turn-error:${String(turn.id ?? index)}`, activity: turn, activityKind: 'turn', ...orderOf({ ...turn, createdAt: turn.completedAt ?? turn.createdAt }), tie: 30_000 + index, turnId: typeof turn.id === 'string' ? turn.id : null })),
  ]
  const ordered = messageItems.length > 0 && messageItems.every((item) => item.sequence !== null)
    ? [...messageItems].sort((left, right) => left.sequence! - right.sequence! || left.tie - right.tie)
    : legacySort(messageItems)
  const known = new Set(ordered.map((item) => item.turnId).filter(Boolean))
  const lastOfTurn = new Map<string, string>()
  for (const item of ordered) if (item.turnId) lastOfTurn.set(item.turnId, item.id)
  // Activity without a turn (older records) keeps its place from the mixed ordering.
  const legacy = activities.filter((item) => !item.turnId || !known.has(item.turnId))
  const legacyAfter = new Map<string, Ordered[]>()
  const legacyLead: Ordered[] = []
  let previous: string | null = null
  for (const item of legacySort([...messageItems, ...legacy])) {
    if (item.kind === 'message' || item.activityKind === 'turn' && messageItems.includes(item)) { previous = item.id; continue }
    if (item.turnId && !known.has(item.turnId) && item.activityKind !== 'turn') continue
    if (previous) legacyAfter.set(previous, [...(legacyAfter.get(previous) ?? []), item])
    else legacyLead.push(item)
  }
  const byTurn = new Map<string, Ordered[]>()
  for (const item of activities) if (item.turnId && known.has(item.turnId)) byTurn.set(item.turnId, [...(byTurn.get(item.turnId) ?? []), item])
  const result: ConversationItem[] = [...legacyLead]
  for (const item of ordered) {
    result.push(item, ...(legacyAfter.get(item.id) ?? []))
    if (item.turnId && lastOfTurn.get(item.turnId) === item.id) result.push(...(byTurn.get(item.turnId) ?? []))
  }
  // Steps with no message yet go last. Terminal records already have a place above.
  result.push(...activities.filter((item) => item.activityKind !== 'turn' && item.turnId && !known.has(item.turnId)))
  return result.map(({ kind, id, value, activity, activityKind, children }) => ({ kind, id, value, activity, activityKind, children }))
}

export function activityCategory(item: ConversationItem): 'subagent' | 'command' | 'search' | 'read' | 'file' | 'tool' | 'turn' {
  if (item.activityKind === 'file') return 'file'
  if (item.activityKind === 'turn') return 'turn'
  if (isSubagentItem(item)) return 'subagent'
  const kind = String(item.activity?.kind ?? '').toLowerCase()
  const tool = activityToolName(item)
  // The tool or kind decides first; a bare `command` argument only counts when
  // the tool has no identity of its own (a generic or older row), so an MCP tool
  // that happens to take a `command` argument is not called a shell command.
  if (EDIT_KINDS.has(kind) || EDIT_KINDS.has(tool)) return 'file'
  if (COMMAND_KINDS.has(kind) || COMMAND_KINDS.has(tool)) return 'command'
  if (SEARCH_KINDS.has(kind) || SEARCH_KINDS.has(tool) || ['glob', 'grep'].includes(tool)) return 'search'
  if (READ_KINDS.has(kind) || READ_KINDS.has(tool)) return 'read'
  const dynamic = (value: string) => !value || value === 'other' || value === 'tool' || value === 'tool call'
  if (dynamic(kind) && dynamic(tool) && (typeof (item.activity?.detail as JsonRecord | undefined)?.command === 'string' || typeof activityInput(item).command === 'string')) return 'command'
  return 'tool'
}

const RUNNING_STATES = ['running', 'working', 'started', 'in_progress']
/** A step its turn left unfinished: the turn has ended, so it is no longer running, whatever its last report said. */
function settleStep(item: ConversationItem): ConversationItem {
  const state = String(item.activity?.state ?? item.activity?.status ?? '').toLowerCase()
  const children = item.children?.map(settleStep)
  if (!RUNNING_STATES.includes(state)) return children ? { ...item, children } : item
  return { ...item, ...(children ? { children } : {}), activity: { ...item.activity, state: 'stopped', status: 'stopped' } } as ConversationItem
}

/**
 * Each run of activity becomes one collapsible line; a failed turn stays on its own.
 * `live` says what is running now: false for nothing, true for a turn, or the running turn's id.
 * A step that still says "running" in a turn that has ended is shown as not finished, never as working.
 * Left out, every step is taken at its word.
 */
export function groupConversationActivity(items: ConversationItem[], live?: boolean | string): GroupedConversationItem[] {
  const output: GroupedConversationItem[] = []
  let lastActivity = -1
  items.forEach((entry, at) => { if (entry.kind === 'activity' && entry.activityKind !== 'turn') lastActivity = at })
  for (let index = 0; index < items.length;) {
    const item = items[index]
    if (item.kind !== 'activity' || item.activityKind === 'turn') {
      output.push(items[index++])
      continue
    }
    let end = index
    while (end < items.length && items[end].kind === 'activity' && items[end].activityKind !== 'turn') end += 1
    const groupTurn = items.slice(index, end).map((entry) => entry.activity?.turnId).find((value): value is string => typeof value === 'string') ?? null
    // While a turn runs, its steps are the newest ones; a turn id, when both sides have it, also proves it.
    const groupLive = live === undefined || (live !== false && (end - 1 === lastActivity || (typeof live === 'string' && groupTurn === live)))
    const activityItems = groupLive ? items.slice(index, end) : items.slice(index, end).map(settleStep)
    const categories = activityItems.map(activityCategory)
    // Filesystem searches stay in the existing summary's tool count. The
    // "searched the web" count is only for the existing web/search kinds.
    const fileSearch = (entry: ConversationItem) => ['glob', 'grep'].includes(activityToolName(entry))
    const failed = activityItems.filter((entry) => ['error', 'failed', 'rejected'].includes(String(entry.activity?.state ?? entry.activity?.status ?? '').toLowerCase())).length
    const running = activityItems.find((entry) => ['running', 'working', 'started'].includes(String(entry.activity?.state ?? entry.activity?.status ?? '').toLowerCase()))
    const title = running?.activity?.title ?? running?.activity?.command ?? running?.activity?.kind
    output.push({
      kind: 'activity-group',
      id: `activity-group:${activityItems[0].id}:${activityItems.at(-1)?.id}`,
      turnId: typeof activityItems[0].activity?.turnId === 'string' ? activityItems[0].activity.turnId : null,
      items: activityItems,
      subagents: categories.filter((category) => category === 'subagent').length,
      commands: categories.filter((category) => category === 'command').length,
      tools: categories.filter((category, index) => category === 'tool' || category === 'read' || (category === 'search' && fileSearch(activityItems[index]))).length,
      searches: categories.filter((category, index) => category === 'search' && !fileSearch(activityItems[index])).length,
      files: categories.filter((category) => category === 'file').length,
      failed,
      runningTitle: running ? String(title ?? 'Agent activity') : null,
    })
    index = end
  }
  return output
}

/** The summary's clauses one by one, so the line can give each its icon (owner, 3 December 2026). Same words and order as activitySummary. */
export function activityClauses(group: ActivityGroup): { kind: 'subagents' | 'commands' | 'tools' | 'searches' | 'files' | 'more' | 'steps'; text: string }[] {
  const plural = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`
  const clauses = ([
    ['subagents', group.subagents ? `started ${plural(group.subagents, 'sub-agent', 'sub-agents')}` : ''],
    ['commands', group.commands ? `ran ${plural(group.commands, 'command', 'commands')}` : ''],
    ['tools', group.tools ? `used ${plural(group.tools, 'tool', 'tools')}` : ''],
    ['searches', group.searches ? `searched the web${group.searches > 1 ? ` ${group.searches} times` : ''}` : ''],
    ['files', group.files ? `edited ${plural(group.files, 'file', 'files')}` : ''],
  ] as const).filter(([, text]) => text).map(([kind, text]) => ({ kind, text } as { kind: 'subagents' | 'commands' | 'tools' | 'searches' | 'files' | 'more' | 'steps'; text: string }))
  const shown: { kind: 'subagents' | 'commands' | 'tools' | 'searches' | 'files' | 'more' | 'steps'; text: string }[] = clauses.length > 3 ? [...clauses.slice(0, 3), { kind: 'more', text: `+${clauses.length - 3} more` }] : clauses
  if (!shown.length) return [{ kind: 'steps', text: plural(group.items.length, 'step', 'steps').replace(/^./, (c) => c.toUpperCase()) }]
  shown[0] = { ...shown[0], text: shown[0].text[0].toUpperCase() + shown[0].text.slice(1) }
  return shown
}

/** "Ran 3 commands · used 2 tools · searched the web · edited 1 file" */
export function activitySummary(group: ActivityGroup) {
  const plural = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`
  const clauses = [
    group.subagents ? `started ${plural(group.subagents, 'sub-agent', 'sub-agents')}` : '',
    group.commands ? `ran ${plural(group.commands, 'command', 'commands')}` : '',
    group.tools ? `used ${plural(group.tools, 'tool', 'tools')}` : '',
    group.searches ? `searched the web${group.searches > 1 ? ` ${group.searches} times` : ''}` : '',
    group.files ? `edited ${plural(group.files, 'file', 'files')}` : '',
  ].filter(Boolean)
  // At most three clauses, then a count (28 November 2026, after T3 Code): a long turn still reads at a glance.
  const line = (clauses.length > 3 ? [...clauses.slice(0, 3), `+${clauses.length - 3} more`] : clauses).join(' · ')
  return line ? `${line[0].toUpperCase()}${line.slice(1)}` : plural(group.items.length, 'step', 'steps')
}
