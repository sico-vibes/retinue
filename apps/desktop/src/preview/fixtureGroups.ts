// Preview-only groups (14 December 2026). It mimics the daemon's `group.*` contract (docs/ipc-contract.md, Groups) with
// in-memory data; it is not evidence of daemon behaviour. A woken member "works" for a few seconds, then its reply lands.
// Flags: `?groups=none` starts with no group, `?group-no-lead` seeds a group without a lead, `?group-busy` holds one in the
// middle of its work: seen, waiting, working and a reaction, with replies that came while the window was closed.
import { audienceFor, type GroupMember, type GroupMessage, type GroupReceipt, type GroupSummary } from '../ui/groups/groupTypes'
import { markRead } from '../ui/groups/groupRead'

type Notify = (type: string, payload: Record<string, unknown>) => void
type Fail = (code: string, message: string) => Error
type AgentLike = { id: string; name: string; description?: string; archived?: boolean }
type ProjectLike = { id: string; name: string; path?: string | null }
type Context = { agents: () => AgentLike[]; projects: () => ProjectLike[]; sessionOf: (agentId: string) => string | null; turn?: (agentId: string, id: string, state: 'working' | 'completed') => void }

const flags = new URLSearchParams(typeof location === 'undefined' ? '' : location.search)
const groups: GroupSummary[] = []
const threads = new Map<string, GroupMessage[]>()
const states = new Map<string, Map<string, { state: string; conversationId: string | null }>>()
let seq = 0
let seeded = false
const iso = (minutesAgo = 0) => new Date(Date.now() - minutesAgo * 60_000).toISOString()

const REPLIES = [
  'I would start with the row height: every row on one line, with the unread and working marks on the right.',
  'Two of the three peers put state on one line, and it scans faster. I can draft the change in a task copy.',
  'Nothing blocks this from my side. The tests that cover the list are in `ConversationsPanel.mounted.test.tsx`.',
  'Agreed. One risk: long project names wrap on narrow windows, so the mark needs a fixed slot.',
]

function post(groupId: string, message: Omit<GroupMessage, 'seq' | 'id' | 'groupId' | 'createdAt'> & { createdAt?: string }, notify?: Notify) {
  const entry: GroupMessage = { mentions: [], ...message, seq: ++seq, id: `gm-${seq}`, groupId, createdAt: message.createdAt ?? iso() }
  threads.get(groupId)!.push(entry)
  notify?.('group.message', { groupId, messageId: entry.id, authorKind: entry.authorKind, agentId: entry.agentId ?? null, createdAt: entry.createdAt })
  return entry
}

/** Where a member stands with a message, stored and told to the window as the daemon does. */
function receipt(groupId: string, message: GroupMessage, agentId: string, state: GroupReceipt['state'], notify?: Notify, turnId: string | null = null) {
  const before = message.receipts?.find((item) => item.agentId === agentId)
  const next: GroupReceipt = { messageId: message.id, agentId, state, turnId: turnId ?? before?.turnId ?? null, seenAt: before?.seenAt ?? (state === 'queued' ? null : iso()) }
  message.receipts = [...(message.receipts ?? []).filter((item) => item !== before), next]
  notify?.('group.receipt', { groupId, ...next })
}
function reaction(groupId: string, message: GroupMessage, agentId: string | null, emoji: string, on: boolean, notify?: Notify) {
  const entry = { authorKind: agentId ? 'agent' as const : 'owner' as const, agentId, emoji }
  message.reactions = [...(message.reactions ?? []).filter((item) => !(item.agentId === agentId && item.emoji === emoji)), ...(on ? [entry] : [])]
  notify?.('group.reaction', { groupId, messageId: message.id, ...entry, on })
}

