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
  | { kind: 'everyone'; ids: string[]; outsiders?: string[]; unknown?: string[] }
  | { kind: 'mention'; ids: string[]; outsiders: string[]; unknown: string[]; archived?: string[] }
  | { kind: 'lead'; ids: string[] }
  | { kind: 'nolead'; ids: [] }

/** A letter or digit in any script, as Rust's `char::is_alphanumeric`. */
const alnum = (char: string | undefined) => !!char && /[\p{L}\p{N}]/u.test(char)
const wordChar = (char: string | undefined) => alnum(char) || char === '_'
const startsWithIgnoreCase = (rest: string[], word: string[]) => rest.length >= word.length && word.every((char, index) => rest[index]!.toLowerCase() === char.toLowerCase())

/**
 * Who a message goes to, by the same rule as the daemon's `groups::parse_mentions` (crates/retinue-daemon/src/groups.rs),
 * so the chip under the composer never promises what the daemon will not do:
 * - an `@` right after a letter, digit, `.`, `_`, `%`, `+` or `-` is not a mention (emails, `me+@x`);
 * - `@everyone` is reserved and must not run on into a letter, digit or `_`;
 * - every hired name, archived ones included, is tried longest first (a member wins a tie), case-insensitively, and must end at a character that is not a letter, digit
 *   or `_`; a member is woken, anyone else hired is "not in this group";
 * - any other `@token` (letters, digits, `_`, `-`) is an unknown name, listed once whatever its case.
 * `@everyone` wakes every member who is not archived; named members are woken; with no mention at all the lead answers;
 * a message that names only outsiders or unknown names wakes nobody. Groups edge cases: docs/research/groups-2026-12-14/edge-cases.md.
 */
export function audienceFor(text: string, group: GroupSummary, hired: { id: string; name: string }[]): Audience {
  const active = group.members.filter((member) => !member.archived)
  const isMember = (id: string) => active.some((member) => member.agentId === id)
  const isArchivedMember = (id: string) => group.members.some((member) => member.agentId === id && member.archived)
  const names = hired.filter((person) => person.name.trim()).map((person) => ({ id: person.id, chars: [...person.name.trim()] })).sort((a, b) => b.chars.length - a.chars.length || Number(isMember(b.id)) - Number(isMember(a.id)))
  const chars = [...text]
  const ids: string[] = []
  const outsiders: string[] = []
  const unknown: string[] = []
  const archived: string[] = []
  let everyone = false
  const add = (list: string[], value: string) => { if (!list.includes(value)) list.push(value) }
  let i = 0
  while (i < chars.length) {
    if (chars[i] !== '@') { i += 1; continue }
    const before = chars[i - 1]
    if (i > 0 && (alnum(before) || '._%+-'.includes(before!))) { i += 1; continue }
    const rest = chars.slice(i + 1)
    if (startsWithIgnoreCase(rest, [...'everyone']) && !wordChar(rest[8])) { everyone = true; i += 9; continue }
    const named = names.find((person) => startsWithIgnoreCase(rest, person.chars) && !wordChar(rest[person.chars.length]))
    if (named) { add(isMember(named.id) ? ids : isArchivedMember(named.id) ? archived : outsiders, named.id); i += 1 + named.chars.length; continue }
    let end = 0
    while (end < rest.length && (wordChar(rest[end]) || rest[end] === '-')) end += 1
    if (end === 0) { i += 1; continue }
    const token = rest.slice(0, end).join('')
    if (!unknown.some((name) => name.toLowerCase() === token.toLowerCase())) unknown.push(token)
    i += 1 + end
  }
  if (everyone) return { kind: 'everyone', ids: active.map((member) => member.agentId), ...(outsiders.length ? { outsiders } : {}), ...(unknown.length ? { unknown } : {}) }
  if (ids.length || outsiders.length || unknown.length || archived.length) return { kind: 'mention', ids, outsiders, unknown, ...(archived.length ? { archived } : {}) }
  const lead = active.find((member) => member.agentId === group.leadAgentId)
  return lead ? { kind: 'lead', ids: [lead.agentId] } : { kind: 'nolead', ids: [] }
}

/** A member is busy while its group conversation runs or waits for a slot. */
export const memberBusy = (member: GroupMember) => ['starting', 'working', 'waiting_permission', 'cancelling', 'queued'].includes(member.state ?? '')

/** Where `@everyone` and the given names are mentioned in a message, by the same boundaries as `audienceFor`, so a
 *  bubble never highlights `@Ada` inside `user@Ada.com` or only the first word of `@Ada Lovelace`. */
export function mentionRanges(text: string, names: string[]): [number, number][] {
  const candidates = names.filter((name) => name.trim()).map((name) => [...name.trim()]).sort((a, b) => b.length - a.length)
  const chars = [...text]
  const ranges: [number, number][] = []
  let i = 0
  while (i < chars.length) {
    if (chars[i] !== '@') { i += 1; continue }
    const before = chars[i - 1]
    if (i > 0 && (alnum(before) || '._%+-'.includes(before!))) { i += 1; continue }
    const rest = chars.slice(i + 1)
    const word = startsWithIgnoreCase(rest, [...'everyone']) && !wordChar(rest[8]) ? 8 : candidates.find((name) => startsWithIgnoreCase(rest, name) && !wordChar(rest[name.length]))?.length
    if (word === undefined) { i += 1; continue }
    ranges.push([i, i + 1 + word])
    i += 1 + word
  }
  return ranges
}
