// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { DaemonEvent } from '../types'

class FakeWebSocket {
  static instances: FakeWebSocket[] = []
  static autoClose = false
  readonly url: string
  readonly sent: string[] = []
  onopen: (() => void) | null = null
  onmessage: ((event: { data: string }) => void) | null = null
  onclose: (() => void) | null = null
  closed = false

  constructor(url: string) {
    this.url = url
    FakeWebSocket.instances.push(this)
    if (FakeWebSocket.autoClose) queueMicrotask(() => this.onclose?.())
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
  FakeWebSocket.autoClose = false
  vi.stubGlobal('WebSocket', FakeWebSocket)
})

afterEach(() => {
  FakeWebSocket.autoClose = false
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

describe('webTransport early probe (29 December 2026, T3 PR 64147)', () => {
  it('reconnects during the backoff once the cheap probe answers', async () => {
    vi.resetModules()
    vi.useFakeTimers()
    try {
      vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true, status: 200, json: async () => ({ signedIn: true, session: { id: 's' } }) })))
      const { openEvents } = await import('./webTransport')
      const stop = openEvents({ onEvent: () => undefined, onStatus: () => undefined, onResync: () => undefined }, () => 0)
      const first = FakeWebSocket.instances[0]!
      first.emitOpen()
      first.onclose?.()
      await vi.advanceTimersByTimeAsync(1100)
      expect(FakeWebSocket.instances).toHaveLength(2)
      const second = FakeWebSocket.instances[1]!
      // Not opened, so the attempt count keeps growing: the next wait is 2 s.
      second.onclose?.()
      // The probe answers at about 1 s with jitter, before the 2 s backoff ends.
      await vi.advanceTimersByTimeAsync(1300)
      expect(FakeWebSocket.instances).toHaveLength(3)
      // The cleared backoff timer does not open a fourth socket later.
      await vi.advanceTimersByTimeAsync(3000)
      expect(FakeWebSocket.instances).toHaveLength(3)
      stop()
    } finally {
      vi.useRealTimers()
    }
  })

  it('keeps the backoff when the probe is refused as a sign-in', async () => {
    vi.resetModules()
    vi.useFakeTimers()
    try {
      let refuse = false
      vi.stubGlobal('fetch', vi.fn(async () => {
        if (refuse) return { ok: false, status: 401, json: async () => ({ signedIn: false }) }
        return { ok: true, status: 200, json: async () => ({ signedIn: true, session: { id: 's' } }) }
      }))
      const { openEvents } = await import('./webTransport')
      const stop = openEvents({ onEvent: () => undefined, onStatus: () => undefined, onResync: () => undefined }, () => 0)
      const first = FakeWebSocket.instances[0]!
      first.emitOpen()
      first.onclose?.()
      await vi.advanceTimersByTimeAsync(1100)
      expect(FakeWebSocket.instances).toHaveLength(2)
      const second = FakeWebSocket.instances[1]!
      // Not opened: the second wait is 2 s.
      second.onclose?.()
      await vi.advanceTimersByTimeAsync(0)
      refuse = true
      await vi.advanceTimersByTimeAsync(1300)
      expect(FakeWebSocket.instances).toHaveLength(2)
      await vi.advanceTimersByTimeAsync(800)
      expect(FakeWebSocket.instances).toHaveLength(3)
      stop()
    } finally {
      vi.useRealTimers()
    }
  })

  it('stops probing while the page is hidden', async () => {
    vi.resetModules()
    vi.useFakeTimers()
    try {
      const fetchMock = vi.fn(async () => ({ ok: true, status: 200, json: async () => ({ signedIn: true, session: { id: 's' } }) }))
      vi.stubGlobal('fetch', fetchMock)
      const { openEvents } = await import('./webTransport')
      const stop = openEvents({ onEvent: () => undefined, onStatus: () => undefined, onResync: () => undefined }, () => 0)
      const first = FakeWebSocket.instances[0]!
      first.emitOpen()
      Object.defineProperty(document, 'hidden', { value: true, configurable: true })
      try {
        first.onclose?.()
        await vi.advanceTimersByTimeAsync(120_000)
        // Only the close's own `me()` check ran; no probe was sent while hidden.
        expect(fetchMock).toHaveBeenCalledTimes(1)
      } finally {
        Object.defineProperty(document, 'hidden', { value: false, configurable: true })
      }
      stop()
    } finally {
      vi.useRealTimers()
    }
  })

  it('caps early probes to the first minute after a loss, then only normal backoff, and restarts on a wake', async () => {
    vi.resetModules()
    vi.useFakeTimers()
    try {
      let probes = 0
      const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        if (String(input) === '/web/me' && init?.method === 'GET') {
          probes += 1
          return { ok: false, status: 503, json: async () => ({}) }
        }
        return { ok: true, status: 200, json: async () => ({ signedIn: true, session: { id: 's' } }) }
      })
      vi.stubGlobal('fetch', fetchMock)
      const { openEvents } = await import('./webTransport')
      const stop = openEvents({ onEvent: () => undefined, onStatus: () => undefined, onResync: () => undefined }, () => 0)
      const first = FakeWebSocket.instances[0]!
      first.emitOpen()
      first.onclose?.()
      await vi.advanceTimersByTimeAsync(0)
      FakeWebSocket.autoClose = true
      await vi.advanceTimersByTimeAsync(30_000)
      expect(probes).toBeGreaterThan(5)
      await vi.advanceTimersByTimeAsync(32_000) // 62 s after the loss
      const atClose = probes
      expect(atClose).toBeGreaterThan(10)
      const socketsAtClose = FakeWebSocket.instances.length
      await vi.advanceTimersByTimeAsync(180_000)
      expect(probes, 'no early probes after the first minute').toBe(atClose)
      expect(FakeWebSocket.instances.length, 'the normal backoff still retries').toBeGreaterThan(socketsAtClose)
      // Coming back to the page opens a fresh window.
      await vi.advanceTimersByTimeAsync(0)
      document.dispatchEvent(new Event('visibilitychange'))
      await vi.advanceTimersByTimeAsync(5_000)
      expect(probes, 'probes resume after a wake').toBeGreaterThan(atClose)
      stop()
    } finally {
      FakeWebSocket.autoClose = false
      vi.useRealTimers()
    }
  })
})
