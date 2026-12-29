// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Session } from '../types'
import { proBadgeFor, ProStatusIcon } from './ProBadge'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
let host: HTMLDivElement
let root: Root
beforeEach(() => { vi.useFakeTimers(); host = document.createElement('div'); document.body.append(host); root = createRoot(host) })
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers() })
const stopped = (items: { text: string; status: string }[]) => ({ state: 'idle', turns: [{ id: 't', plan: { items } }] }) as unknown as Session

describe('the status mark of a conversation', () => {
  it('ticks only a finished result nobody has read', () => {
    expect(proBadgeFor({ state: 'idle' }, false, { unread: true }).tone).toBe('done')
    expect(proBadgeFor({ state: 'idle' }, false).tone).toBe('idle')
    expect(proBadgeFor({ state: 'error' }, false, { unread: true }).tone).toBe('bad')
  })

  it('says how far a plan got when work stopped before its end', () => {
    const steps = ['completed', 'completed', 'in_progress', 'pending'].map((status, index) => ({ text: `Step ${index}`, status }))
    expect(proBadgeFor(stopped(steps), false, { unread: true })).toEqual({ tone: 'open', label: '2 of 4' })
    expect(proBadgeFor(stopped(steps.slice(0, 2)), false, { unread: true }).tone).toBe('done')
  })

  it('fades the tick out once it is read, then draws nothing', () => {
    act(() => root.render(<ProStatusIcon tone="idle" label="Idle" />))
    expect(host.innerHTML).toBe('')
    act(() => root.render(<ProStatusIcon tone="done" label="Finished" />))
    expect(host.querySelector('.pro-status.done')).not.toBeNull()
    act(() => root.render(<ProStatusIcon tone="idle" label="Idle" />))
    expect(host.querySelector('.pro-status.leaving')).not.toBeNull()
    act(() => { vi.advanceTimersByTime(200) })
    expect(host.innerHTML).toBe('')
  })
})
