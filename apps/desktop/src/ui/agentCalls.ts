// What an outside agent did, in words (22 December 2026). The daemon stores the action's name, the client, the outcome
// and the time, never what a call was about, so these lines say no more than that.
export type AgentCall = { id: string; at: string; client: string; action: string; outcome: 'ok' | 'refused' | 'error'; durationMs: number | null }

/** The agent's own name, as people know it. An unknown client keeps the name it gave. */
export function agentName(client: string): string {
  const known = ([[/^(?:claude[-_ ]?code|cc)\b/i, 'Claude Code'], [/^codex\b/i, 'Codex'], [/^opencode\b/i, 'OpenCode'], [/^grok\b/i, 'Grok Build']] as const).find(([name]) => name.test(client))
  return known?.[1] ?? (client.trim() || 'An agent')
}

/** Accepts only well-formed rows; anything else is dropped. */
export function normalizeAgentCalls(raw: unknown): AgentCall[] {
  const list = (raw as { entries?: unknown } | null)?.entries
  if (!Array.isArray(list)) return []
  return list.flatMap((item, index): AgentCall[] => {
    if (!item || typeof item !== 'object') return []
    const row = item as Record<string, unknown>
    if (typeof row.at !== 'string' || typeof row.client !== 'string' || typeof row.action !== 'string' || !row.action) return []
    return [{ id: String(row.id ?? `${row.at}-${index}`), at: row.at, client: row.client, action: row.action, outcome: row.outcome === 'ok' || row.outcome === 'refused' ? row.outcome : 'error', durationMs: typeof row.durationMs === 'number' ? row.durationMs : null }]
  })
}

const READS = new Set(['get', 'list', 'read', 'search', 'find', 'status', 'wait', 'describe', 'show', 'check', 'look', 'preview', 'usage', 'snapshot', 'replay', 'health', 'activity', 'overview'])
const PAST: Record<string, string> = {
  add: 'added', approve: 'approved', archive: 'archived', cancel: 'stopped', close: 'closed', create: 'created', delete: 'deleted', duplicate: 'copied', edit: 'changed', install: 'installed',
  interrupt: 'stopped', link: 'linked', move: 'moved', pause: 'paused', pin: 'pinned', remove: 'removed', rename: 'renamed', reorder: 'reordered', restore: 'restored', resume: 'resumed', run: 'ran', save: 'saved',
  send: 'sent', set: 'changed', start: 'started', stop: 'stopped', toggle: 'changed', unarchive: 'restored', update: 'changed',
  find: 'searched', get: 'read', list: 'listed', read: 'read', search: 'searched',
}
const THINGS: Record<string, [one: string, many: string]> = {
  agent: ['an employee', 'employees'], bot: ['an employee', 'employees'], employee: ['an employee', 'employees'], conversation: ['a conversation', 'conversations'], session: ['a conversation', 'conversations'],
  message: ['a message', 'messages'], project: ['a project', 'projects'], group: ['a group', 'groups'], task: ['a task', 'tasks'], automation: ['a schedule', 'schedules'], schedule: ['a schedule', 'schedules'],
  setting: ['a setting', 'settings'], skill: ['a skill', 'skills'], memory: ['a memory note', 'memory notes'], turn: ['a turn', 'turns'], file: ['a file', 'files'], connector: ['a connector', 'connectors'],
}
const wordsOf = (action: string) => action.replace(/([a-z])([A-Z])/g, '$1_$2').toLowerCase().split(/[^a-z]+/).filter(Boolean)
function thingOf(word: string | undefined): string | null {
  if (!word) return null
  if (THINGS[word]) return THINGS[word]![0]
  const one = word.replace(/s$/, '')
  return word.endsWith('s') && THINGS[one] ? THINGS[one]![1] : null
}

/** Whether the action's own name says it only looks. */
export function onlyReads(action: string): boolean { return wordsOf(action).some((word) => READS.has(word)) }

/** `archive_bot` and `agent.archive` both read "archived an employee"; a name with no plain words is shown as it is. */
export function describeAction(action: string): string {
  const words = wordsOf(action)
  if (words.length === 2) {
    const [first, second] = words as [string, string]
    if (PAST[first] && thingOf(second)) return `${PAST[first]} ${thingOf(second)}`
    if (PAST[second] && thingOf(first)) return `${PAST[second]} ${thingOf(first)}`
  }
  return `used ${action}`
}

/** The whole line, with what came of it. */
export function callLine(call: AgentCall, client: string): string {
  if (call.outcome === 'refused') return `${client} was refused: ${call.action}`
  if (call.outcome === 'error') return `${client} tried ${call.action}, and it failed`
  return `${client} ${describeAction(call.action)}`
}
