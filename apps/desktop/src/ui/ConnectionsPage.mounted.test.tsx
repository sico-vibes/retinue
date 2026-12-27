// @vitest-environment happy-dom
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const rpc = vi.fn()
vi.mock('../tauri', () => ({
  rpc: (method: string, params: unknown) => rpc(method, params),
  listenForDaemonEvents: async () => () => undefined,
}))

// "Access reset" is a passing note now, not a line that pushes the page (B-15).
const toast = vi.fn()
vi.mock('./parts', async (original) => ({ ...await original<typeof import('./parts')>(), toast: (...args: unknown[]) => toast(...args) }))

const { ConnectionsPage, normalizeExternalStatus, normalizeExternalUsage, usedAgo } = await import('./ConnectionsPage')
const { clientLabel, outsideSender } = await import('./messageOrigin')

let root: Root | null = null
let host: HTMLDivElement | null = null
afterEach(() => { if (root) act(() => root!.unmount()); root = null; host?.remove(); host = null; rpc.mockReset() })

async function mount(node: ReactNode) {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
  await act(async () => { root!.render(node) })
  await act(async () => { await Promise.resolve(); await Promise.resolve() })
  return host
}
const settle = () => act(async () => { await Promise.resolve(); await Promise.resolve() })

const off = { enabled: false, tier: 'chat', endpointPath: null, bridgePath: 'C:/Data/retinue-mcp.exe', command: 'claude mcp add retinue -- "C:/Data/retinue-mcp.exe" mcp-server --endpoint "C:/Data/external-mcp.json"', lastCallAt: null, lastClient: null }

