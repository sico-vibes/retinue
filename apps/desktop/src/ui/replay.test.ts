// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import type { DaemonEvent, Snapshot } from '../types'
import { REPLAY_CHUNK, applyReplay, nextFrame, readReplay, reduceReplay, replayChunks } from './replay'

const snapshot = (sequence = 0): Snapshot => ({ sequence, sessions: [] })
const changed = (sequence: number, id = 'session-codex'): DaemonEvent => ({
  sequence, type: 'session.changed', payload: { session: { id, state: 'working', title: `Turn ${sequence}` } },
})

describe('replay chunks', () => {
  it('splits a long replay into chunks and keeps an empty one empty', () => {
    expect(replayChunks([], 200)).toEqual([])
    expect(replayChunks([changed(1), changed(2), changed(3)], 2).map((chunk) => chunk.length)).toEqual([2, 1])
    expect(replayChunks(Array.from({ length: 450 }, (_, index) => changed(index + 1)), 200).map((chunk) => chunk.length)).toEqual([200, 200, 50])
  })

  it('folds a batch with the same reducer the live path uses, in order', () => {
    const next = reduceReplay(snapshot(), [changed(1), changed(2), changed(3)])
    expect(next.sequence).toBe(3)
    expect(next.sessions?.map((session) => session.title)).toEqual(['Turn 3'])
  })
})

describe('applying a replay', () => {
  it('publishes once per chunk and yields between chunks, so the window paints', async () => {
    const events = Array.from({ length: 450 }, (_, index) => changed(index + 1))
    const publish = vi.fn()
    const yieldFrame = vi.fn(async () => undefined)
    const each = vi.fn()
    const done = await applyReplay(snapshot(), events, publish, { yieldFrame, each, chunk: 200 })

    expect(publish).toHaveBeenCalledTimes(3)
    expect(yieldFrame).toHaveBeenCalledTimes(2)
    expect(each.mock.calls.map(([chunk]) => chunk.length)).toEqual([200, 200, 50])
    expect(publish.mock.calls.map(([state]) => state.sequence)).toEqual([200, 400, 450])
    expect(done.sequence).toBe(450)
    // Every event was applied exactly once: the last title is the last event's.
    expect(done.sessions?.[0]?.title).toBe('Turn 450')
  })

  it('applies a short replay in one chunk without yielding', async () => {
    const publish = vi.fn()
    const yieldFrame = vi.fn(async () => undefined)
    await applyReplay(snapshot(), [changed(1), changed(2)], publish, { yieldFrame })
    expect(publish).toHaveBeenCalledTimes(1)
    expect(yieldFrame).not.toHaveBeenCalled()
  })

  it('leaves the snapshot untouched when there is nothing to replay', async () => {
    const initial = snapshot(7)
    const publish = vi.fn()
    await expect(applyReplay(initial, [], publish)).resolves.toBe(initial)
    expect(publish).not.toHaveBeenCalled()
  })

  it('wraps the animation frame into a promise, and falls back where there is none', async () => {
    await expect(nextFrame()).resolves.toBeUndefined()
    const original = window.requestAnimationFrame
    window.requestAnimationFrame = undefined as unknown as typeof window.requestAnimationFrame
    try {
      await expect(nextFrame()).resolves.toBeUndefined()
    } finally {
      window.requestAnimationFrame = original
    }
  })
})

describe('reading a replay', () => {
  it('pages until a short batch and keeps every event in order', async () => {
    const first = Array.from({ length: 1000 }, (_, index) => changed(index + 1))
    const second = [changed(1001), changed(1002)]
    const read = vi.fn()
      .mockResolvedValueOnce({ events: first, replayAvailable: true })
      .mockResolvedValueOnce({ events: second, replayAvailable: true })
    const plan = await readReplay(read, 0)
    expect(plan.freshSnapshot).toBe(false)
    expect(plan.events).toHaveLength(1002)
    expect(plan.events.map((event) => event.sequence)).toEqual([...first, ...second].map((event) => event.sequence))
    expect(read.mock.calls).toEqual([[0], [1000]])
  })

  it('asks for a fresh snapshot when the cursor is older than the daemon keeps', async () => {
    const plan = await readReplay(async () => ({ events: [], replayAvailable: false }), 4)
    expect(plan).toEqual({ events: [], freshSnapshot: true })
  })

  it('never loops forever on a daemon that always answers a full page', async () => {
    const read = vi.fn(async (after: number) => ({ events: Array.from({ length: 1000 }, (_, index) => changed(after + index + 1)) }))
    const plan = await readReplay(read, 0, 3)
    expect(read).toHaveBeenCalledTimes(3)
    expect(plan.freshSnapshot).toBe(true)
  })

  it('treats a missing events array as the end of the replay', async () => {
    const plan = await readReplay(async () => ({ replayAvailable: true }), 12)
    expect(plan).toEqual({ events: [], freshSnapshot: false })
  })

  it('chunks at the size the window applies between paints', () => {
    expect(REPLAY_CHUNK).toBe(200)
  })
})
