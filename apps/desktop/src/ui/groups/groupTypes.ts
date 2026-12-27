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
  /** `group.list` only: when a member last wrote in the thread. */
  lastReplyAt?: string | null
}

/** Where one asked member stands with a message (23 December 2026). `seenAt` is when its turn was given the message. */
export interface GroupReceipt { messageId: string; agentId: string; state: 'queued' | 'working' | 'replied' | 'passed' | 'failed' | 'stopped' | 'interrupted'; turnId?: string | null; seenAt?: string | null }
export interface GroupReaction { authorKind: 'owner' | 'agent'; agentId?: string | null; emoji: string }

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
  receipts?: GroupReceipt[]
  reactions?: GroupReaction[]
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

/** The owner's message a member's failed turn was answering, readdressed to that member alone; null when it cannot be
 *  told (another member asked, or the message is on an earlier page). Other names stay, without their @, so nobody else wakes. */
export function retryText(failure: GroupMessage, messages: readonly GroupMessage[], group: GroupSummary, hired: { id: string; name: string }[]): string | null {
  const member = group.members.find((item) => !item.archived && !!item.conversationId && item.conversationId === failure.memberSessionId)
  if (!member) return null
  const before = messages.filter((item) => item.seq < failure.seq && item.authorKind !== 'system').reverse()
  const asked = before.find((item) => (audienceFor(item.text, group, hired).ids as string[]).includes(member.agentId) && (item.authorKind === 'owner' || mentionRanges(item.text, [member.name]).length > 0))
  if (!asked || asked.authorKind !== 'owner') return null
  const ranges = mentionRanges(asked.text, hired.map((person) => person.name))
  const starts = new Set(ranges.map(([start]) => start))
  const chars = [...asked.text]
  let from = 0
  for (const [start, end] of ranges) { if (chars.slice(from, start).join('').trim()) break; from = end }
  return `@${member.name} ${chars.flatMap((char, index) => index < from || starts.has(index) ? [] : [char]).join('').trim()}`
}

const list = (names: string[]) => names.length < 2 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`
const waiting = (receipt: GroupReceipt) => receipt.state === 'queued' || receipt.state === 'working'

/** Who has seen a message, in words, and what happened to those who will not answer it. An answer, a failure and a
 *  reaction each show in the thread by themselves, so they are not said again here. */
export function receiptLine(message: Pick<GroupMessage, 'receipts' | 'reactions'>, nameOf: (id: string) => string): { open: boolean; seen: string; notes: string[] } {
  const receipts = message.receipts ?? []
  const seen = receipts.filter((receipt) => receipt.seenAt)
  const names = (state: GroupReceipt['state']) => receipts.filter((receipt) => receipt.state === state && !message.reactions?.some((reaction) => reaction.agentId === receipt.agentId)).map((receipt) => nameOf(receipt.agentId))
  const passed = names('passed'), stopped = names('stopped')
  return {
    open: receipts.some(waiting),
    seen: !receipts.length ? '' : !seen.length ? 'Not seen yet' : seen.length < receipts.length ? `Seen by ${seen.length} of ${receipts.length}` : seen.length > 2 ? 'Seen by everyone asked' : `Seen by ${list(seen.map((receipt) => nameOf(receipt.agentId)))}`,
    notes: [...(passed.length ? [`${list(passed)} had nothing to add`] : []), ...(stopped.length ? [`${list(stopped)} ${stopped.length === 1 ? 'was' : 'were'} stopped`] : [])],
  }
}

/** One pill for each different reaction, in the order they arrived. */
export function reactionPills(reactions: readonly GroupReaction[] | undefined, nameOf: (id: string) => string): { emoji: string; mine: boolean; names: string[] }[] {
  const pills: { emoji: string; mine: boolean; names: string[] }[] = []
  for (const reaction of reactions ?? []) {
    let pill = pills.find((item) => item.emoji === reaction.emoji)
    if (!pill) { pill = { emoji: reaction.emoji, mine: false, names: [] }; pills.push(pill) }
    if (reaction.authorKind === 'owner') { pill.mine = true; pill.names.unshift('You') } else pill.names.push(nameOf(reaction.agentId ?? ''))
  }
  return pills
}

/** "Mira is working", "Wu is next": what each member with something to do is at, in the order the slots free up. A
 *  member held by its usage limit or a retry shows only while the group waits for it (`asked`). */
export function presenceOf(members: readonly GroupMember[], asked: ReadonlySet<string> = new Set()): { member: GroupMember; text: string; needsYou: boolean; working: boolean }[] {
  const busy = members.filter(memberBusy)
  const running = busy.filter((member) => member.state !== 'queued'), queued = busy.filter((member) => member.state === 'queued')
  const held = members.filter((member) => asked.has(member.agentId) && ['limited', 'retrying'].includes(member.state ?? ''))
  const words: Record<string, string> = { starting: 'is starting', working: 'is working', waiting_permission: 'needs you', cancelling: 'is stopping', limited: 'is waiting for its usage limit', retrying: 'will try again by itself' }
  return [
    ...running.map((member) => ({ member, text: words[member.state!]!, needsYou: member.state === 'waiting_permission', working: member.state === 'working' || member.state === 'starting' })),
    ...queued.map((member, index) => ({ member, text: index === 0 ? 'is next' : 'is waiting', needsYou: false, working: false })),
    ...held.map((member) => ({ member, text: words[member.state!]!, needsYou: false, working: false })),
  ]
}

/** A working line's words after a name: "is running npm test", or "is working: 3 files left" when they are not a doing word. */
export function doingAfterName(label: string, name: string): string {
  if (label === `${name} is working`) return 'is working'
  return /^\p{L}+ing\b/u.test(label) ? `is ${label[0]!.toLowerCase()}${label.slice(1)}` : `is working: ${label}`
}
