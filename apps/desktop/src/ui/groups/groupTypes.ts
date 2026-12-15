// Groups (14 December 2026): the shapes the daemon's `group.*` methods return (docs/ipc-contract.md, Groups), and the
// one rule both the composer chip and the daemon apply to a message: who it goes to.

export interface GroupMember {
  agentId: string
  name: string
  role?: string | null
  archived: boolean
  lead: boolean
  addedAt: string
  /** `group.get` only: the member's own conversation for this group, once it has been woken. */
  conversationId?: string | null
  /** `group.get` only: the live state of that conversation, `queued` while a wave turn waits, `idle` before the first wake. */
  state?: string | null
}

export interface GroupSummary {
  id: string
  name: string
  projectId: string
  projectName?: string | null
  preset?: string | null
  leadAgentId: string | null
  archived: boolean
  createdAt: string
  members: GroupMember[]
}

export interface GroupMessage {
  seq: number
  id: string
  groupId: string
  authorKind: 'owner' | 'agent' | 'system'
  agentId?: string | null
  agentName?: string | null
  text: string
  mentions?: string[]
  createdAt: string
  memberSessionId?: string | null
  turnId?: string | null
}

export interface GroupWoken { agentId: string; name: string; conversationId?: string | null; state: 'started' | 'queued' | 'unavailable'; error?: string | null }
export interface GroupSendResult { message: GroupMessage; systemMessages?: GroupMessage[]; woken?: GroupWoken[] }

export type Audience =
  | { kind: 'everyone'; ids: string[] }
  | { kind: 'mention'; ids: string[]; outsiders: string[]; unknown: string[] }
  | { kind: 'lead'; ids: string[] }
  | { kind: 'nolead'; ids: [] }

const escape = (value: string) => value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')

/**
 * Who a message goes to, as the daemon decides it: `@everyone` wakes every member who is not archived; an `@Name` of a
 * member (case-insensitive, whole word, longest name first, never inside an email address) wakes that member; with no
 * mention, the lead answers. `hired` are every employee's names, so a name of someone outside the group can be told apart
 * from a name nobody has.
 */
export function audienceFor(text: string, group: GroupSummary, hired: { id: string; name: string }[]): Audience {
  const active = group.members.filter((member) => !member.archived)
  if (/(^|[^\w@.])@everyone\b/i.test(text)) return { kind: 'everyone', ids: active.map((member) => member.agentId) }
  const people = [...hired].sort((a, b) => b.name.length - a.name.length)
  const ids: string[] = []
  const outsiders: string[] = []
  let rest = text
  for (const person of people) {
    const pattern = new RegExp(`(^|[^\\w@.])@${escape(person.name)}(?![\\w])`, 'i')
    if (!pattern.test(rest)) continue
    rest = rest.replace(new RegExp(`@${escape(person.name)}`, 'ig'), ' ')
    if (active.some((member) => member.agentId === person.id)) { if (!ids.includes(person.id)) ids.push(person.id) }
    else if (!outsiders.includes(person.id)) outsiders.push(person.id)
  }
  const unknown = [...rest.matchAll(/(?:^|[^\w@.])@([A-Za-z][\w-]*)/g)].map((match) => match[1]!).filter((name) => name.toLowerCase() !== 'everyone')
  if (ids.length || outsiders.length || unknown.length) return { kind: 'mention', ids, outsiders, unknown }
  const lead = active.find((member) => member.agentId === group.leadAgentId)
  return lead ? { kind: 'lead', ids: [lead.agentId] } : { kind: 'nolead', ids: [] }
}

/** A member is busy while its group conversation runs or waits for a slot. */
export const memberBusy = (member: GroupMember) => ['starting', 'working', 'waiting_permission', 'cancelling', 'queued'].includes(member.state ?? '')
