import { describe, expect, it } from 'vitest'
import type { Agent, Project, Session } from '../types'
import { ancestorIds, agentIsBusy, agentWaitingForPermission, busySessionFor, conversationPlaceName, conversationPreview, conversationTree, groupAgentsByProject, isWaitingDelegation, leaderOf, mainSessionFor, mentionedAgents, mentionQuery, hashQuery, leaveProjectStep, presenceSessionFor, projectMatches, projectNamedInText, sessionIsLimited, sideSessionsFor, sidebarSubtitle, splitMentions, splitReferences } from './teamSelectors'

const agent = (id: string, name: string, extra: Partial<Agent> = {}): Agent => ({ id, name, description: '', instructions: '', color: 'mint', runtimeId: 'rt', model: null, thinking: null, serviceTier: null, customArgs: [], customEnv: {}, maxConcurrency: 1, defaultProject: null, sortOrder: 0, archived: false, createdAt: '2026-10-01T00:00:00Z', updatedAt: '2026-10-01T00:00:00Z', ...extra })
const session = (id: string, extra: Partial<Session> = {}): Session => ({ id, runtimeId: 'rt', updatedAt: '2026-10-01T00:00:00Z', ...extra })

describe('team selectors', () => {
  it('finds the #conversation being typed and splits sent references back out', () => {
    expect(hashQuery('Ask Fluffy about #Model', 23)).toEqual({ start: 17, query: 'Model' })
    expect(hashQuery('#', 1)).toEqual({ start: 0, query: '' })
    expect(hashQuery('issue#4', 7)).toBeNull()
    const refs = [{ id: 'c1', title: 'Model check' }, { id: 'c2', title: 'Model' }]
    expect(splitReferences('See #Model check and #Model, not #other', refs)).toEqual([
      { text: 'See ' }, { text: '#Model check', reference: refs[0] }, { text: ' and ' }, { text: '#Model', reference: refs[1] }, { text: ', not #other' },
    ])
    expect(splitReferences('plain', null)).toEqual([{ text: 'plain' }])
  })

  // Owner decision, 1 November 2026: `#` names a project, by its name or one of
  // its routing tags. The daemon resolves the same three ways (`team::project_named`).
  it('offers the projects a # can name, by name then by tag', () => {
    const projects: Project[] = [
      { id: 'p1', name: 'Retinue', path: 'D:\\b', sortOrder: 0, tags: ['retinue', 'desktop'] },
      { id: 'p2', name: 'Retinue site', path: 'D:\\s', sortOrder: 1 },
      { id: 'p3', name: 'Storefront', path: 'D:\\w', sortOrder: 2, tags: ['web'] },
    ]
    // Best match first: the exact name, then a name that starts with it.
    expect(projectMatches(projects, 'retinue').map((project) => project.id)).toEqual(['p1', 'p2'])
    expect(projectMatches(projects, 'desktop').map((project) => project.id)).toEqual(['p1'])
    expect(projectMatches(projects, 'web').map((project) => project.id)).toEqual(['p3'])
    // An empty query lists them all, so opening `#` after `@Vex` shows the choices.
    expect(projectMatches(projects, '').map((project) => project.id)).toEqual(['p1', 'p2', 'p3'])
    expect(projectMatches(projects, 'nothing')).toEqual([])
  })

  it('reads the project a message names from its own words', () => {
    const projects: Project[] = [
      { id: 'p1', name: 'Retinue', path: 'D:\\b', sortOrder: 0, tags: ['retinue', 'shared'] },
      { id: 'p2', name: 'Retinue site', path: 'D:\\s', sortOrder: 1, tags: ['shared'] },
      { id: 'p3', name: 'Twin', path: 'D:\\t', sortOrder: 2 },
      { id: 'p4', name: 'twin', path: 'D:\\u', sortOrder: 3 },
    ]
    const id = (text: string) => { const found = projectNamedInText(text, projects); return found && 'project' in found ? found.project.id : found }
    expect(id('Ask @Codex #Retinue to look')).toBe('p1')
    // The longest name wins, so a name inside another name does not steal it.
    expect(id('#retinue site, please')).toBe('p2')
    expect(id('work in #retinue')).toBe('p1')
    // No `#` word, a word inside another word, or an unknown one names nothing.
    expect(id('Retinue is fine')).toBeNull()
    expect(id('issue#Retinue')).toBeNull()
    expect(id('#Retinuees and #123')).toBeNull()
    // Several projects fit: the caller refuses instead of guessing, like the daemon.
    expect(id('in #shared')).toEqual({ ambiguous: 'shared' })
    expect(id('in #Twin')).toEqual({ ambiguous: 'Twin' })
  })

  it('takes the added # back out once the words are the message', () => {
    const projects: Project[] = [{ id: 'p1', name: 'Board', path: 'D:\\b', sortOrder: 0, tags: ['web'] }]
    const at = (text: string) => leaveProjectStep(text, text.length, text.indexOf('#'), projects)
    expect(at('@Codex #')).toBeNull()
    expect(at('@Codex #bo')).toBeNull()
    expect(at('@Codex #web')).toBeNull()
    expect(at('@Codex #fix')).toEqual({ text: '@Codex fix', caret: 10 })
    expect(at('@Codex # ')).toEqual({ text: '@Codex ', caret: 7 })
    // Words after the caret stay where they are.
    expect(leaveProjectStep('@Codex #x tail', 9, 7, projects)).toEqual({ text: '@Codex x tail', caret: 8 })
    // The `#` is already gone: nothing to take out.
    expect(leaveProjectStep('@Codex ', 7, 7, projects)).toBeNull()
  })

  it('never treats a scheduled run as the main conversation of a blob', () => {
    const sessions = [
      session('main', { agentId: 'a', updatedAt: '2026-10-01T00:00:00Z' }),
      session('run', { agentId: 'a', updatedAt: '2026-10-05T00:00:00Z', link: { kind: 'automation', automationId: 'x', runId: 'r' } }),
    ]
    expect(mainSessionFor(sessions, 'a')?.id).toBe('main')
    expect(mainSessionFor([sessions[1]], 'a')).toBeNull()
  })

  // 30 November 2026: a delegated task runs in a side conversation, so presence must count every conversation an
  // employee runs, not only its main one, or it reads as Sleeping while it works.
  it('counts every conversation for presence, not only the main one', () => {
    const sessions = [
      session('main', { agentId: 'a', updatedAt: '2026-10-01T00:00:00Z', state: 'idle' }),
      session('side', { agentId: 'a', updatedAt: '2026-10-02T00:00:00Z', state: 'working', link: { kind: 'side', peerAgentId: 'b' } }),
      session('run', { agentId: 'a', updatedAt: '2026-10-03T00:00:00Z', state: 'completed', link: { kind: 'automation', automationId: 'x', runId: 'r' } }),
      session('archived', { agentId: 'a', updatedAt: '2026-10-04T00:00:00Z', archived: true, state: 'working' }),
      session('other', { agentId: 'b', updatedAt: '2026-10-05T00:00:00Z', state: 'working' }),
    ]
    expect(mainSessionFor(sessions, 'a')?.id).toBe('main')
    expect(presenceSessionFor(sessions, 'a')?.id).toBe('run')
    expect(busySessionFor(sessions, 'a')?.id).toBe('side')
    expect(agentIsBusy(sessions, 'a')).toBe(true)
    expect(agentWaitingForPermission(sessions, 'a')).toBe(false)
    expect(presenceSessionFor([sessions[0]!], 'a')?.id).toBe('main')
    expect(agentIsBusy([sessions[0]!], 'a')).toBe(false)
    expect(presenceSessionFor(sessions, 'nobody')).toBeNull()
    expect(agentWaitingForPermission([...sessions, session('ask', { agentId: 'a', updatedAt: '2026-10-06T00:00:00Z', state: 'waiting_permission' })], 'a')).toBe(true)
  })

  it('keeps one main conversation per blob and lists side conversations for both sides', () => {
    const sessions = [
      session('old', { agentId: 'a', updatedAt: '2026-10-01T00:00:00Z' }),
      session('main', { agentId: 'a', updatedAt: '2026-10-02T00:00:00Z' }),
      session('archived', { agentId: 'a', updatedAt: '2026-10-03T00:00:00Z', archived: true }),
      session('side', { agentId: 'b', updatedAt: '2026-10-04T00:00:00Z', link: { kind: 'side', peerAgentId: 'a' } }),
    ]
    expect(mainSessionFor(sessions, 'a')?.id).toBe('main')
    expect(mainSessionFor(sessions, 'b')).toBeNull()
    expect(sideSessionsFor(sessions, 'a').map((item) => item.id)).toEqual(['side'])
    expect(sideSessionsFor(sessions, 'b').map((item) => item.id)).toEqual(['side'])
  })

  it('groups blobs by project in project order, keeps input order, and filters hidden blobs', () => {
    const projects: Project[] = [{ id: 'p2', name: 'Zeta', path: null, sortOrder: 1 }, { id: 'p1', name: 'Alpha', path: null, sortOrder: 0 }]
    const agents = [agent('a', 'Ann', { projectId: 'p2' }), agent('b', 'Bo', { projectId: 'p1', role: 'CTO' }), agent('c', 'Cy'), agent('d', 'Di', { hidden: true }), agent('e', 'Ed', { projectId: 'gone' }), agent('f', 'Fi', { archived: true })]
    expect(groupAgentsByProject(agents, projects).map((group) => [group.project?.name ?? 'Unassigned', group.agents.map((item) => item.name)])).toEqual([['Alpha', ['Bo']], ['Zeta', ['Ann']], ['Unassigned', ['Cy', 'Ed']]])
    expect(groupAgentsByProject(agents, projects, true).at(-1)?.agents.map((item) => item.name)).toEqual(['Cy', 'Di', 'Ed'])
    expect(leaderOf([agent('x', 'X'), agent('y', 'Y', { leader: true })])?.id).toBe('y')
  })

  it('previews team activity in the sidebar', () => {
    expect(conversationPreview(session('s', { messages: [{ role: 'user', content: 'Hello **there**' }] }))).toBe('You: Hello there')
    expect(conversationPreview(session('s', { messages: [{ role: 'assistant', content: 'Done' }, { role: 'notice', content: 'x', meta: { kind: 'delegation', peerName: 'Codex' } }] }))).toBe('Messaged Codex')
    expect(conversationPreview(session('s', { messages: [{ role: 'user', content: '[Reply from Codex] ok', meta: { kind: 'blob_reply', fromName: 'Codex' } }] }))).toBe('Message from Codex')
    expect(conversationPreview(session('s', { messages: [{ role: 'thinking', content: 'hmm' }] }))).toBeNull()
    expect(conversationPreview(session('s', { messages: [{ role: 'notice', content: 'x', meta: { kind: 'blob_created', name: 'Ada' } }] }))).toBe('Created Ada')
  })

  it('skips context resets and other system notices when finding a real preview', () => {
    for (const kind of ['context_reset', 'model_changed', 'bypass', 'future_notice']) {
      const notice = { role: 'notice', content: 'System-only text', meta: { kind } }
      expect(conversationPreview(session('s', { messages: [{ role: 'assistant', content: 'Done' }, notice] }))).toBe('Done')
      expect(conversationPreview(session('s', { messages: [notice] }))).toBeNull()
    }
    expect(conversationPreview(session('s', { messages: [{ role: 'notice', content: 'A notice without metadata' }] }))).toBeNull()
  })

  it('finds the @mention being typed and the blobs a prompt mentions', () => {
    expect(mentionQuery('Ask @Po', 7)).toEqual({ start: 4, query: 'Po' })
    expect(mentionQuery('See @src/ui/App', 15)).toEqual({ start: 4, query: 'src/ui/App' })
    expect(mentionQuery('@', 1)).toEqual({ start: 0, query: '' })
    expect(mentionQuery('mail@example', 12)).toBeNull()
    expect(mentionQuery('Ask Po', 6)).toBeNull()
    const team = [agent('a', 'Code'), agent('b', 'Codex'), agent('c', 'Claude Code')]
    expect(mentionedAgents('Ping @Codex and @Claude Code.', team).map((item) => item.name)).toEqual(['Claude Code', 'Codex'])
    expect(mentionedAgents('Ping @Codexy', team)).toEqual([])
  })

  it('splits a prompt into text and @mentions of the team, preferring the longest name', () => {
    const team = [agent('a', 'Code'), agent('b', 'Codex'), agent('c', 'Pololo')]
    const parts = splitMentions('Ask @codex and @Pololo, not mail@Codex or @Codexy.', team)
    expect(parts.map((part) => part.agent ? `[${part.agent.name}]` : part.text)).toEqual(['Ask ', '[Codex]', ' and ', '[Pololo]', ', not mail@Codex or @Codexy.'])
    expect(splitMentions('No mentions here', team)).toEqual([{ text: 'No mentions here' }])
  })
})

