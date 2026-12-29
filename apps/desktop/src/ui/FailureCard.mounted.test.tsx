// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Runtime } from '../types'
import { turnStopCopy } from './conversation'
import { FailureCard, failureTitle, type FailureWays } from './FailureCard'

const h = vi.hoisted(() => ({ rpc: vi.fn() }))
vi.mock('../tauri', async (original) => ({ ...await original<object>(), rpc: h.rpc }))
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
let host: HTMLDivElement
let root: Root
beforeEach(() => { h.rpc.mockReset().mockImplementation(async (method: string) => method === 'turn.errorDetails' ? { text: 'facts' } : {}); host = document.createElement('div'); document.body.append(host); root = createRoot(host) })
afterEach(() => { act(() => root.unmount()); host.remove() })
const codex = { id: 'r', provider: 'codex' } as Runtime
const show = async (activity: Record<string, unknown>, props: { onRetry?: () => void; ways?: FailureWays } = {}) => {
  await act(async () => { root.render(<FailureCard id="f" activity={activity} friendly={turnStopCopy(activity)} time={null} runtime={codex} sessionId="s" turnId="t" onTroubleshoot={vi.fn()} {...props} />) })
}
const buttons = () => [...host.querySelectorAll<HTMLButtonElement>('.turn-error-actions button')]
const primaries = () => buttons().filter((button) => button.className.includes('primary')).map((button) => button.textContent)

describe('the failure card', () => {
  it('names the agent that stopped and makes trying again the one filled button', async () => {
    const onRetry = vi.fn()
    await show({ failureClass: 'process_exited', message: 'process is unavailable' }, { onRetry })
    expect(host.querySelector('strong')?.textContent).toBe('Codex stopped unexpectedly')
    expect(host.querySelector('.turn-error-next')?.textContent).toBe('Your message is kept. Try again sends it once more.')
    expect(primaries()).toEqual(['Try again'])
    expect(buttons().at(-1)?.textContent).toBe('Try again')
    act(() => buttons().at(-1)!.click())
    expect(onRetry).toHaveBeenCalledOnce()
  })

  it('promises nothing about sending again when Retinue cannot send it', async () => {
    await show({ failureClass: 'process_exited', delivery: 'unknown' })
    expect(host.textContent).not.toContain('Your message is kept')
    expect(host.textContent).not.toContain('Try again')
    expect(host.querySelector('.activity-delivery-note')).not.toBeNull()
  })

  it('offers the logs beside trying again on an internal failure', async () => {
    await show({ failureClass: 'internal' }, { onRetry: vi.fn() })
    expect(buttons().map((button) => button.textContent)).toEqual(['Ask the CEO', 'Open logs', 'Try again'])
    expect(primaries()).toEqual(['Try again'])
  })

  it('leads out of a full conversation, and shows no button for a way the window cannot take', async () => {
    const ways = { 'new-conversation': vi.fn(), 'hand-over': vi.fn() }
    await show({ failureClass: 'context' }, { onRetry: vi.fn(), ways })
    expect(buttons().map((button) => button.textContent)).toEqual(['Ask the CEO', 'Hand over', 'Continue in a new conversation'])
    act(() => buttons()[2]!.click())
    expect(ways['new-conversation']).toHaveBeenCalledOnce()
    await show({ failureClass: 'context' }, { onRetry: vi.fn() })
    expect(primaries()).toEqual([])
  })

  it('keeps the code and the copy in the menu', async () => {
    await show({ failureClass: 'internal', step: 'turn/start' })
    expect(host.textContent).not.toContain('turn/start')
    act(() => host.querySelector<HTMLButtonElement>('[aria-haspopup="menu"]')!.click())
    expect(host.querySelector('[role="menu"]')?.textContent).toContain('internal · turn/start')
    const writeText = vi.spyOn(navigator.clipboard, 'writeText').mockResolvedValue()
    await act(async () => { host.querySelector<HTMLButtonElement>('.copy-details')!.click() })
    expect(writeText).toHaveBeenCalledWith('facts')
    expect(host.querySelector('.copy-details')?.textContent).toBe('Copied')
  })

  it('leaves a title that names no agent alone', () => {
    expect(failureTitle('This conversation is full.', 'codex')).toBe('This conversation is full')
    expect(failureTitle('Something went wrong. Try again.', 'codex')).toBe('Something went wrong. Try again.')
    expect(failureTitle('The coding agent took too long.', null)).toBe('The coding agent took too long')
  })
})
