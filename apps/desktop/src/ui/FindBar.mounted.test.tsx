// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { rpc } = vi.hoisted(() => ({ rpc: vi.fn() }))
vi.mock('../tauri', () => ({ rpc }))
import { FindBar } from './FindBar'

const result = (messageId: string) => ({ messageId, sessionId: 's1' })
let host: HTMLDivElement, root: Root
const input = () => host.querySelector('input')!
const type = async (value: string) => {
  await act(async () => { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input(), value); input().dispatchEvent(new Event('input', { bubbles: true })) })
  await act(async () => { await vi.advanceTimersByTimeAsync(250) })
}
const key = (name: string, shiftKey = false) => act(async () => { input().dispatchEvent(new KeyboardEvent('keydown', { key: name, shiftKey, bubbles: true, cancelable: true })) })

beforeEach(() => {
  ;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
  vi.useFakeTimers(); rpc.mockReset(); host = document.body.appendChild(document.createElement('div')); root = createRoot(host)
})
afterEach(async () => { await act(async () => root.unmount()); host.remove(); vi.useRealTimers() })

describe('find in the conversation', () => {
  it('goes to the newest match, steps through the rest and says where it is', async () => {
    const onGo = vi.fn(), onClose = vi.fn()
    rpc.mockResolvedValue({ results: [result('m3'), result('m2'), result('m1')], truncated: false })
    await act(async () => root.render(<FindBar sessionId="s1" onGo={onGo} onClose={onClose} />))
    expect(document.activeElement).toBe(input())
    await type('parser')
    expect(rpc).toHaveBeenCalledWith('search.messages', { query: 'parser', sessionId: 's1' })
    expect(onGo).toHaveBeenLastCalledWith(result('m3'))
    await key('Enter')
    expect(onGo).toHaveBeenLastCalledWith(result('m2'))
    expect(host.querySelector('[role="status"]')?.textContent).toBe('2 of 3')
    await key('Enter', true); await key('Enter', true)
    expect(onGo).toHaveBeenLastCalledWith(result('m1'))
    await key('Escape')
    expect(onClose).toHaveBeenCalled()
  })

  it('says when nothing matches and when the search failed', async () => {
    rpc.mockResolvedValue({ results: [] })
    await act(async () => root.render(<FindBar sessionId="s1" onGo={vi.fn()} onClose={vi.fn()} />))
    await type('nowhere')
    expect(host.querySelector('[role="status"]')?.textContent).toBe('No matches')
    rpc.mockRejectedValue(new Error('offline'))
    await type('again')
    expect(host.querySelector('[role="status"]')?.textContent).toBe('Search did not work')
  })
})