describe('conversationPlaceName', () => {
  const projects: Project[] = [{ id: 'p1', name: 'crewspan', path: null, sortOrder: 0 }]
  it('names the project, never the per-bot workspace id', () => {
    const veve = agent('a1', 'Veve', { projectId: 'p1' })
    const casual = agent('a2', 'Dodo')
    const workspace = String.raw`C:\Users\me\AppData\Local\Retinue\workspaces\4cb94b29-dcd1-4196-b7f8-f717274b892f`
    expect(conversationPlaceName(session('s1', { agentId: 'a1', projectPath: workspace }), [veve], projects)).toBe('crewspan')
    expect(conversationPlaceName(session('s2', { agentId: 'a2', projectPath: workspace }), [casual], projects)).toBeNull()
    expect(conversationPlaceName(session('s3', { agentId: 'a2', projectPath: String.raw`D:\code\retinue` }), [casual], projects)).toBe('retinue')
    expect(conversationPlaceName(session('s4', { agentId: 'a2', workspaceLabel: 'Casual' }), [casual], projects)).toBe('Casual')
    expect(conversationPlaceName(null, [], projects)).toBeNull()
  })
})

describe('sidebarSubtitle (FIX39 item 12)', () => {
  const models = [
    { id: 'claude-sonnet-5-5', displayName: 'Claude Sonnet 5.5' },
    { id: 'gpt-6', displayName: 'GPT-6' },
  ] as const
  it('names the catalog model and the effort, falling back to the saved id', () => {
    expect(sidebarSubtitle({ model: 'claude-sonnet-5-5', thinking: 'high' }, 'claude', models)).toBe('Sonnet 5.5 · High')
    expect(sidebarSubtitle({ model: 'unknown-model', thinking: 'low' }, 'codex', models)).toBe('unknown-model · Light')
    expect(sidebarSubtitle({ model: 'claude-sonnet-5-5', thinking: null }, 'claude', models)).toBe('Sonnet 5.5')
    expect(sidebarSubtitle({ model: 'gpt-6-luna', thinking: 'high' }, 'codex', null)).toBe('Luna 6 · High')
  })
  it('reads as a default when the employee has no model of its own', () => {
    expect(sidebarSubtitle({ model: null, thinking: 'high' }, 'claude', models)).toBe('Default model')
    expect(sidebarSubtitle({ model: '  ', thinking: null }, null, models)).toBe('Default model')
  })
})

