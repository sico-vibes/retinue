// The terminal hub is the bridge between the daemon's live frames and an xterm view. These tests pin
// the three rules the daemon's contract needs (Lane W, 28 November 2026): output that arrives before
// a view is held and replayed, a view is first painted from `terminal.state` and does not repeat what
// the ring already holds, and a gap repaints from the ring.
import { beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => {
  const listeners = {
    output: [] as Array<(value: { id: string; seq: number; data: string }) => void>,
    exit: [] as Array<(value: { id: string; exitCode: number | null }) => void>,
    gap: [] as Array<(value: { id: string; from: number; to: number }) => void>,
    changed: [] as Array<(value: { id: string; status: string }) => void>,
  }
  const state = new Map<string, { history: string; seq: number }>()
  const fail = { value: false }
  const failListen = { value: false }
  const deferState = { resolve: null as ((value: { terminal: { id: string }; history: string; seq: number }) => void) | null }
  const unsubscribed = { count: 0 }
  return { listeners, state, fail, failListen, deferState, unsubscribed }
})

vi.mock('../tauri', () => ({
  listenForTerminalOutput: async (handler: (value: { id: string; seq: number; data: string }) => void) => {
    h.listeners.output.push(handler)
    return () => { h.unsubscribed.count += 1; const i = h.listeners.output.indexOf(handler); if (i >= 0) h.listeners.output.splice(i, 1) }
  },
  listenForTerminalExit: async (handler: (value: { id: string; exitCode: number | null }) => void) => {
    if (h.failListen.value) throw new Error('bridge unavailable')
    h.listeners.exit.push(handler)
    return () => { h.unsubscribed.count += 1; const i = h.listeners.exit.indexOf(handler); if (i >= 0) h.listeners.exit.splice(i, 1) }
  },
  listenForTerminalGap: async (handler: (value: { id: string; from: number; to: number }) => void) => {
    h.listeners.gap.push(handler)
    return () => { h.unsubscribed.count += 1; const i = h.listeners.gap.indexOf(handler); if (i >= 0) h.listeners.gap.splice(i, 1) }
  },
  listenForTerminalChanged: async (handler: (value: { id: string; status: string }) => void) => {
    h.listeners.changed.push(handler)
    return () => { h.unsubscribed.count += 1; const i = h.listeners.changed.indexOf(handler); if (i >= 0) h.listeners.changed.splice(i, 1) }
  },
  terminalState: async (id: string) => {
    if (h.deferState.resolve) {
      return new Promise((resolve) => {
        const previous = h.deferState.resolve
        h.deferState.resolve = (value) => { h.deferState.resolve = null; resolve(value) }
        void previous
      })
    }
    if (h.fail.value) throw new Error('The terminal has closed.')
    const reply = h.state.get(id)
    if (!reply) throw new Error('The terminal has closed.')
    return { terminal: { id }, history: reply.history, seq: reply.seq }
  },
}))

const settle = () => new Promise((resolve) => setTimeout(resolve, 0))

async function freshHub() {
  vi.resetModules()
  const hub = await import('./terminalHub')
  await hub.startTerminalHub()
  return hub
}

function sink() {
  const writes: string[] = []
  const exits: Array<{ id: string; exitCode: number | null }> = []
  return { writes, exits, value: { write: (data: string) => writes.push(data), exit: (exit: { id: string; exitCode: number | null }) => exits.push(exit) } }
}

beforeEach(() => {
  h.listeners.output.length = 0
  h.listeners.exit.length = 0
  h.listeners.gap.length = 0
  h.listeners.changed.length = 0
  h.state.clear()
  h.fail.value = false
  h.failListen.value = false
  h.deferState.resolve = null
  h.unsubscribed.count = 0
})

