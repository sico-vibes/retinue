// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { DaemonEvent } from '../types'
import type { Subbot } from './subbots'

const h = vi.hoisted(() => ({
  rpc: vi.fn(),
  listeners: new Set<(event: DaemonEvent) => void>(),
}))

vi.mock('../tauri', () => ({
  rpc: (...args: unknown[]) => h.rpc(...args),
  listenForDaemonEvents: vi.fn(async (handler: (event: DaemonEvent) => void) => {
    h.listeners.add(handler)
    return () => { h.listeners.delete(handler) }
  }),
}))

import { useSubbots } from './subbots'

const sub = (overrides: Partial<Subbot> = {}): Subbot => ({
  agentId: 'sub-1',
  parentAgentId: 'bot-a',
  originSessionId: 's-1',
  name: 'Helper',
  role: null,
  provider: 'claude',
  model: null,
  thinking: null,
  sessionId: 'side-1',
  delegationId: 'del-1',
  status: 'running',
  doingNow: null,
  startedAt: null,
  finishedAt: null,
  error: null,
  ...overrides,
})

let root: Root | null = null
let host: HTMLDivElement | null = null
const flush = async () => { await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) }) }
const emit = (payload: Record<string, unknown>) => {
  for (const listener of [...h.listeners]) {
    listener({ v: 1, eventId: 'ev', sequence: 1, timestamp: '2026-12-04T00:00:00Z', type: 'subbot.changed', payload })
  }
}

beforeEach(() => {
  ;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
  h.rpc.mockReset()
  h.listeners.clear()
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

describe('useSubbots', () => {
  it('does not reload on null === null when another bot emits subbot.changed with sessionId: null', async () => {
    h.rpc.mockResolvedValue({ subbots: [sub()] })
    function Harness() {
      const { subbots } = useSubbots({ agentId: 'bot-a' })
      return <div>{subbots.map((item) => item.agentId).join(',')}</div>
    }
    await act(async () => { root!.render(<Harness />) })
    await flush()
    expect(h.rpc).toHaveBeenCalledTimes(1)

    // Unrelated bot with null sessionId must NOT match agentId-scoped hook where sessionId is null.
    await act(async () => { emit({ parentAgentId: 'bot-b', sessionId: null }) })
    await flush()
    expect(h.rpc).toHaveBeenCalledTimes(1)

    // Matching parentAgentId DOES reload.
    await act(async () => { emit({ parentAgentId: 'bot-a', sessionId: null }) })
    await flush()
    expect(h.rpc).toHaveBeenCalledTimes(2)

    // Unscoped event (neither sessionId nor parentAgentId) DOES reload.
    await act(async () => { emit({}) })
    await flush()
    expect(h.rpc).toHaveBeenCalledTimes(3)
  })

  it('does not reload a session-scoped hook when parentAgentId is null for another session', async () => {
    h.rpc.mockResolvedValue({ subbots: [] })
    function Harness() {
      useSubbots({ sessionId: 's-1' })
      return null
    }
    await act(async () => { root!.render(<Harness />) })
    await flush()
    expect(h.rpc).toHaveBeenCalledTimes(1)

    await act(async () => { emit({ parentAgentId: null, sessionId: 's-2' }) })
    await flush()
    expect(h.rpc).toHaveBeenCalledTimes(1)

    await act(async () => { emit({ parentAgentId: null, sessionId: 's-1' }) })
    await flush()
    expect(h.rpc).toHaveBeenCalledTimes(2)
  })

  it('ignores stale out-of-order reload responses', async () => {
    const resolvers: Array<(value: unknown) => void> = []
    h.rpc.mockImplementation(() => new Promise((resolve) => { resolvers.push(resolve) }))
    let triggerReload: (() => void) | null = null
    function Harness() {
      const { subbots, reload } = useSubbots({ agentId: 'bot-a' })
      triggerReload = reload
      return <div>{subbots.map((item) => item.name).join(',')}</div>
    }
    await act(async () => { root!.render(<Harness />) })
    expect(resolvers).toHaveLength(1)

    await act(async () => { triggerReload!() })
    expect(resolvers).toHaveLength(2)

    // Resolve newer request first, then older request second.
    await act(async () => { resolvers[1]!({ subbots: [sub({ name: 'Fresh' })] }) })
    await flush()
    expect(host?.textContent).toBe('Fresh')

    await act(async () => { resolvers[0]!({ subbots: [sub({ name: 'Stale' })] }) })
    await flush()
    expect(host?.textContent).toBe('Fresh')
  })
})