describe('conversationTree', () => {
  const sessions: Session[] = [
    session('main-1', { agentId: 'a', title: 'Fix login', updatedAt: '2026-10-16T10:00:00Z' }),
    session('main-2', { agentId: 'a', title: 'Docs', updatedAt: '2026-10-16T12:00:00Z' }),
    // a asked b, started from main-1; the reply route moved, the spawn link did not.
    session('side-asked', { agentId: 'b', link: { kind: 'side', peerAgentId: 'a', spawnedFromSessionId: 'main-1', originSessionId: 'main-2' }, updatedAt: '2026-10-16T11:00:00Z' }),
    // b asked a from b's own conversation, which is not in a's list: a root.
    session('side-received', { agentId: 'a', link: { kind: 'side', peerAgentId: 'b', originSessionId: 'b-main' }, updatedAt: '2026-10-16T09:00:00Z' }),
    session('auto', { agentId: 'a', link: { kind: 'automation' } }),
    session('old', { agentId: 'a', archived: true }),
    session('elsewhere', { agentId: 'a', projectId: 'p2' }),
  ]
  it('nests bot-to-bot conversations under the one that started them', () => {
    const tree = conversationTree(sessions, 'a', 'p1')
    expect(tree.map((node) => node.session.id)).toEqual(['main-2', 'main-1', 'side-received'])
    const main1 = tree.find((node) => node.session.id === 'main-1')!
    expect(main1.children.map((node) => [node.session.id, node.kind, node.role])).toEqual([['side-asked', 'side', 'sender']])
    expect(tree.find((node) => node.session.id === 'side-received')?.role).toBe('receiver')
    expect(ancestorIds(tree, 'side-asked')).toEqual(['main-1'])
  })

  // FIX39 item 18: a queued delegation is visible, so a side conversation never
  // shows the bot's empty "Ready when you are" screen while its work waits.
  it('recognises a queued delegation notice as the waiting state', () => {
    const messages = (meta: Record<string, unknown>, role = 'notice') => [{ id: 'm1', role, content: 'x', meta }]
    expect(isWaitingDelegation(messages({ kind: 'delegation', state: 'queued' }))).toBe(true)
    // The sent-delegation notice and the plain fresh-session notice are not it.
    expect(isWaitingDelegation(messages({ kind: 'delegation', direction: 'sent' }))).toBe(false)
    expect(isWaitingDelegation(messages({ kind: 'context_reset', reason: 'fresh_session' }))).toBe(false)
    // Only the last message decides: work has started once a later message exists.
    expect(isWaitingDelegation([{ id: 'm1', role: 'notice', content: 'Waiting', meta: { kind: 'delegation', state: 'queued' } }, { id: 'm2', role: 'assistant', content: 'Done' }])).toBe(false)
    expect(isWaitingDelegation([])).toBe(false)
    expect(isWaitingDelegation(undefined)).toBe(false)
    // A user message with no meta is not a notice.
    expect(isWaitingDelegation(messages({ kind: 'delegation', state: 'queued' }, 'user'))).toBe(false)
  })
})

describe('sessionIsLimited (FIX39 P8)', () => {
  it('is true for a limited session and false otherwise, so the sidebar shows the Limited label', () => {
    expect(sessionIsLimited({ id: 's', runtimeId: 'r', state: 'limited' } as Session)).toBe(true)
    expect(sessionIsLimited({ id: 's', runtimeId: 'r', state: 'rate_limited' } as Session)).toBe(true)
    expect(sessionIsLimited({ id: 's', runtimeId: 'r', state: 'working' } as Session)).toBe(false)
    expect(sessionIsLimited(null)).toBe(false)
    expect(sessionIsLimited(undefined)).toBe(false)
  })
})
