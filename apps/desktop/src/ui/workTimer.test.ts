import { describe, expect, it } from 'vitest'
import type { Session } from '../types'
import { workingSince } from './workTimer'

const session = (fields: Partial<Session>) => ({ id: 's', runtimeId: 'r', title: 't', state: 'working', updatedAt: '2026-12-01T00:00:00.000Z', lastMessageAt: '2026-12-01T00:00:00.000Z', ...fields }) as Session

describe('workingSince (issue #12)', () => {
  it('takes the newest turn by its start, not by its place in the list', () => {
    const turns = [{ id: 'b', startedAt: '2026-12-06T10:00:00.000Z' }, { id: 'a', startedAt: '2026-12-02T10:00:00.000Z' }]
    expect(workingSince(session({ turns } as Partial<Session>))).toBe('2026-12-06T10:00:00.000Z')
  })
  it('restarts at a newer owner prompt (a steer or a queued message)', () => {
    const turns = [{ id: 'a', startedAt: '2026-12-06T10:00:00.000Z' }]
    const messages = [{ id: 'm1', role: 'user', content: 'go', createdAt: '2026-12-06T09:59:59.000Z' }, { id: 'm2', role: 'user', content: 'also this', createdAt: '2026-12-06T10:05:00.000Z' }]
    expect(workingSince(session({ turns, messages } as Partial<Session>))).toBe('2026-12-06T10:05:00.000Z')
  })
  it('ignores a Bot relay that is newer than the owner prompt', () => {
    const messages = [
      { id: 'm1', role: 'user', content: 'go', createdAt: '2026-12-06T10:00:00.000Z' },
      { id: 'm2', role: 'user', content: 'teammate says', createdAt: '2026-12-06T11:00:00.000Z', meta: { kind: 'blob_reply' } },
    ]
    expect(workingSince(session({ messages } as Partial<Session>))).toBe('2026-12-06T10:00:00.000Z')
  })
  it('keeps the summary stamp for a sidebar row that carries no turns or messages', () => {
    expect(workingSince(session({ lastMessageAt: '2026-12-01T00:00:05.000Z' }))).toBe('2026-12-01T00:00:05.000Z')
    expect(workingSince(session({ turns: [] } as Partial<Session>))).toBe('2026-12-01T00:00:00.000Z')
  })

  it('shows no timer rather than counting from the session when the detail has no start', () => {
    expect(workingSince(session({ messages: [{ role: 'assistant', content: 'Done' }] } as Partial<Session>))).toBeNull()
  })
})
