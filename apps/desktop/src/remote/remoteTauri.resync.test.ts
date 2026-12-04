// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { DaemonEvent } from '../types'

class FakeWebSocket {
  static instances: FakeWebSocket[] = []
  onopen: (() => void) | null = null
  onmessage: ((event: { data: string }) => void) | null = null
  onclose: (() => void) | null = null
  onerror: (() => void) | null = null
  sent: string[] = []

  constructor(_url: string) {
    FakeWebSocket.instances.push(this)
  }

  send(data: string) { this.sent.push(data) }
  close() {}
  emitOpen() { this.onopen?.() }
  emitMessage(payload: unknown) { this.onmessage?.({ data: JSON.stringify(payload) }) }
}

const originalWebSocket = globalThis.WebSocket
const originalFetch = globalThis.fetch

beforeEach(() => {
  FakeWebSocket.instances = []
  localStorage.clear()
  vi.stubGlobal('WebSocket', FakeWebSocket)
})

afterEach(() => {
  vi.stubGlobal('WebSocket', originalWebSocket)
  vi.stubGlobal('fetch', originalFetch)
  vi.restoreAllMocks()
})

describe('remoteTauri replay.gap resync', () => {
  it('updates the cursor from app.snapshot and notifies listeners with replay.gap on replayAvailable:false', async () => {
    vi.resetModules()
    const fetchMock = vi.fn(async () => ({
      ok: true,
      status: 200,
      json: async () => ({ ok: true, result: { sequence: 88, agents: [], sessions: [], runtimes: [], permissions: [] } }),
    }))
    vi.stubGlobal('fetch', fetchMock)

    const { listenForDaemonEvents } = await import('./remoteTauri')
    const received: DaemonEvent[] = []
    const unlisten = await listenForDaemonEvents((event) => received.push(event))

    const ws = FakeWebSocket.instances[0]!
    ws.emitOpen()
    ws.emitMessage({ replayAvailable: false })
    await new Promise((resolve) => setTimeout(resolve, 0))

    expect(received.some((event) => event.type === 'replay.gap')).toBe(true)
    expect(localStorage.getItem('retinue.remote.cursor')).toBe('88')
    unlisten()
  })
})