describe('terminalHub', () => {
  it('holds output that arrives before a view mounts and replays it in order', async () => {
    h.state.set('term-1', { history: 'prompt ', seq: 2 })
    const hub = await freshHub()
    h.listeners.output[0]!({ id: 'term-1', seq: 1, data: 'old' })
    h.listeners.output[0]!({ id: 'term-1', seq: 3, data: 'new' })
    const view = sink()
    hub.attachTerminal('term-1', view.value)
    await settle()
    expect(view.writes).toEqual(['prompt ', 'new'])
    expect(view.writes.join('')).not.toContain('old')
  })

  it('writes an attached view\'s frames once, and drops a sequence it already holds', async () => {
    h.state.set('term-2', { history: '', seq: 4 })
    const hub = await freshHub()
    const view = sink()
    hub.attachTerminal('term-2', view.value)
    await settle()
    h.listeners.output[0]!({ id: 'term-2', seq: 5, data: 'a' })
    h.listeners.output[0]!({ id: 'term-2', seq: 5, data: 'a again' })
    h.listeners.output[0]!({ id: 'term-2', seq: 6, data: 'b' })
    expect(view.writes).toEqual(['a', 'b'])
  })

  it('repaints from the ring after a gap', async () => {
    h.state.set('term-3', { history: 'first', seq: 1 })
    const hub = await freshHub()
    const view = sink()
    hub.attachTerminal('term-3', view.value)
    await settle()
    h.state.set('term-3', { history: 'rebuilt', seq: 9 })
    h.listeners.gap[0]!({ id: 'term-3', from: 2, to: 9 })
    await settle()
    expect(view.writes.at(-1)).toBe('rebuilt')
    expect(view.writes.join('')).toContain('first')
  })

  it('delivers an exit once, and treats a closed terminal as ended', async () => {
    h.state.set('term-4', { history: '', seq: 0 })
    const hub = await freshHub()
    const view = sink()
    hub.attachTerminal('term-4', view.value)
    await settle()
    h.listeners.exit[0]!({ id: 'term-4', exitCode: 0 })
    h.listeners.changed[0]!({ id: 'term-4', status: 'closed' })
    expect(view.exits).toEqual([{ id: 'term-4', exitCode: 0 }])

    h.state.set('term-5', { history: '', seq: 0 })
    const other = sink()
    hub.attachTerminal('term-5', other.value)
    await settle()
    h.listeners.changed[0]!({ id: 'term-5', status: 'closed' })
    expect(other.exits).toEqual([{ id: 'term-5', exitCode: null }])
  })

  it('keeps what it showed when the daemon no longer has the terminal', async () => {
    const hub = await freshHub()
    h.fail.value = true
    const view = sink()
    hub.attachTerminal('term-6', view.value)
    h.listeners.output[0]!({ id: 'term-6', seq: 7, data: 'live' })
    await settle()
    expect(view.writes).toEqual(['live'])
  })

  it('does not wedge resyncing when a sink detaches while a gap repaint is in flight', async () => {
    h.state.set('term-7', { history: 'init', seq: 1 })
    const hub = await freshHub()
    const first = sink()
    const detach = hub.attachTerminal('term-7', first.value)
    await settle()

    // Trigger a gap whose terminalState stays pending while the first sink detaches.
    h.deferState.resolve = () => undefined
    h.listeners.gap[0]!({ id: 'term-7', from: 2, to: 5 })
    const finishGap = h.deferState.resolve!
    detach()
    finishGap({ terminal: { id: 'term-7' }, history: 'after-gap', seq: 5 })
    await settle()

    // A newly attached sink must receive both replay and subsequent live frames.
    h.state.set('term-7', { history: 'reattached', seq: 6 })
    const second = sink()
    hub.attachTerminal('term-7', second.value)
    await settle()
    h.listeners.output[0]!({ id: 'term-7', seq: 7, data: ' live-ok' })
    expect(second.writes).toEqual(['reattached', ' live-ok'])
  })

  it('clears the cached start promise and cleans up partial listeners on failure so startTerminalHub can retry', async () => {
    vi.resetModules()
    const hub = await import('./terminalHub')
    h.failListen.value = true
    await hub.startTerminalHub()
    expect(h.listeners.output).toHaveLength(0)
    expect(h.unsubscribed.count).toBeGreaterThan(0)

    h.failListen.value = false
    await hub.startTerminalHub()
    expect(h.listeners.output).toHaveLength(1)
    expect(h.listeners.exit).toHaveLength(1)
    expect(h.listeners.gap).toHaveLength(1)
    expect(h.listeners.changed).toHaveLength(1)
  })
})
