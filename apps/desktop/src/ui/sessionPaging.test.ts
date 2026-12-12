import { describe, expect, it } from 'vitest'
import type { Session, Snapshot } from '../types'
import { mergeSessionMessages, mergeSessionPage, mergeSessionRows, omittedToolDetail } from './sessionPaging'
import { activityInput, buildConversationItems, isSubagentItem } from './conversation'

describe('a settled tool row from a bounded read', () => {
  it('reads its preview as its detail, so the collapsed row keeps its group and input', () => {
    const session = { id: 's1', messages: [], tools: [
      { id: 't-agent', sessionId: 's1', kind: 'tool', title: 'Count the fixtures', state: 'completed', detailOmitted: true, detailPreview: { tool: 'Agent', subagent: { type: 'general-purpose' }, input: { description: 'Count the fixtures' } } },
      { id: 't-step', sessionId: 's1', kind: 'read', title: 'Read README.md', state: 'completed', parentToolCallId: 't-agent', detailOmitted: true, detailPreview: { input: { file_path: 'README.md' } } },
    ] } as unknown as Session
    const agent = buildConversationItems(session).find((item) => item.id === 'tool:t-agent')!
    expect(isSubagentItem(agent)).toBe(true)
    expect(agent.children?.map((child) => child.id)).toEqual(['tool:t-step'])
    expect(activityInput(agent.children![0]).file_path).toBe('README.md')
    expect(omittedToolDetail(agent)).toEqual({ sessionId: 's1', toolCallId: 't-agent' })
  })
})

const message = (id: string, sequence: number, content = id) => ({ id, sequence, content, role: 'user' })

describe('a page merged back into a conversation', () => {
  it('keeps every message once, oldest first, and the newer read wins', () => {
    const existing = [message('a', 1, 'old a'), message('b', 2, 'old b')]
    const incoming = [message('b', 2, 'new b'), message('c', 3)]
    expect(mergeSessionMessages(existing, incoming, 'newest')).toEqual([message('a', 1, 'old a'), message('b', 2, 'new b'), message('c', 3)])
    // History above the window lands first even though it arrives second.
    expect(mergeSessionMessages([message('d', 4), message('e', 5)], [message('a', 1), message('b', 2)], 'older')?.map((row) => row.id)).toEqual(['a', 'b', 'd', 'e'])
  })

  it('falls back to createdAt, then to the order each side arrived in', () => {
    const timed = (id: string, createdAt: string) => ({ id, createdAt, content: id })
    expect(mergeSessionMessages([timed('later', '2026-12-10T10:00:00Z')], [timed('earlier', '2026-12-10T09:00:00Z')], 'older')?.map((row) => row.id)).toEqual(['earlier', 'later'])
    expect(mergeSessionMessages([{ id: 'b' }], [{ id: 'a' }], 'older')?.map((row) => row.id)).toEqual(['a', 'b'])
  })

  it('keeps the copy the window already holds for a tool or turn, and adds the page’s older rows above', () => {
    const tools = [
      { id: 't2', startedAt: '2026-12-10T10:02:00Z', state: 'completed' },
      { id: 't3', startedAt: '2026-12-10T10:03:00Z', state: 'completed' },
    ]
    const older = [
      { id: 't1', startedAt: '2026-12-10T10:01:00Z', state: 'completed' },
      { id: 't2', startedAt: '2026-12-10T10:02:00Z', state: 'running' },
    ]
    const merged = mergeSessionRows(tools, older, 'older', 'startedAt')!
    expect(merged.map((row) => row.id)).toEqual(['t1', 't2', 't3'])
    expect(merged[1].state).toBe('completed')
  })

  it('merges a page into the snapshot and lets the last page clear the cursor', () => {
    const session = { id: 's', runtimeId: 'rt', messages: [message('m2', 2), message('m3', 3)] } as Session
    const snapshot = { sessions: [session] } as Snapshot
    const page = { ...session, messages: [message('m2', 2)], messagesTruncated: true, messagesCursor: 'm2' } as Session
    const truncated = mergeSessionPage(snapshot, 's', page, 'newest')
    expect(truncated.sessions?.[0].messages?.map((row) => row.id)).toEqual(['m2', 'm3'])
    expect(truncated.sessions?.[0].messagesTruncated).toBe(true)
    expect(truncated.sessions?.[0].messagesCursor).toBe('m2')
    const final = mergeSessionPage(truncated, 's', { ...session, messages: [message('m1', 1)] } as Session, 'older')
    expect(final.sessions?.[0].messages?.map((row) => row.id)).toEqual(['m1', 'm2', 'm3'])
    expect(final.sessions?.[0].messagesTruncated).toBeUndefined()
    expect(final.sessions?.[0].messagesCursor).toBeUndefined()
  })

  it('names the tool whose body a bounded page left out', () => {
    expect(omittedToolDetail({ activity: { id: 't1', sessionId: 's1', detailOmitted: true } })).toEqual({ sessionId: 's1', toolCallId: 't1' })
    expect(omittedToolDetail({ activity: { id: 't1', sessionId: 's1', detail: { output: 'x' } } })).toBeNull()
    expect(omittedToolDetail({ activity: { id: 't1', detailOmitted: true } })).toBeNull()
  })
})