function make(context: Context, name: string, project: ProjectLike, memberIds: string[], leadId: string | null, minutesAgo = 0): GroupSummary {
  const agents = context.agents()
  const group: GroupSummary = {
    id: `group-${groups.length + 1}`, name, projectId: project.id, projectName: project.name, preset: null, leadAgentId: leadId, archived: false, createdAt: iso(minutesAgo),
    members: memberIds.map((agentId) => { const agent = agents.find((item) => item.id === agentId); return { agentId, name: agent?.name ?? 'Employee', role: agent?.description || null, archived: false, lead: agentId === leadId, addedAt: iso(minutesAgo) } }),
  }
  groups.push(group)
  threads.set(group.id, [])
  states.set(group.id, new Map())
  post(group.id, { authorKind: 'system', text: `You created ${name}. It works in ${project.name}.`, createdAt: iso(minutesAgo) })
  return group
}

function seed(context: Context) {
  if (seeded) return
  seeded = true
  if (flags.get('groups') === 'none') return
  const agents = context.agents().filter((agent) => !agent.archived)
  const project = context.projects().find((item) => item.path) ?? context.projects()[0]
  if (!project || agents.length < 2) return
  const members = agents.slice(0, Math.min(4, agents.length)).map((agent) => agent.id)
  const lead = flags.has('group-no-lead') ? null : members[0]!
  const design = make(context, 'Design', project, members, lead, 70)
  post(design.id, { authorKind: 'owner', text: 'The conversation list feels crowded. What would you change first?', createdAt: iso(60) })
  if (lead) post(design.id, { authorKind: 'agent', agentId: lead, agentName: design.members[0]!.name, text: REPLIES[0]!, memberSessionId: context.sessionOf(lead), createdAt: iso(59) })
  if (flags.has('group-failed') && members[1]) post(design.id, { authorKind: 'system', text: `${design.members[1]!.name}'s turn failed: The provider stopped making progress before the turn completed.`, memberSessionId: context.sessionOf(members[1]), turnId: 'turn-failed', createdAt: iso(58) })
  if (flags.has('group-busy') && members.length > 3) {
    const [first, second, third, fourth] = members as [string, string, string, string]
    const say = (agentId: string, text: string, turnId: string, minutesAgo: number) => post(design.id, { authorKind: 'agent', agentId, agentName: design.members.find((member) => member.agentId === agentId)!.name, text, memberSessionId: context.sessionOf(agentId), turnId, createdAt: iso(minutesAgo) })
    const asked = post(design.id, { authorKind: 'owner', text: '@everyone I like the row height idea. Anything that blocks it?', createdAt: iso(42) })
    say(second, REPLIES[2]!, 'busy-1', 40)
    say(third, REPLIES[3]!, 'busy-2', 39)
    say(third, 'I can measure the longest name we have today before you decide.', 'busy-3', 38)
    receipt(design.id, asked, first, 'passed'); receipt(design.id, asked, second, 'replied', undefined, 'busy-1'); receipt(design.id, asked, third, 'replied', undefined, 'busy-2'); receipt(design.id, asked, fourth, 'passed')
    reaction(design.id, asked, fourth, '👍', true); reaction(design.id, asked, first, '👍', true)
    const next = post(design.id, { authorKind: 'owner', text: '@everyone Go ahead. Draft it, check the narrow window, and tell me what the tests say.', createdAt: iso(2) })
    markRead(design.id, iso(41))
    const live = states.get(design.id)!
    members.forEach((agentId, index) => {
      const waiting = index === 3
      live.set(agentId, { state: waiting ? 'queued' : index === 2 ? 'limited' : 'working', conversationId: context.sessionOf(agentId) })
      receipt(design.id, next, agentId, waiting ? 'queued' : 'working', undefined, waiting ? null : `busy-now-${index}`)
    })
  }
  make(context, 'Release', project, members.slice(-2), members.at(-1)!, 300)
}

const summary = (group: GroupSummary): GroupSummary => ({ ...group, members: group.members.map((member) => ({ ...member, lead: member.agentId === group.leadAgentId })) })
const detail = (group: GroupSummary): GroupSummary => ({ ...summary(group), members: summary(group).members.map((member): GroupMember => { const live = states.get(group.id)?.get(member.agentId); return { ...member, conversationId: live?.conversationId ?? null, state: live?.state ?? 'idle' } }) })

