import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { everyWhileVisible } from './visiblePoll'

function fakeDocument() {
  const listeners = new Set<() => void>()
  const doc = {
    visibilityState: 'visible' as DocumentVisibilityState,
    addEventListener: (_: string, fn: () => void) => { listeners.add(fn) },
    removeEventListener: (_: string, fn: () => void) => { listeners.delete(fn) },
  }
  const set = (state: DocumentVisibilityState) => { doc.visibilityState = state; for (const fn of listeners) fn() }
  return { doc: doc as unknown as Document, set, listeners }
}

describe('everyWhileVisible', () => {
  beforeEach(() => { vi.useFakeTimers() })
  afterEach(() => { vi.useRealTimers() })

  it('reads on every tick while the window shows', () => {
    const { doc } = fakeDocument()
    const read = vi.fn()
    const stop = everyWhileVisible(read, 1000, doc)
    vi.advanceTimersByTime(3000)
    expect(read).toHaveBeenCalledTimes(3)
    stop()
  })

  it('rests while hidden and reads once when the window shows again', () => {
    const { doc, set } = fakeDocument()
    const read = vi.fn()
    const stop = everyWhileVisible(read, 1000, doc)
    set('hidden')
    vi.advanceTimersByTime(10_000)
    expect(read).not.toHaveBeenCalled()
    set('visible')
    expect(read).toHaveBeenCalledTimes(1)
    stop()
  })

  it('does not read on showing again when no tick was missed', () => {
    const { doc, set } = fakeDocument()
    const read = vi.fn()
    const stop = everyWhileVisible(read, 1000, doc)
    set('hidden')
    set('visible')
    expect(read).not.toHaveBeenCalled()
    stop()
  })

  it('stops reading and listening after cleanup', () => {
    const { doc, listeners } = fakeDocument()
    const read = vi.fn()
    everyWhileVisible(read, 1000, doc)()
    vi.advanceTimersByTime(5000)
    expect(read).not.toHaveBeenCalled()
    expect(listeners.size).toBe(0)
  })
})
