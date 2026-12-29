// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Runtime } from '../types'
import { turnStopCopy } from './conversation'
import { FailureLine, failureTitle, type FailureWays } from './FailureLine'

const h = vi.hoisted(() => ({ rpc: vi.fn() }))
vi.mock('../tauri', async (original) => ({ ...await original<object>(), rpc: h.rpc }))
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
let host: HTMLDivElement
let root: Root
beforeEach(() => { h.rpc.mockReset().mockImplementation(async (method: string) => method === 'turn.errorDetails' ? { text: 'facts' } : {}); host = document.createElement('div'); document.body.append(host); root = createRoot(host) })
afterEach(() => { act(() => root.unmount()); host.remove() })
const codex = { id: 'r', provider: 'codex' } as Runtime
let turn = 0
const show = async (activity: Record<string, unknown>, props: { onRetry?: () => void; ways?: FailureWays } = {}) => {
  await act(async () => { root.render(<FailureLine id="f" activity={activity} friendly={turnStopCopy(activity)} time={null} runtime={codex} sessionId="s" turnId={`t${(turn += 1)}`} onTroubleshoot={vi.fn()} {...props} />) })
}
const names = () => [...host.querySelectorAll<HTMLButtonElement>('.problem-line-end > button')].map((button) => button.getAttribute('aria-label'))
const press = (name: string) => act(async () => { host.querySelector<HTMLButtonElement>(`[aria-label="${name}"]`)!.click() })
const text = () => host.querySelector('.problem-line-text')?.textContent

describe('the failure line', () => {
  it('names the agent that stopped and offers trying again first', async () => {
    const onRetry = vi.fn()
    await show({ failureClass: 'process_exited', message: 'process is unavailable' }, { onRetry })
    expect(text()).toMatch(/^Codex stopped unexpectedly\./)
    expect(text()).not.toContain('Try again')
    expect(names()).toEqual(['Try again', 'Ask the CEO', 'Dismiss this error'])
    await press('Try again')
    expect(onRetry).toHaveBeenCalledOnce()
  })

  it('warns before sending again when the message may have arrived', async () => {
    await show({ failureClass: 'process_exited', delivery: 'unknown' })
    expect(text()).toContain('It may have your message, so check before sending again.')
    expect(names()).not.toContain('Try again')
  })

  it('says the daemon\'s own sentence and takes its next steps, never raw JSON', async () => {
    const problem = { code: 'thread_archived', line: 'Codex archived this conversation. Retinue is opening it again.', actions: ['retry', 'new_conversation'], healing: { state: 'healed', what: 'Retinue reopened the archived conversation.' } }
    await show({ failureClass: 'config_unsupported', message: '{"code":-32600}', problem }, { onRetry: vi.fn(), ways: { 'new-conversation': vi.fn() } })
    expect(text()).toBe(problem.line)
    expect(names()).toEqual(['Try again', 'Continue in a new conversation', 'Ask the CEO', 'Dismiss this error'])
    act(() => host.querySelector<HTMLButtonElement>('[aria-haspopup="menu"]')!.click())
    expect(host.querySelector('[role="menu"]')?.textContent).toContain('Retinue reopened the archived conversation.')
  })

  it('leads out of a full conversation, and shows no button for a way the window cannot take', async () => {
    const ways = { 'new-conversation': vi.fn(), 'hand-over': vi.fn() }
    await show({ failureClass: 'context' }, { onRetry: vi.fn(), ways })
    expect(names()).toEqual(['Continue in a new conversation', 'Hand over', 'Ask the CEO', 'Dismiss this error'])
    await press('Continue in a new conversation')
    expect(ways['new-conversation']).toHaveBeenCalledOnce()
    await show({ failureClass: 'context' }, { onRetry: vi.fn() })
    expect(names()).toEqual(['Ask the CEO', 'Dismiss this error'])
  })

  it('goes away when dismissed, and tells the daemon', async () => {
    await show({ failureClass: 'internal' })
    await press('Dismiss this error')
    expect(host.querySelector('.problem-line')).toBeNull()
    expect(h.rpc).toHaveBeenCalledWith('turn.dismiss', { sessionId: 's', turnId: `t${turn}`, dismissed: true })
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
