// @vitest-environment happy-dom
// Issue #15: the dashboard webhook's Settings section.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const { rpcMock } = vi.hoisted(() => ({ rpcMock: vi.fn() }))
vi.mock('../tauri', () => ({ rpc: rpcMock, listenForDaemonEvents: vi.fn(() => () => undefined) }))

import { ExternalWebhook, normalizeWebhookStatus } from './ExternalWebhook'

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true })
let root: Root
let host: HTMLDivElement
const off = { enabled: false, url: null, hasToken: false, lastDeliveryAt: null, lastError: null, dropped: 0 }

beforeEach(() => { rpcMock.mockReset() })
afterEach(() => { if (root) act(() => root.unmount()); host?.remove(); root = undefined as unknown as Root })

async function mount() {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
  await act(async () => { root.render(<ExternalWebhook connected />) })
  await act(async () => { await Promise.resolve() })
}
const input = (label: string) => host.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`)!
const type = (node: HTMLInputElement, value: string) => act(() => {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(node, value)
  node.dispatchEvent(new Event('input', { bubbles: true }))
})
const toggle = () => host.querySelector<HTMLButtonElement>('button[aria-label="Send task-list changes to a dashboard"]')!

describe('the dashboard webhook', () => {
  it('reads a status without ever expecting the token back', () => {
    expect(normalizeWebhookStatus({ enabled: true, url: 'https://x.example/h', hasToken: true, token: 'never' })).toEqual({ enabled: true, url: 'https://x.example/h', hasToken: true, lastDeliveryAt: null, lastError: null, dropped: 0 })
    expect(normalizeWebhookStatus(null)).toBeNull()
  })

  it('stays off until an address and a token are given, then asks before turning on', async () => {
    rpcMock.mockResolvedValueOnce(off)
    await mount()
    expect(toggle().disabled).toBe(true)
    type(input('Webhook address'), 'https://dashboard.example.com/retinue')
    type(input('Webhook bearer token'), 'secret-token-123')
    expect(toggle().disabled).toBe(false)
    act(() => toggle().click())
    expect(document.body.textContent).toContain('Send task lists to dashboard.example.com?')
    expect(rpcMock).toHaveBeenCalledTimes(1)
    rpcMock.mockResolvedValueOnce({ ...off, enabled: true, url: 'https://dashboard.example.com/retinue', hasToken: true })
    const turnOn = [...document.body.querySelectorAll<HTMLButtonElement>('.blob-dialog button')].find((button) => button.textContent === 'Turn on')!
    await act(async () => { turnOn.click() })
    expect(rpcMock).toHaveBeenLastCalledWith('external.webhook.set', { enabled: true, confirm: true, url: 'https://dashboard.example.com/retinue', token: 'secret-token-123' })
    expect(toggle().getAttribute('aria-checked')).toBe('true')
    // The token field empties after saving and only says one is saved.
    expect(input('Webhook bearer token').value).toBe('')
    expect(input('Webhook bearer token').placeholder).toBe('Saved')
  })

  it('shows a failed delivery and what was dropped, and clears', async () => {
    rpcMock.mockResolvedValueOnce({ enabled: true, url: 'https://dashboard.example.com/retinue', hasToken: true, lastDeliveryAt: null, lastError: 'The dashboard answered 503.', dropped: 4 })
    await mount()
    expect(host.textContent).toContain('Failed: The dashboard answered 503.')
    expect(host.textContent).toContain('4 changes were dropped')
    rpcMock.mockResolvedValueOnce(off)
    const clear = [...host.querySelectorAll<HTMLButtonElement>('button')].find((button) => button.textContent === 'Clear')!
    await act(async () => { clear.click() })
    expect(rpcMock).toHaveBeenLastCalledWith('external.webhook.clear', {})
    expect(input('Webhook address').value).toBe('')
  })

  it('says so when the daemon refuses a change', async () => {
    rpcMock.mockResolvedValueOnce({ ...off, url: 'https://dashboard.example.com/retinue' })
    await mount()
    rpcMock.mockRejectedValueOnce(new Error('The token must be 8 to 512 characters with no spaces.'))
    type(input('Webhook bearer token'), 'short')
    const save = [...host.querySelectorAll<HTMLButtonElement>('button')].find((button) => button.textContent === 'Save')!
    await act(async () => { save.click() })
    expect(host.querySelector('[role="alert"]')?.textContent).toBe('The token must be 8 to 512 characters with no spaces.')
  })
})