// Wave 14: Settings › Connections, the Retinue MCP.
describe('Retinue MCP settings', () => {
  it('reads only a well-formed status and names the client plainly', () => {
    expect(normalizeExternalStatus({ ...off, tier: 'root' })?.tier).toBe('chat')
    expect(normalizeExternalStatus({ tier: 'chat' })).toBeNull()
    expect(normalizeExternalStatus(null)).toBeNull()
    expect(clientLabel('claude-code')).toBe('Claude Code')
    expect(clientLabel('cc')).toBe('Claude Code')
    expect(clientLabel('cursor')).toBe('cursor')
    expect(clientLabel(null)).toBe('an MCP client')
    const now = Date.parse('2026-10-29T12:00:00Z')
    expect(usedAgo('2026-10-29T11:59:40Z', now)).toBe('just now')
    expect(usedAgo('2026-10-29T11:55:00Z', now)).toBe('5 min ago')
    expect(usedAgo('2026-10-29T09:00:00Z', now)).toBe('3 h ago')
    expect(usedAgo('not a date', now)).toBeNull()
  })

  it('shows the local usage summary and refuses an unshaped one', async () => {
    expect(normalizeExternalUsage({ calls: 3 })).toBeNull()
    expect(normalizeExternalUsage({ localOnly: false, calls: 3, tools: [] })).toBeNull()
    const summary = {
      localOnly: true, days: 30, calls: 5, failures: 1, failureRate: 0.2, lastAt: new Date().toISOString(),
      tools: [{ tool: 'wait_for_turn', calls: 3, errors: 1, failureRate: 1 / 3, avgMs: 9000, maxMs: 600000 }],
      slowest: [{ tool: 'wait_for_turn', calls: 3, errors: 1, failureRate: 1 / 3, avgMs: 9000, maxMs: 600000 }],
    }
    rpc.mockImplementation(async (method: string) => {
      if (method === 'external.status') return { ...off, enabled: true, lastCallAt: new Date().toISOString() }
      if (method === 'external.clients.list') return []
      if (method === 'external.usage') return summary
      throw new Error(`unexpected ${method}`)
    })
    const view = await mount(<ConnectionsPage connected />)
    expect(view.textContent).toContain('5 calls in the last 30 days')
    // The figures wait behind the one line (C-10 puts the list of calls first).
    await act(async () => { [...view.querySelectorAll<HTMLButtonElement>('.settings-fold-head')].find((head) => head.textContent?.includes('5 calls'))!.click() })
    expect(view.textContent).toContain('wait_for_turn')
    expect(view.textContent).toContain('This summary is never uploaded')
  })

  it('marks a message sent through the MCP, at the top level or in meta', () => {
    expect(outsideSender({ role: 'user', origin: { kind: 'mcp', client: 'claude-code' } })).toBe('Claude Code')
    expect(outsideSender({ role: 'user', meta: { origin: { kind: 'mcp', client: 'MCP' } } })).toBe('an MCP client')
    expect(outsideSender({ role: 'user', meta: { origin: { kind: 'remote' } } })).toBeNull()
    expect(outsideSender({ role: 'user' })).toBeNull()
  })

  it('turns on only after the owner picks a level in the dialog, then shows the connect command', async () => {
    rpc.mockImplementation(async (method: string, params: Record<string, unknown>) => {
      if (method === 'external.status') return off
      if (method === 'external.enable') return { ...off, enabled: true, tier: params.tier, endpointPath: 'C:/Data/external-mcp.json' }
      throw new Error(`unexpected ${method}`)
    })
    const view = await mount(<ConnectionsPage connected />)
    const toggle = view.querySelector<HTMLButtonElement>('[role="switch"]')!
    expect(toggle.getAttribute('aria-checked')).toBe('false')
    expect(view.textContent).not.toContain('claude mcp add')
    await act(async () => { toggle.click() }); await settle()
    expect(rpc).not.toHaveBeenCalledWith('external.enable', expect.anything())
    const dialog = document.querySelector('.connect-consent')!
    expect(dialog.querySelector('[role="radio"][aria-checked="true"]')?.textContent).toContain('Chat')
    const operator = [...dialog.querySelectorAll<HTMLButtonElement>('[role="radio"]')].find((choice) => choice.textContent?.includes('Operator'))!
    await act(async () => { operator.click() })
    await act(async () => { dialog.querySelector<HTMLButtonElement>('.primary-button')!.click() }); await settle()
    expect(rpc).toHaveBeenCalledWith('external.enable', { tier: 'operator', confirm: true })
    expect(document.querySelector('.connect-consent')).toBeNull()
    expect(view.querySelector('[role="switch"]')!.getAttribute('aria-checked')).toBe('true')
    expect(view.querySelector('.connect-command code')?.textContent).toBe(off.command)
    expect(view.textContent).toContain('Not used yet')
  })

  it('changes the level, resets access and turns off, accepting a wrapped status', async () => {
    const on = { ...off, enabled: true, lastCallAt: new Date().toISOString(), lastClient: 'claude-code' }
    rpc.mockImplementation(async (method: string, params: Record<string, unknown>) => {
      if (method === 'external.status') return on
      if (method === 'external.setTier') return { status: { ...on, tier: params.tier } }
      if (method === 'external.rotate') return on
      if (method === 'external.disable') return { ...off }
      throw new Error(`unexpected ${method}`)
    })
    const view = await mount(<ConnectionsPage connected />)
    expect(view.textContent).toContain('just now, by Claude Code')
    const view1 = [...view.querySelectorAll<HTMLButtonElement>('[role="radio"]')].find((choice) => choice.textContent?.includes('View'))!
    await act(async () => { view1.click() }); await settle()
    expect(rpc).toHaveBeenCalledWith('external.setTier', { tier: 'viewer' })
    expect(view.querySelector('[role="radio"][aria-checked="true"]')?.textContent).toContain('View')
    const reset = [...view.querySelectorAll<HTMLButtonElement>('button')].find((button) => button.textContent === 'Reset access')!
    await act(async () => { reset.click() }); await settle()
    expect(rpc).toHaveBeenCalledWith('external.rotate', {})
    expect(toast.mock.calls.flat().join(' ')).toContain('Access reset')
    await act(async () => { view.querySelector<HTMLButtonElement>('[role="switch"]')!.click() }); await settle()
    expect(rpc).toHaveBeenCalledWith('external.disable', {})
    expect(view.querySelector('[role="switch"]')!.getAttribute('aria-checked')).toBe('false')
    expect(view.querySelector('.connect-command')).toBeNull()
  })

  it('offers Full access only at the Operator level, after a confirmation, and turns it off in one click', async () => {
    const operator = { ...off, enabled: true, tier: 'operator' }
    let current: Record<string, unknown> = { ...operator, allowFullAccess: false }
    rpc.mockImplementation(async (method: string, params: Record<string, unknown>) => {
      if (method === 'external.status') return current
      if (method === 'external.setFullAccess') { current = { ...current, allowFullAccess: params.allow === true }; return current }
      if (method === 'external.setTier') { current = { ...current, tier: params.tier }; return current }
      throw new Error(`unexpected ${method}`)
    })
    const view = await mount(<ConnectionsPage connected />)
    const full = () => view.querySelector<HTMLButtonElement>('[role="switch"][aria-label="Let outside sessions give employees Full access"]')
    expect(full()!.getAttribute('aria-checked')).toBe('false')
    await act(async () => { full()!.click() }); await settle()
    // Nothing changes until the owner confirms.
    expect(rpc).not.toHaveBeenCalledWith('external.setFullAccess', expect.anything())
    const allow = [...document.querySelectorAll<HTMLButtonElement>('.full-access-consent button')].find((button) => button.textContent === 'Allow Full access')!
    await act(async () => { allow.click() }); await settle()
    expect(rpc).toHaveBeenCalledWith('external.setFullAccess', { allow: true, confirm: true })
    expect(document.querySelector('.full-access-consent')).toBeNull()
    expect(full()!.getAttribute('aria-checked')).toBe('true')
    await act(async () => { full()!.click() }); await settle()
    expect(rpc).toHaveBeenLastCalledWith('external.setFullAccess', { allow: false })
    expect(full()!.getAttribute('aria-checked')).toBe('false')
    const chat = [...view.querySelectorAll<HTMLButtonElement>('[role="radio"]')].find((choice) => choice.textContent?.includes('Chat'))!
    await act(async () => { chat.click() }); await settle()
    expect(full()).toBeNull()
    // A status from a daemon that is off never reports Full access as allowed.
    expect(normalizeExternalStatus({ ...off, allowFullAccess: true })?.allowFullAccess).toBe(false)
  })

  // 13 December 2026: the owner level has its own switch, a confirmation, and the permanent-deletion opt-out.
  it('gives the owner level only after a confirmation, then offers the deletion switch', async () => {
    let current: Record<string, unknown> = { ...off, enabled: true, tier: 'operator', ownerLevel: false }
    const settings: Record<string, unknown> = {}
    rpc.mockImplementation(async (method: string, params: Record<string, unknown>) => {
      if (method === 'external.status') return current
      if (method === 'external.setTier') { current = { ...current, tier: params.tier, ownerLevel: params.tier === 'owner' }; return current }
      if (method === 'settings.get') return settings
      if (method === 'settings.set') { settings[params.key as string] = params.value; return {} }
      throw new Error(`unexpected ${method}`)
    })
    const view = await mount(<ConnectionsPage connected />)
    const owner = () => view.querySelector<HTMLButtonElement>('[role="switch"][aria-label="Give outside sessions the owner level"]')
    const deletion = () => view.querySelector<HTMLButtonElement>('[role="switch"][aria-label="Allow permanent deletion without asking"]')
    expect(owner()!.getAttribute('aria-checked')).toBe('false')
    expect(deletion()).toBeNull()
    await act(async () => { owner()!.click() }); await settle()
    expect(rpc).not.toHaveBeenCalledWith('external.setTier', expect.anything())
    const consent = document.querySelector('.owner-level-consent')!
    expect(consent.textContent).toContain('the vault and its values')
    const give = [...consent.querySelectorAll<HTMLButtonElement>('button')].find((button) => button.textContent === 'Give the owner level')!
    await act(async () => { give.click() }); await settle()
    expect(rpc).toHaveBeenCalledWith('external.setTier', { tier: 'owner', confirm: true })
    expect(owner()!.getAttribute('aria-checked')).toBe('true')
    // Operator stays the chosen radio, since the owner level includes it.
    const checked = view.querySelector('[role="radio"][aria-checked="true"]')!
    expect(checked.textContent).toContain('Operator')
    expect(deletion()!.getAttribute('aria-checked')).toBe('false')
    await act(async () => { deletion()!.click() }); await settle()
    expect(rpc).toHaveBeenCalledWith('settings.set', { key: 'mcp.allowDeletionWithoutAsking', value: true })
    expect(deletion()!.getAttribute('aria-checked')).toBe('true')
    // Turning the owner level off goes back to Operator in one click.
    await act(async () => { owner()!.click() }); await settle()
    expect(rpc).toHaveBeenLastCalledWith('external.setTier', { tier: 'operator' })
    expect(deletion()).toBeNull()
    expect(normalizeExternalStatus({ ...off, tier: 'owner' })?.ownerLevel).toBe(false)
  })

  it('shows a plain problem when the daemon refuses', async () => {
    rpc.mockImplementation(async (method: string) => {
      if (method === 'external.status') return off
      if (method === 'external.webhook.status') return { enabled: false, url: null, hasToken: false, lastDeliveryAt: null, lastError: null, dropped: 0 }
      if (method === 'external.enable') throw new Error('The Retinue MCP could not be turned on.')
      throw new Error(`unexpected ${method}`)
    })
    const view = await mount(<ConnectionsPage connected />)
    await act(async () => { view.querySelector<HTMLButtonElement>('[role="switch"]')!.click() }); await settle()
    await act(async () => { document.querySelector<HTMLButtonElement>('.connect-consent .primary-button')!.click() }); await settle()
    expect(view.querySelector('[role="alert"]')?.textContent).toBe('The Retinue MCP could not be turned on.')
    expect(document.querySelector('.connect-consent')).not.toBeNull()
  })
})
