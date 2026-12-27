// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { BoardTask, DaemonEvent } from '../types'

const h = vi.hoisted(() => ({
  rpc: vi.fn(),
  listener: null as ((event: DaemonEvent) => void) | null,
}))

vi.mock('../tauri', () => ({
  rpc: (...args: unknown[]) => h.rpc(...args),
  listenForDaemonEvents: vi.fn(async (handler: (event: DaemonEvent) => void) => {
    h.listener = handler
    return () => { if (h.listener === handler) h.listener = null }
  }),
}))

import { useTasks } from './useTasks'

const makeTask = (overrides: Partial<BoardTask> = {}): BoardTask => ({
  id: 't1',
  title: 'Fix resync',
  brief: 'Details',
  doneGoal: 'Tests pass',
  reportBack: 'Summary',
  projectId: null,
  state: 'unassigned',
  version: 1,
  createdAt: '2026-12-04T00:00:00Z',
  updatedAt: '2026-12-04T00:00:00Z',
  ...overrides,
} as BoardTask)

let root: Root | null = null
let host: HTMLDivElement | null = null
const flush = async () => { await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) }) }

beforeEach(() => {
  ;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
  h.rpc.mockReset()
  h.listener = null
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})

afterEach(async () => {
  await act(async () => { root?.unmount() })
  host?.remove()
  root = null
  host = null
})

describe('useTasks', () => {
  it('patches a known task in place without firing a redundant task.list RPC', async () => {
    let api: ReturnType<typeof useTasks> | null = null
    function Harness() {
      api = useTasks(true, true)
      return <div>{api.tasks.map((t) => `${t.id}:${t.state}:${t.version}`).join(',')}</div>
    }
    h.rpc.mockResolvedValue({ tasks: [makeTask({ id: 't1', state: 'unassigned', version: 1 })] })

    await act(async () => { root!.render(<Harness />) })
    await flush()
    expect(h.rpc).toHaveBeenCalledTimes(1)
    expect(h.rpc).toHaveBeenCalledWith('task.list', {})

    await act(async () => {
      h.listener?.({ v: 1, eventId: 'e1', sequence: 1, timestamp: '2026-12-04T00:01:00Z', type: 'task.changed', payload: { task: { id: 't1', state: 'running', version: 2 } } })
    })
    await flush()

    expect(host?.textContent).toBe('t1:running:2')
    expect(h.rpc).toHaveBeenCalledTimes(1)
  })

  it('drops the reason a task was held once an event comes without it', async () => {
    function Harness() {
      const api = useTasks(true, true)
      return <div>{api.tasks.map((t) => `${t.state}:${t.heldReason ?? 'free'}`).join(',')}</div>
    }
    h.rpc.mockResolvedValue({ tasks: [makeTask({ state: 'queued', heldReason: 'usage_limit', heldUntil: '2026-12-04T02:00:00Z' })] })
    await act(async () => { root!.render(<Harness />) })
    await flush()
    expect(host?.textContent).toBe('queued:usage_limit')
    await act(async () => { h.listener?.({ v: 1, eventId: 'e2', sequence: 2, timestamp: '2026-12-04T00:01:00Z', type: 'task.changed', payload: { task: { id: 't1', state: 'queued', version: 1 } } }) })
    expect(host?.textContent).toBe('queued:free')
  })

  it('reloads via task.list when a task event arrives for an unseen task id', async () => {
    function Harness() {
      const api = useTasks(true, true)
      return <div>{api.tasks.map((t) => t.id).join(',')}</div>
    }
    h.rpc
      .mockResolvedValueOnce({ tasks: [makeTask({ id: 't1' })] })
      .mockResolvedValueOnce({ tasks: [makeTask({ id: 't1' }), makeTask({ id: 't2', title: 'New task' })] })

    await act(async () => { root!.render(<Harness />) })
    await flush()
    expect(h.rpc).toHaveBeenCalledTimes(1)

    await act(async () => {
      h.listener?.({ v: 1, eventId: 'e2', sequence: 2, timestamp: '2026-12-04T00:01:00Z', type: 'task.changed', payload: { task: { id: 't2', state: 'queued', version: 1 } } })
    })
    await flush()

    expect(h.rpc).toHaveBeenCalledTimes(2)
    expect(host?.textContent).toBe('t1,t2')
  })

  it('tracks newly created tasks in knownIds so follow-up events do not reload task.list', async () => {
    let api: ReturnType<typeof useTasks> | null = null
    function Harness() {
      api = useTasks(true, true)
      return <div>{api.tasks.map((t) => `${t.id}:${t.state}`).join(',')}</div>
    }
    h.rpc.mockImplementation(async (method: string) => {
      if (method === 'task.list') return { tasks: [] }
      if (method === 'task.create') return { task: makeTask({ id: 't-new', state: 'unassigned', version: 1 }) }
      return {}
    })

    await act(async () => { root!.render(<Harness />) })
    await flush()
    await act(async () => {
      await api!.create({ title: 'New', brief: '', doneGoal: '', reportBack: '', projectId: null })
    })
    await act(async () => {
      h.listener?.({ v: 1, eventId: 'e3', sequence: 3, timestamp: '2026-12-04T00:01:00Z', type: 'task.changed', payload: { task: { id: 't-new', state: 'queued', version: 2 } } })
    })
    await flush()

    expect(host?.textContent).toBe('t-new:queued')
    expect(h.rpc.mock.calls.filter(([method]) => method === 'task.list')).toHaveLength(1)
  })
})
