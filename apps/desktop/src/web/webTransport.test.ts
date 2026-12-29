// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { DaemonEvent } from '../types'

class FakeWebSocket {
  static instances: FakeWebSocket[] = []
  readonly url: string
  readonly sent: string[] = []
  onopen: (() => void) | null = null
  onmessage: ((event: { data: string }) => void) | null = null
  onclose: (() => void) | null = null
  closed = false

  constructor(url: string) {
    this.url = url
    FakeWebSocket.instances.push(this)
  }

  send(data: string) { this.sent.push(data) }
  close() { this.closed = true }
  emitOpen() { this.onopen?.() }
  emitMessage(payload: unknown) { this.onmessage?.({ data: JSON.stringify(payload) }) }
}

const originalWebSocket = globalThis.WebSocket
const originalFetch = globalThis.fetch

beforeEach(() => {
  FakeWebSocket.instances = []
  vi.stubGlobal('WebSocket', FakeWebSocket)
})

afterEach(() => {
  vi.stubGlobal('WebSocket', originalWebSocket)
  vi.stubGlobal('fetch', originalFetch)
  vi.restoreAllMocks()
})

describe('webTransport replay.gap handling', () => {
  it('forwards replay.gap to both onResync and onEvent without regressing sequence', async () => {
    vi.resetModules()
    const { openEvents } = await import('./webTransport')
    const events: DaemonEvent[] = []
    const onResync = vi.fn()
    let cursor = 10
    const stop = openEvents(
      { onEvent: (event) => events.push(event), onStatus: () => undefined, onResync },
      () => cursor,
    )
    const ws = FakeWebSocket.instances[0]!
    ws.emitOpen()
    expect(JSON.parse(ws.sent[0]!)).toEqual({ v: 1, afterSequence: 10 })

    ws.emitMessage({ v: 1, eventId: 'e11', sequence: 11, timestamp: '2026-12-04T00:00:00Z', type: 'session.changed', payload: {} })
    ws.emitMessage({ v: 1, eventId: 'gap', sequence: 0, timestamp: '2026-12-04T00:00:01Z', type: 'replay.gap', payload: { replayAvailable: false } })

    expect(onResync).toHaveBeenCalledTimes(1)
    expect(events.map((event) => event.type)).toEqual(['session.changed', 'replay.gap'])
    cursor = 42
    stop()
  })
})

describe('webTransport silence', () => {
  it('opens a new socket when the heartbeat stops, and never judges a daemon that sends none', async () => {
    vi.resetModules()
    vi.useFakeTimers()
    try {
      vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true, status: 200, json: async () => ({ signedIn: true, session: { id: 's' } }) })))
      const { openEvents } = await import('./webTransport')
      const events: DaemonEvent[] = []
      const stop = openEvents({ onEvent: (event) => events.push(event), onStatus: () => undefined, onResync: () => undefined }, () => 0)
      const beat = { v: 1, eventId: 'heartbeat', sequence: 4, timestamp: '2026-12-23T00:00:00Z', type: 'daemon.heartbeat', live: true, payload: {} }
      FakeWebSocket.instances[0]!.emitOpen()
      await vi.advanceTimersByTimeAsync(120_000)
      expect(FakeWebSocket.instances).toHaveLength(1)
      FakeWebSocket.instances[0]!.emitMessage(beat)
      await vi.advanceTimersByTimeAsync(40_000)
      FakeWebSocket.instances[0]!.emitMessage(beat)
      await vi.advanceTimersByTimeAsync(40_000)
      expect(FakeWebSocket.instances).toHaveLength(1)
      await vi.advanceTimersByTimeAsync(10_000)
      expect(FakeWebSocket.instances).toHaveLength(2)
      expect(events).toHaveLength(0)
      stop()
    } finally { vi.useRealTimers() }
  })
})

describe('webTauri replay.gap resync', () => {
  it('delivers replay.gap to daemon event listeners and advances the snapshot cursor', async () => {
    vi.resetModules()
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url === '/v1/rpc') {
        return {
          ok: true,
          status: 200,
          json: async () => ({ ok: true, result: { sequence: 55, agents: [], sessions: [], runtimes: [], permissions: [] } }),
        }
      }
      return { ok: true, status: 200, json: async () => ({ signedIn: true, session: { id: 's', name: 'Tab', createdAt: '2026-12-04T00:00:00Z' } }) }
    })
    vi.stubGlobal('fetch', fetchMock)

    const { listenForDaemonEvents } = await import('./webTauri')
    const received: DaemonEvent[] = []
    const unlisten = await listenForDaemonEvents((event) => received.push(event))

    const ws = FakeWebSocket.instances[0]!
    ws.emitOpen()
    ws.emitMessage({ v: 1, eventId: 'gap', sequence: 0, timestamp: '2026-12-04T00:00:01Z', type: 'replay.gap', payload: { replayAvailable: false } })
    await new Promise((resolve) => setTimeout(resolve, 0))

    expect(received).toHaveLength(1)
    expect(received[0]?.type).toBe('replay.gap')
    expect(fetchMock).toHaveBeenCalledWith('/v1/rpc', expect.objectContaining({ method: 'POST' }))

    unlisten()
  })
})
