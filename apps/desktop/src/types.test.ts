import { describe, expect, it } from 'vitest'
import { applyEvent, isPermissionReplyAllowed, type DaemonEvent, type Snapshot } from './types'

const base = (): Snapshot => ({
  sequence: 4,
  runtimes: [{ id: 'rt-a', provider: 'codex' }],
  sessions: [{
    id: 's-a', runtimeId: 'rt-a', state: 'working',
    messages: [{ id: 'm-a', role: 'assistant', content: 'Hello', turnId: 't-a' }],
    files: [{ id: 'f-a', path: 'src/a.ts' }],
    tools: [{ id: 'tool-a', state: 'running' }],
  }],
  permissions: [], usage: [],
})

const event = (type: string, sequence: number, payload: Record<string, unknown>): DaemonEvent => ({ v: 1, type, sequence, payload })

describe('daemon event reconciliation', () => {
  it('updates a generated image in place, and two notices of one turn stay separate', () => {
    const notice = (sequence: number, id: string, status: string) => event('message.completed', sequence, { sessionId: 's-a', messageId: id, role: 'notice', message: { id, role: 'notice', turnId: 't-a', content: status, meta: { kind: 'generated_image', mediaId: id, status } } })
    let next = applyEvent(base(), notice(5, 'img-1', 'pending'))
    next = applyEvent(next, notice(6, 'img-2', 'pending'))
    expect(next.sessions?.[0]?.messages?.map((item) => item.id)).toEqual(['m-a', 'img-1', 'img-2'])
    next = applyEvent(next, notice(7, 'img-1', 'ready'))
    const messages = next.sessions?.[0]?.messages ?? []
    expect(messages.map((item) => item.id)).toEqual(['m-a', 'img-1', 'img-2'])
    expect(messages[1]?.meta?.status).toBe('ready')
    expect(messages[2]?.meta?.status).toBe('pending')
  })

  it('keeps a brief when a steer of the same turn arrives with its own id, and still replaces a row without a real id', () => {
    const user = (sequence: number, id: string, content: string) => event('message.completed', sequence, { sessionId: 's-a', messageId: id, role: 'user', turnId: 't-a', message: { id, role: 'user', turnId: 't-a', content } })
    let next = applyEvent(base(), user(5, 'u-brief', 'The brief'))
    next = applyEvent(next, user(6, 'u-steer', 'A steer'))
    expect(next.sessions?.[0]?.messages?.map((item) => [item.id, item.content])).toEqual([['m-a', 'Hello'], ['u-brief', 'The brief'], ['u-steer', 'A steer']])
    const drawn = applyEvent(base(), event('message.delta', 5, { sessionId: 's-a', role: 'user', turnId: 't-b', delta: 'Typed' }))
    const saved = applyEvent(drawn, event('message.completed', 6, { sessionId: 's-a', messageId: 'u-real', role: 'user', turnId: 't-b', message: { id: 'u-real', role: 'user', turnId: 't-b', content: 'Typed' } }))
    expect(saved.sessions?.[0]?.messages?.filter((item) => item.role === 'user').map((item) => item.id)).toEqual(['u-real'])
  })

  // A live task list replaces the turn's whole list and is created when the turn
  // row has not arrived yet; the daemon's stored copy comes back on session.get.
  it('keeps the latest task list on its turn, whole each time', () => {
    const plan = (sequence: number, turnId: string, items: Array<{ text: string; status: string }>) => event('session.plan', sequence, { sessionId: 's-a', turnId, items, updatedAt: `2026-11-14T10:0${sequence}:00Z` })
    let next = applyEvent(base(), plan(5, 't-a', [{ text: 'Read the test', status: 'completed' }, { text: 'Fix it', status: 'in_progress' }]))
    expect(next.sessions?.[0]?.turns).toEqual([{ id: 't-a', plan: { items: [{ text: 'Read the test', status: 'completed' }, { text: 'Fix it', status: 'in_progress' }], updatedAt: '2026-11-14T10:05:00Z' } }])
    next = applyEvent(next, plan(6, 't-a', [{ text: 'Fix it', status: 'completed' }, { text: '', status: 'pending' }, { text: 'Ship it', status: 'nonsense' }]))
    expect(next.sessions?.[0]?.turns?.[0]?.plan?.items).toEqual([{ text: 'Fix it', status: 'completed' }, { text: 'Ship it', status: 'pending' }])
  })

  it('replaces the runtime roster when background discovery completes', () => {
    const next = applyEvent(base(), event('runtime.changed', 5, {
      runtimes: [{ id: 'rt-claude', provider: 'claude' }],
    }))
    expect(next.runtimes).toEqual([{ id: 'rt-claude', provider: 'claude' }])
  })

  it('stores only the normalized provider quota snapshot from an update event', () => {
    const next = applyEvent(base(), event('quota.updated', 5, {
      provider: 'codex',
      quota: { runtimeId: 'rt-a', fetchedAt: '2026-10-05T10:00:00Z', limits: [{ label: 'Codex', primary: { usedPercent: 72, remainingPercent: 28, resetsAt: null, windowDurationMins: 300 }, secondary: null }] },
    }))
    expect(next.quotas).toHaveLength(1)
    expect(next.quotas?.[0].provider).toBe('codex')
    expect(next.quotas?.[0].snapshot).toMatchObject({ limits: [{ label: 'Codex', primary: { usedPercent: 72, remainingPercent: 28 } }] })
    expect(JSON.stringify(next.quotas)).not.toMatch(/accountId|credits|upsell/i)
  })

  it('keeps a failed or read-off quota row as the row it is, snapshot null included', () => {
    const failed = { provider: 'claude', accountId: '', runtimeId: 'rt-a', snapshot: null, fetchedAt: null, lastAttemptAt: '2026-10-05T10:00:00Z', failureCount: 2, retryAfter: null, lastError: 'read_off' }
    const next = applyEvent(base(), event('quota.updated', 5, { provider: 'claude', quota: failed }))
    expect(next.quotas).toEqual([failed])
    expect(next.quotas?.[0].lastError).toBe('read_off')
  })

  it('keeps the other accounts of a coding agent when one of them reports', () => {
    const row = (accountId: string | null, usedPercent: number) => ({ provider: 'claude', accountId, snapshot: { limits: [{ primary: { usedPercent } }] } })
    const next = applyEvent({ ...base(), quotas: [row(null, 10), row('work', 20)] }, event('quota.updated', 5, { provider: 'claude', quota: row('work', 55) }))
    expect(next.quotas).toEqual([row(null, 10), row('work', 55)])
    expect(applyEvent(next, event('quota.updated', 6, { provider: 'claude', quota: row(null, 30) })).quotas).toEqual([row('work', 55), row(null, 30)])
  })

  it('updates session context only with provider-reported fields and keeps missing fields unknown', () => {
    const unknown = applyEvent(base(), event('session.context.updated', 5, { sessionId: 's-a', contextUsed: 413000, contextSize: null }))
    expect(unknown.sessions?.[0]).toMatchObject({ contextUsed: 413000 })
    expect(unknown.sessions?.[0].contextSize).toBeNull()
    const known = applyEvent(unknown, event('session.context.updated', 6, { sessionId: 's-a', contextUsed: 413000, contextSize: 828000 }))
    expect(known.sessions?.[0]).toMatchObject({ contextUsed: 413000, contextSize: 828000 })
    const reset = applyEvent(known, event('session.context.reset', 7, { sessionId:'s-a' }))
    expect(reset.sessions?.[0]).toMatchObject({ contextUsed:null, contextSize:null })
  })

  it('keeps what fills the window with its own measurement only', () => {
    const contextCategories = [{ name: 'Messages', kind: 'used', tokens: 900 }]
    const known = applyEvent(base(), event('session.context.updated', 5, { sessionId: 's-a', contextUsed: 900, contextSize: 1000, contextCategories }))
    expect(known.sessions?.[0].contextCategories).toEqual(contextCategories)
    expect(applyEvent(known, event('session.context.updated', 6, { sessionId: 's-a', contextUsed: 950, contextSize: 1000 })).sessions?.[0].contextCategories).toBeNull()
  })

  it('takes the whole list of one conversation\'s background work, and drops it when it is empty', () => {
    const work = { id: 'b1', kind: 'command' as const, title: 'npm run dev', startedAt: '2026-12-25T10:00:00Z' }
    const some = applyEvent({ ...base(), background: { other: [work] } }, event('session.background.changed', 5, { sessionId: 's-a', tasks: [work] }))
    expect(some.background).toEqual({ other: [work], 's-a': [work] })
    expect(applyEvent(some, event('session.background.changed', 6, { sessionId: 's-a', tasks: [] })).background).toEqual({ other: [work] })
  })

  it('keeps the prompt queue per session from queue.changed and ignores malformed items', () => {
    const item = { id: 'q1', sessionId: 's-a', text: 'next', kind: 'user', dueAt: null, status: 'queued', error: null, position: 0 }
    const first = applyEvent(base(), event('queue.changed', 8, { sessionId: 's-a', paused: true, items: [item, { id: 'bad' }, null] }))
    expect(first.queues?.['s-a']).toEqual({ paused: true, items: [item] })
    const replaced = applyEvent(first, event('queue.changed', 9, { sessionId: 's-a', items: [] }))
    expect(replaced.queues?.['s-a']).toEqual({ paused: false, items: [] })
    expect(applyEvent(replaced, event('queue.changed', 10, { items: [item] })).queues?.['s-a']).toEqual({ paused: false, items: [] })
    const deleted = applyEvent({ ...replaced, deletedSessionIds: ['s-z'] }, event('queue.changed', 11, { sessionId: 's-z', items: [{ ...item, sessionId: 's-z' }] }))
    expect(deleted.queues?.['s-z']).toBeUndefined()
  })

  it('clears explicit null context fields while omitted fields preserve current values', () => {
    const measured = applyEvent(base(), event('session.context.updated', 5, { sessionId:'s-a', contextUsed:420, contextSize:1000, contextModel:'claude-sonnet-5-5' }))
    const partial = applyEvent(measured, event('session.context.updated', 6, { sessionId:'s-a', contextUsed:null, contextModel:'claude-opus-5-5' }))
    expect(partial.sessions?.[0]).toMatchObject({ contextUsed:null, contextSize:1000, contextModel:'claude-opus-5-5' })
  })

  it('applies a model-only context update by clearing prior counts and attribution', () => {
    const measured = applyEvent(base(), event('session.context.updated', 5, { sessionId:'s-a', contextUsed:420, contextSize:1000, contextModel:'claude-sonnet-5-5', contextEstimated:true }))
    const unknown = applyEvent(measured, event('session.context.updated', 6, { sessionId:'s-a', contextUsed:null, contextSize:null, contextModel:null, contextEstimated:false }))
    expect(unknown.sessions?.[0]).toMatchObject({ contextUsed:null, contextSize:null, contextModel:null, contextEstimated:false })
  })

  it('replaces estimated provenance when a fresh measured context count arrives', () => {
    const estimated = applyEvent(base(), event('session.context.updated', 5, { sessionId:'s-a', contextUsed:500, contextSize:1000, contextModel:'claude-sonnet-5-5', contextEstimated:true }))
    expect(estimated.sessions?.[0].contextEstimated).toBe(true)
    const measured = applyEvent(estimated, event('session.context.updated', 6, { sessionId:'s-a', contextUsed:600, contextSize:1000, contextModel:'claude-sonnet-5-5', contextEstimated:false }))
    expect(measured.sessions?.[0]).toMatchObject({ contextUsed:600, contextEstimated:false })
  })

  it('appends message deltas by stable message ID and ignores duplicate sequences', () => {
    const first = applyEvent(base(), event('message.delta', 5, { sessionId: 's-a', messageId: 'm-a', role: 'assistant', delta: ' there' }))
    expect(first.sessions?.[0].messages?.[0].content).toBe('Hello there')
    const duplicate = applyEvent(first, event('message.delta', 5, { sessionId: 's-a', messageId: 'm-a', delta: ' there' }))
    expect(duplicate.sessions?.[0].messages?.[0].content).toBe('Hello there')
  })

  it('finalizes the streamed assistant bubble from daemon DTOs without invented IDs', () => {
    const delta = applyEvent(base(), event('message.delta', 6, { sessionId: 's-a', turnId: 't-a', role: 'assistant', delta: 'hello' }))
    const completed = applyEvent(delta, event('message.completed', 7, { sessionId: 's-a', turnId: 't-a', role: 'assistant', content: 'hello world' }))
    expect(completed.sessions?.[0].messages).toHaveLength(1)
    expect(completed.sessions?.[0].messages?.[0].content).toBe('hello world')
  })

  it('keeps two assistant rows of one turn apart when the daemon splits them', () => {
    // Owner report, 2 December 2026: "behind it.Got the landscape:" — the daemon
    // had split the row (a tool call came between), but the window appended the
    // second block to the first because it matched by turn and role.
    const first = applyEvent(base(), event('message.delta', 6, { sessionId: 's-a', turnId: 't-a', messageId: 'm-1', role: 'assistant', delta: 'I’ll start by looking.' }))
    const second = applyEvent(first, event('message.delta', 7, { sessionId: 's-a', turnId: 't-a', messageId: 'm-2', role: 'assistant', delta: 'Got the landscape.' }))
    const messages = second.sessions?.[0].messages ?? []
    expect(messages.slice(-2).map((item) => item.id)).toEqual(['m-1', 'm-2'])
    expect(messages.at(-2)?.content).toBe('I’ll start by looking.')
    expect(messages.at(-1)?.content).toBe('Got the landscape.')
    // A second delta for the same row still lands on that row.
    const third = applyEvent(second, event('message.delta', 8, { sessionId: 's-a', turnId: 't-a', messageId: 'm-2', role: 'assistant', delta: ' Now I’ll check.' }))
    expect(third.sessions?.[0].messages?.at(-1)?.content).toBe('Got the landscape. Now I’ll check.')
    expect(third.sessions?.[0].messages?.at(-2)?.content).toBe('I’ll start by looking.')
  })

  it('places a notice above the message it names, and appends one that names nothing', () => {
    const streamed = applyEvent(base(), event('message.delta', 6, { sessionId: 's-a', turnId: 't-a', messageId: 'm-text', role: 'assistant', delta: 'I asked them.' }))
    const above = applyEvent(streamed, event('message.completed', 7, { sessionId: 's-a', messageId: 'n-sent', role: 'notice', beforeMessageId: 'm-text', message: { id: 'n-sent', role: 'notice', content: 'Messaged Mate' } }))
    const ids = above.sessions?.[0].messages?.map((item) => item.id) ?? []
    expect(ids.indexOf('n-sent')).toBeGreaterThanOrEqual(0)
    expect(ids.indexOf('n-sent')).toBeLessThan(ids.indexOf('m-text'))
    const below = applyEvent(above, event('message.completed', 8, { sessionId: 's-a', messageId: 'n-reply', role: 'notice', message: { id: 'n-reply', role: 'notice', content: 'Message from Mate' } }))
    const after = below.sessions?.[0].messages?.map((item) => item.id) ?? []
    expect(after[after.length - 1]).toBe('n-reply')
    expect(after.indexOf('n-sent')).toBeLessThan(after.indexOf('m-text'))
  })

  it('attaches provider failure detail to its turn without losing the failure class', () => {
    const initial = base()
    initial.sessions![0]!.turns = [{ id: 't-a', state: 'working' }]
    const failed = applyEvent(initial, event('turn.error', 5, {
      sessionId: 's-a', turnId: 't-a', failureClass: 'provider_error', detail: '429 rate limit exceeded; retry later',
    }))
    expect(failed.sessions?.[0].turns?.[0]).toMatchObject({
      id: 't-a', state: 'error', failureClass: 'provider_error', detail: '429 rate limit exceeded; retry later',
    })
  })

  it('carries a resolved delivery onto the turn so a resent message shows its note, not the card', () => {
    const initial = base()
    initial.sessions![0]!.turns = [{ id: 't-a', state: 'working' }]
    // A start timeout whose message the provider had not recorded: Retinue
    // records `absent` and sends it again, so the window drops the old card.
    const resent = applyEvent(initial, event('turn.error', 5, { sessionId: 's-a', turnId: 't-a', failureClass: 'timeout', delivery: 'absent' }))
    expect(resent.sessions?.[0].turns?.[0]).toMatchObject({ id: 't-a', state: 'error', delivery: 'absent' })
    // "Cannot tell" keeps the existing unknown card.
    const unknown = applyEvent(initial, event('turn.error', 5, { sessionId: 's-a', turnId: 't-a', failureClass: 'timeout', delivery: 'unknown' }))
    expect(unknown.sessions?.[0].turns?.[0]).toMatchObject({ id: 't-a', delivery: 'unknown' })
  })

  it('keeps the failing step and what Retinue decided from a live turn.error, and ignores a malformed one', () => {
    const initial = base()
    initial.sessions![0]!.turns = [{ id: 't-a', state: 'working' }]
    const failed = applyEvent(initial, event('turn.error', 5, { sessionId: 's-a', turnId: 't-a', failureClass: 'provider_error', step: 'thread/resume', attempt: 3, retryDecision: { decision: 'decline', reason: 'max_attempts' } }))
    expect(failed.sessions?.[0].turns?.[0]).toMatchObject({ step: 'thread/resume', attempt: 3, retryDecision: { decision: 'decline', reason: 'max_attempts' } })
    const odd = applyEvent(initial, event('turn.error', 5, { sessionId: 's-a', turnId: 't-a', failureClass: 'other', step: 7, attempt: 'x', retryDecision: 'no' }))
    expect(odd.sessions?.[0].turns?.[0]).not.toHaveProperty('step')
    expect(odd.sessions?.[0].turns?.[0]).not.toHaveProperty('attempt')
    expect(odd.sessions?.[0].turns?.[0]).not.toHaveProperty('retryDecision')
  })

  it('merges session changes without dropping previously hydrated activity', () => {
    const next = applyEvent(base(), event('session.changed', 5, { session: { id: 's-a', runtimeId: 'rt-a', title: 'Updated', state: 'idle', modelLock:{ model:'new-model', thinking:'high' } } }))
    expect(next.sessions?.[0]).toMatchObject({ title: 'Updated', state: 'idle' })
    expect(next.sessions?.[0].modelLock).toEqual({ model:'new-model', thinking:'high' })
    expect(next.sessions?.[0].messages).toHaveLength(1)
    expect(next.sessions?.[0].files).toHaveLength(1)
    expect(next.sessions?.[0].tools).toHaveLength(1)
  })

  it('does not resurrect a session after a later session.changed event', () => {
    const deleted = applyEvent(base(), event('session.deleted', 5, { sessionId: 's-a' }))
    const late = applyEvent(deleted, event('session.changed', 6, { id: 's-a', runtimeId: 'rt-a', title: 'Late provider output', state: 'idle' }))
    expect(late.sessions).toEqual([])
    expect(late.deletedSessionIds).toContain('s-a')
  })

  it('merges only allowlisted local message reactions into the matching session message', () => {
    const reacted = applyEvent(base(), event('message.reactions.changed', 5, { sessionId:'s-a', messageId:'m-a', reactions:['❤️', '🔥', '👍'] }))
    expect(reacted.sessions?.[0].messages?.[0].reactions).toEqual(['❤️', '👍'])
    const other = applyEvent(reacted, event('message.reactions.changed', 6, { sessionId:'other', messageId:'m-a', reactions:[] }))
    expect(other.sessions?.[0].messages?.[0].reactions).toEqual(['❤️', '👍'])
  })

  it('upserts tool and file activity and records token usage only', () => {
    let next = applyEvent(base(), event('tool.changed', 5, { sessionId: 's-a', tool: { id: 'tool-a', state: 'completed' } }))
    next = applyEvent(next, event('file.changed', 6, { sessionId: 's-a', file: { id: 'f-b', path: 'src/b.ts', addedLines: 4 } }))
    next = applyEvent(next, event('usage.updated', 7, { sessionId: 's-a', usage: { id: 'u-a', inputTokens: 30 } }))
    expect(next.sessions?.[0].tools?.[0].state).toBe('completed')
    expect(next.sessions?.[0].files).toHaveLength(2)
    expect(next.usage?.[0]).toEqual({ id: 'u-a', inputTokens: 30 })
    expect('budgets' in next).toBe(false)
  })

  it('adds and resolves permissions that have no session reference', () => {
    let next = applyEvent(base(), event('permission.requested', 5, { permission: { id: 'p-a', choices: ['allow_once', 'deny'], status: 'pending' } }))
    expect(next.permissions).toHaveLength(1)
    expect(isPermissionReplyAllowed(next.permissions![0], 'allow_once')).toBe(true)
    expect(isPermissionReplyAllowed(next.permissions![0], 'allow_session')).toBe(false)
    next = applyEvent(next, event('permission.resolved', 6, { permissionId: 'p-a', choice: 'deny' }))
    expect(next.permissions).toHaveLength(0)
  })

  it('preserves the authoritative view when an event type is unknown', () => {
    const original = base()
    const next = applyEvent(original, event('provider.raw_payload', 5, { secret: 'must not be rendered' }))
    expect(next).toEqual({ ...original, sequence: 5 })
  })

  it('projects agent changes, keeps archived rows, and deduplicates their sequence', () => {
    const initial = { ...base(), agents: [{ id: 'agent-a', name: 'A', description: '', instructions: '', color: 'mint', runtimeId: 'rt-a', model: null, thinking: null, serviceTier: null, customArgs: [], customEnv: {}, maxConcurrency: 1, defaultProject: null, sortOrder: 0, archived: false, createdAt: 't0', updatedAt: 't0' }] }
    const changed = applyEvent(initial, event('agent.changed', 5, { action: 'archived', agentId: 'agent-a', runtimeId: 'rt-a', updatedAt: 't1', archived: true, sortOrder: 0 }))
    expect(changed.agents?.[0]).toMatchObject({ id: 'agent-a', archived: true, updatedAt: 't1' })
    expect(applyEvent(changed, event('agent.changed', 5, { agentId: 'agent-a', archived: false })).agents).toEqual(changed.agents)
    const inserted = applyEvent(changed, event('agent.changed', 6, { action: 'created', agentId: 'agent-b', runtimeId: 'rt-a', updatedAt: 't2', archived: false, sortOrder: 1 }))
    expect(inserted.agents?.map((agent) => agent.id)).toEqual(['agent-a', 'agent-b'])
  })

  it('takes the limited state and the recovery flag from a turn.error payload', () => {
    const initial: Snapshot = { ...base(), sessions: [{ id: 's-a', runtimeId: 'rt-a', state: 'working', turns: [{ id: 't-a', state: 'working' }] }] }
    const next = applyEvent(initial, event('turn.error', 5, { sessionId: 's-a', turnId: 't-a', state: 'limited', failureClass: 'provider_error', recoveryHandled: true }))
    expect(next.sessions?.[0].state).toBe('limited')
    expect(next.sessions?.[0].turns?.[0]).toMatchObject({ state: 'error', recoveryHandled: true })
  })

  // Lane W (28 November 2026): a terminal frame carries the current global sequence, not its own, so
  // applying it would move the snapshot's cursor past persisted events the window has not read.
  it('leaves the snapshot untouched by a live terminal frame', () => {
    const original = base()
    const frame = { ...event('terminal.output', 99, { id: 'term-1', seq: 1, data: 'hi' }), live: true }
    expect(applyEvent(original, frame)).toBe(original)
    expect(applyEvent(original, frame).sequence).toBe(4)
  })
})
