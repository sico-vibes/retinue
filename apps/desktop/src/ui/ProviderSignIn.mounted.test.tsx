// @vitest-environment happy-dom
// In-app sign-in for Antigravity and Grok Build (owner, 3 December 2026).
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ProviderSignIn, failureSentence, safeSignInUrl } from './ProviderSignIn'
import { SignInHelp } from './SignInHelp'

const h = vi.hoisted(() => ({ rpc: vi.fn(), listen: vi.fn(), open: vi.fn(), terminal: vi.fn() }))
vi.mock('../tauri', () => ({ rpc: h.rpc, listenForDaemonEvents: h.listen, runtimeTerminal: h.terminal }))
vi.mock('./openSafeLink', () => ({ openSafeLink: h.open }))

function mount(node: ReactNode) {
  const host = document.createElement('div')
  document.body.append(host)
  const root: Root = createRoot(host)
  act(() => { root.render(node) })
  return { host, async settle() { await act(async () => { for (let index = 0; index < 4; index++) await Promise.resolve() }) }, unmount() { act(() => root.unmount()); host.remove() } }
}
const views: Array<{ unmount: () => void }> = []
afterEach(() => { for (const view of views.splice(0)) view.unmount() })
beforeEach(() => { for (const mock of Object.values(h)) mock.mockReset(); h.listen.mockResolvedValue(() => undefined); h.open.mockResolvedValue(undefined) })

const button = (host: HTMLElement, text: string) => [...host.querySelectorAll('button')].find((item) => item.textContent?.includes(text)) as HTMLButtonElement | undefined

describe('in-app sign-in', () => {
  it('signs in to Antigravity: opens the link once, sends the pasted code, and says so only after the check', async () => {
    const onSignedIn = vi.fn()
    let push: (event: { type: string; payload?: unknown }) => void = () => undefined
    h.listen.mockImplementation(async (handler: typeof push) => { push = handler; return () => undefined })
    const waiting = { flowId: 'f1', provider: 'antigravity', phase: 'waiting', url: 'https://accounts.google.com/o/oauth2/v2/auth?state=x', needsCode: true }
    h.rpc.mockImplementation(async (method: string) => {
      if (method === 'account.signIn.start') return waiting
      if (method === 'account.signIn.submit') return { ...waiting, phase: 'verifying' }
      if (method === 'account.signIn.status') return { ...waiting, phase: 'succeeded' }
      throw new Error(method)
    })
    const view = mount(<ProviderSignIn provider="antigravity" onSignedIn={onSignedIn} />); views.push(view)
    await act(async () => { button(view.host, 'Sign in to Antigravity')!.click() })
    await view.settle()
    expect(h.open).toHaveBeenCalledTimes(1)
    expect(button(view.host, 'Open sign-in page')).toBeTruthy()
    const input = view.host.querySelector<HTMLInputElement>('input[aria-label="Antigravity sign-in code"]')!
    await act(async () => { const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!; set.call(input, '  4/0AbCdE  '); input.dispatchEvent(new Event('input', { bubbles: true })) })
    await act(async () => { button(view.host, 'Continue')!.click() })
    await view.settle()
    expect(h.rpc).toHaveBeenCalledWith('account.signIn.submit', { flowId: 'f1', code: '4/0AbCdE' })
    expect(view.host.querySelector('[data-sign-in="verifying"]')).not.toBeNull()
    expect(view.host.textContent).not.toContain('Signed in')
    await act(async () => { push({ type: 'account.signIn.changed', payload: { provider: 'antigravity', flowId: 'f1', phase: 'succeeded' } }) })
    await view.settle()
    expect(view.host.querySelector('[data-sign-in="succeeded"]')?.textContent).toBe('Signed in to Antigravity.')
  })

  it('shows Grok Build its device code with no code field', async () => {
    h.rpc.mockResolvedValue({ flowId: 'g1', provider: 'grok', phase: 'waiting', url: 'https://accounts.x.ai/device', userCode: 'WDJB-MJHT', needsCode: false })
    const view = mount(<ProviderSignIn provider="grok" />); views.push(view)
    await act(async () => { button(view.host, 'Sign in to Grok Build')!.click() })
    await view.settle()
    expect(view.host.querySelector('[data-sign-in-code]')?.textContent).toBe('WDJB-MJHT')
    expect(view.host.querySelector('input')).toBeNull()
  })

  it('never shows or opens a link that is not https', async () => {
    h.rpc.mockResolvedValue({ flowId: 'f2', provider: 'antigravity', phase: 'waiting', url: 'javascript:alert(1)', needsCode: true })
    const view = mount(<ProviderSignIn provider="antigravity" />); views.push(view)
    await act(async () => { button(view.host, 'Sign in to Antigravity')!.click() })
    await view.settle()
    expect(h.open).not.toHaveBeenCalled()
    expect(button(view.host, 'Open sign-in page')).toBeUndefined()
    expect(safeSignInUrl('http://accounts.google.com')).toBeNull()
  })

  it('never puts the pasted code into an error', async () => {
    h.rpc.mockImplementation(async (method: string) => {
      if (method === 'account.signIn.start') return { flowId: 'f3', provider: 'antigravity', phase: 'waiting', url: 'https://accounts.google.com/x', needsCode: true }
      throw new Error('bad code SECRET-CODE-123')
    })
    const view = mount(<ProviderSignIn provider="antigravity" />); views.push(view)
    await act(async () => { button(view.host, 'Sign in to Antigravity')!.click() })
    await view.settle()
    const input = view.host.querySelector<HTMLInputElement>('input')!
    await act(async () => { const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!; set.call(input, 'SECRET-CODE-123'); input.dispatchEvent(new Event('input', { bubbles: true })) })
    await act(async () => { button(view.host, 'Continue')!.click() })
    await view.settle()
    expect(view.host.querySelector('[role="alert"]')?.textContent).toBe('That code was not accepted. Copy it again from the browser.')
    expect(view.host.textContent).not.toContain('SECRET-CODE-123')
  })

  it('says why a failed sign-in stopped and offers Try again', async () => {
    h.rpc.mockResolvedValue({ flowId: 'f4', provider: 'grok', phase: 'failed', reason: 'no_link', needsCode: false })
    const view = mount(<ProviderSignIn provider="grok" />); views.push(view)
    await act(async () => { button(view.host, 'Sign in to Grok Build')!.click() })
    await view.settle()
    expect(view.host.textContent).toContain(failureSentence('no_link', 'Grok Build'))
    expect(button(view.host, 'Try again')).toBeTruthy()
  })

  it('keeps the terminal sign-in for Claude Code, Codex and OpenCode', () => {
    const view = mount(<SignInHelp provider="codex" />); views.push(view)
    expect(button(view.host, 'Sign in to Codex')).toBeTruthy()
    expect(view.host.querySelector('[data-sign-in]')).toBeNull()
    const agy = mount(<SignInHelp provider="antigravity" />); views.push(agy)
    expect(agy.host.querySelector('[data-sign-in="idle"]')).not.toBeNull()
  })
})
