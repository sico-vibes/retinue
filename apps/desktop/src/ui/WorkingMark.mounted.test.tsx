// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { WorkingMark } from './WorkingMark'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

describe('WorkingMark', () => {
  let host: HTMLDivElement
  let root: Root
  beforeEach(() => { vi.useFakeTimers(); vi.setSystemTime(new Date('2026-12-23T12:00:00Z')); host = document.createElement('div'); document.body.append(host); root = createRoot(host) })
  afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers() })
  const words = () => host.querySelector('.working-words')?.textContent
  const time = () => host.querySelector('.working-time')?.textContent
  const since = '2026-12-23T11:57:00Z'

  it('counts from the start of the turn, so opening the conversation again does not restart it', () => {
    act(() => root.render(<WorkingMark label="Ada is working" since={since} />))
    expect(time()).toBe('3m 0s')
    act(() => { vi.advanceTimersByTime(5_000) })
    expect(time()).toBe('3m 5s')
    act(() => root.render(<WorkingMark key="again" label="Ada is working" since={since} />))
    expect(time()).toBe('3m 5s')
  })

  it('shows no time when the start is not known', () => {
    act(() => root.render(<WorkingMark label="Starting Ada…" since="not a date" />))
    expect(host.querySelector('.working-time')).toBeNull()
  })

  it('never flashes a step that is gone in a moment, and lands on the newest one', () => {
    act(() => root.render(<WorkingMark label="Running npm test" kind="command" />))
    act(() => root.render(<WorkingMark label="Reading a.ts" kind="read" />))
    act(() => { vi.advanceTimersByTime(200) })
    act(() => root.render(<WorkingMark label="Reading b.ts" kind="read" />))
    expect(words()).toBe('Running npm test')
    act(() => { vi.advanceTimersByTime(500) })
    expect(words()).toBe('Reading b.ts')
  })

  it('keeps a finished step through a short pause instead of switching to the name and back', () => {
    act(() => root.render(<WorkingMark label="Running npm test" kind="command" />))
    act(() => root.render(<WorkingMark label="Ada is working" />))
    act(() => { vi.advanceTimersByTime(1_000) })
    expect(words()).toBe('Running npm test')
    act(() => { vi.advanceTimersByTime(600) })
    expect(words()).toBe('Ada is working')
  })
})
