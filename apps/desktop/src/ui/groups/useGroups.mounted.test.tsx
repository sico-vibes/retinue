// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'

const rpc = vi.hoisted(() => vi.fn())
const daemon = vi.hoisted(() => ({ emit: (_: { type: string; payload: object }) => {} }))
vi.mock('../../tauri', async (original) => ({ ...await original<object>(), rpc, listenForDaemonEvents: async (listener: typeof daemon.emit) => { daemon.emit = listener; return () => undefined } }))
;(globalThis as unknown as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true
const { useGroups, useGroupThread } = await import('./useGroups')

const group = (id: string, lastReplyAt: string | null) => ({ id, name: id, projectId: 'p', leadAgentId: null, archived: false, createdAt: '', members: [], lastReplyAt })
let root: Root | null = null
const render = async (node: React.ReactNode) => { root ??= createRoot(document.createElement('div')); await act(async () => { root!.render(node) }); await act(async () => { await Promise.resolve() }) }
afterEach(async () => { await act(async () => root?.unmount()); root = null; rpc.mockReset(); localStorage.clear() })

describe('what is new in each group', () => {
  let state: ReturnType<typeof useGroups>
  const Sidebar = ({ open }: { open: string | null }) => { state = useGroups(true, open); return null }

  it('counts replies, keeps the mark over a restart, and does not call old history new', async () => {
    rpc.mockResolvedValue({ groups: [group('a', '2026-12-22T10:00:00.000Z'), group('b', null)] })
    await render(<Sidebar open={null} />)
    expect(state.unread, 'the first time a group is seen its history is read').toEqual({})
    await act(async () => { daemon.emit({ type: 'group.message', payload: { groupId: 'a', authorKind: 'agent', createdAt: '2026-12-22T11:00:00.000Z' } }) })
    await act(async () => { daemon.emit({ type: 'group.message', payload: { groupId: 'a', authorKind: 'owner' } }) })
    expect(state.unread.a).toBe(1)

    // The window opens again: the count is gone, but not that something is new.
    await act(async () => root?.unmount()); root = null
    rpc.mockResolvedValue({ groups: [group('a', '2026-12-22T11:00:00.000Z'), group('b', null)] })
    await render(<Sidebar open={null} />)
    expect(state.unread.a).toBe(-1)
    await render(<Sidebar open="a" />)
    expect([state.unread.a, state.newSince]).toEqual([0, '2026-12-22T10:00:00.000Z'])
    await act(async () => root?.unmount()); root = null
    await render(<Sidebar open={null} />)
    expect(state.unread.a ?? 0).toBe(0)
  })
})

describe('an open thread', () => {
  let state: ReturnType<typeof useGroupThread>
  const Thread = () => { state = useGroupThread('g', true); return null }
  const row = (seq: number) => ({ seq, id: `m${seq}`, groupId: 'g', authorKind: 'agent', text: '', createdAt: '' })
  const serve = (page: number[], hasMore: boolean, older: number[] = []) => rpc.mockImplementation(async (method: string, params: { before?: string }) => method === 'group.get' ? { group: group('g', null) } : params.before ? { messages: older.map(row), hasMore: false } : { messages: page.map(row), hasMore })
  const seqs = () => state.messages.map((message) => message.seq)

  it('does not offer earlier messages again once they are all here, and never leaves a hole', async () => {
    serve([3, 4], true, [1, 2])
    await render(<Thread />)
    expect(state.hasMore).toBe(true)
    await act(async () => { await state.loadOlder() })
    expect([seqs(), state.hasMore]).toEqual([[1, 2, 3, 4], false])
    serve([4, 5], true)
    await act(async () => { daemon.emit({ type: 'group.message', payload: { groupId: 'g' } }) })
    expect([seqs(), state.hasMore]).toEqual([[1, 2, 3, 4, 5], false])
    // More came than one page holds: the thread starts again from the newest page.
    serve([90, 91], true)
    await act(async () => { daemon.emit({ type: 'group.message', payload: { groupId: 'g' } }) })
    expect([seqs(), state.hasMore]).toEqual([[90, 91], true])
  })
})