export function handleFixtureGroupRpc(method: string, params: Record<string, unknown>, notify: Notify, fail: Fail, context: Context): unknown {
  seed(context)
  const need = () => { const group = groups.find((item) => item.id === params.groupId); if (!group) throw fail('not_found', 'That group no longer exists.'); return group }
  const open = () => { const group = need(); if (group.archived) throw fail('conflict', 'This group is archived.'); return group }
  const changed = (group: GroupSummary, action: string) => notify('group.changed', { groupId: group.id, action })
  switch (method) {
    case 'group.list': return { groups: groups.filter((group) => params.includeArchived === true || !group.archived).map((group) => ({ ...detail(group), lastReplyAt: [...(threads.get(group.id) ?? [])].reverse().find((message) => message.authorKind === 'agent')?.createdAt ?? null })) }
    case 'group.get': return { group: detail(need()) }
    case 'group.messages': {
      const thread = threads.get(need().id) ?? []
      // As the daemon: `before` is a message id; anything else is refused.
      if (params.before != null && typeof params.before !== 'string') throw fail('invalid_argument', 'before must be a message id or null.')
      const cursor = typeof params.before === 'string' ? thread.find((message) => message.id === params.before) : undefined
      if (typeof params.before === 'string' && params.before && !cursor) throw fail('invalid_argument', 'That message is not in this group.')
      const before = cursor ? cursor.seq : Infinity
      const limit = Math.min(200, typeof params.limit === 'number' ? params.limit : 50)
      const older = thread.filter((message) => message.seq < before)
      return { messages: older.slice(-limit), hasMore: older.length > limit }
    }
    case 'group.create': {
      const name = String(params.name ?? '').trim()
      if (!name || name.length > 80) throw fail('invalid_argument', 'A group needs a name of 1 to 80 characters.')
      const project = context.projects().find((item) => item.id === params.projectId)
      if (!project) throw fail('invalid_argument', 'Choose a project for the group.')
      if (groups.some((group) => group.projectId === project.id && group.name.toLowerCase() === name.toLowerCase())) throw fail('conflict', `This project already has a group named ${name}.`)
      const memberIds = Array.isArray(params.memberIds) ? params.memberIds.map(String) : []
      const leadId = typeof params.leadId === 'string' && params.leadId ? params.leadId : null
      const group = make(context, name, project, memberIds, leadId)
      changed(group, 'created')
      return { group: summary(group) }
    }
    case 'group.send': {
      const group = open()
      const text = String(params.text ?? '').trim()
      if (!text) throw fail('invalid_argument', 'Write a message first.')
      const audience = audienceFor(text, group, context.agents().filter((agent) => !agent.archived))
      if (audience.kind === 'nolead') throw fail('conflict', 'This group has no lead. Mention someone, or choose a lead.')
      const message = post(group.id, { authorKind: 'owner', text }, notify)
      const systemMessages: GroupMessage[] = []
      if (audience.kind === 'mention') {
        for (const id of audience.outsiders) systemMessages.push(post(group.id, { authorKind: 'system', text: `${context.agents().find((agent) => agent.id === id)?.name ?? 'They'} is not in this group.` }, notify))
        for (const name of audience.unknown) systemMessages.push(post(group.id, { authorKind: 'system', text: `No employee is named ${name}.` }, notify))
      }
      const live = states.get(group.id)!
      const woken = audience.ids.map((agentId, index) => {
        const member = group.members.find((item) => item.agentId === agentId)!
        const conversationId = context.sessionOf(agentId)
        const queued = index >= 4
        live.set(agentId, { state: queued ? 'queued' : 'working', conversationId })
        const start = queued ? 3200 : 0
        const turnId = `gt-${message.id}-${index}`
        const step = (id: string, state: string, title: string, purpose: string) => { if (conversationId) notify('tool.changed', { sessionId: conversationId, tool: { id: `${turnId}-${id}`, turnId, title, state, detail: { kind: 'execute', command: title, purpose } } }) }
        receipt(group.id, message, agentId, 'queued', notify)
        window.setTimeout(() => { live.set(agentId, { state: 'working', conversationId }); context.turn?.(agentId, turnId, 'working'); receipt(group.id, message, agentId, 'working', notify, turnId); step('1', 'running', 'rg ConversationRow', 'Read the conversation list') }, start + 120)
        window.setTimeout(() => { step('1', 'completed', 'rg ConversationRow', 'Read the conversation list'); step('2', 'running', 'npx vitest run', 'Run the list tests') }, start + 1200 + index * 300)
        window.setTimeout(() => {
          step('2', 'completed', 'npx vitest run', 'Run the list tests')
          live.set(agentId, { state: 'idle', conversationId })
          context.turn?.(agentId, turnId, 'completed')
          if (group.archived) return
          const passes = audience.kind === 'everyone' && index === audience.ids.length - 1 && audience.ids.length > 2
          if (passes && index % 2 === 1) reaction(group.id, message, agentId, '👍', true, notify)
          receipt(group.id, message, agentId, passes ? 'passed' : 'replied', notify, turnId)
          if (passes) return // the last one has nothing to add: `(pass)`, or only a reaction
          post(group.id, { authorKind: 'agent', agentId, agentName: member.name, text: REPLIES[(index + 1) % REPLIES.length]!, memberSessionId: conversationId, turnId }, notify)
        }, start + 2200 + index * 700)
        return { agentId, name: member.name, conversationId, state: queued ? 'queued' : 'started', error: null }
      })
      return { message, systemMessages, woken }
    }
    case 'group.reaction.set': {
      const group = open()
      const message = threads.get(group.id)!.find((item) => item.id === params.messageId)
      if (!message || message.authorKind === 'system') throw fail('invalid_argument', 'That reaction cannot be added to this message.')
      reaction(group.id, message, null, String(params.emoji), params.on === true, notify)
      return { messageId: message.id, emoji: params.emoji, on: params.on === true }
    }
    case 'group.members.add': {
      const group = open()
      const agentId = String(params.agentId ?? '')
      const agent = context.agents().find((item) => item.id === agentId && !item.archived)
      if (!agent) throw fail('not_found', 'That employee is not hired.')
      if (!group.members.some((member) => member.agentId === agentId)) {
        group.members.push({ agentId, name: agent.name, role: agent.description || null, archived: false, lead: false, addedAt: iso() })
        post(group.id, { authorKind: 'system', text: `${agent.name} joined the group. They read the last 12 messages to catch up.` }, notify)
        changed(group, 'memberAdded')
      }
      return { group: summary(group) }
    }
    case 'group.members.remove': {
      const group = open()
      const member = group.members.find((item) => item.agentId === params.agentId)
      if (member) {
        group.members = group.members.filter((item) => item !== member)
        if (group.leadAgentId === member.agentId) group.leadAgentId = null
        post(group.id, { authorKind: 'system', text: `${member.name} left the group.` }, notify)
        changed(group, 'memberRemoved')
      }
      return { group: summary(group) }
    }
    case 'group.setLead': {
      const group = open()
      const member = group.members.find((item) => item.agentId === params.agentId && !item.archived)
      if (!member) throw fail('invalid_argument', 'The lead must be a member of the group.')
      group.leadAgentId = member.agentId
      changed(group, 'leadChanged')
      return { group: summary(group) }
    }
    case 'group.rename': {
      const group = open()
      const name = String(params.name ?? '').trim()
      if (!name || name.length > 80) throw fail('invalid_argument', 'A group needs a name of 1 to 80 characters.')
      group.name = name
      changed(group, 'renamed')
      return { group: summary(group) }
    }
    case 'group.archive': {
      const group = need()
      group.archived = true
      changed(group, 'archived')
      return { group: summary(group) }
    }
    default: throw fail('unsupported', `${method} is not in the preview.`)
  }
}
