// @vitest-environment happy-dom
import React, { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Agent, Runtime } from '../types'
import { PROVIDER_GUIDES } from './providerGuides'
import { helpTipBubble, selectValue, viewText } from './testSelect'

vi.mock('../blob/BlobCanvas', () => ({ BlobCanvas: () => <div aria-label="Retinue onboarding companion" /> }))
const mocks = vi.hoisted(() => ({ rpc: vi.fn(), listen: vi.fn(async () => () => undefined), pick: vi.fn(), preview: vi.fn() }))
vi.mock('../tauri', () => ({ rpc: mocks.rpc, listenForDaemonEvents: mocks.listen, selectBackupImportPath: mocks.pick, previewBackupImport: mocks.preview }))
import { FirstRunOnboarding } from './FirstRunOnboarding'
import { setThemeStyle } from '../blob/retinue'

const runtime = { id: 'runtime-codex', provider: 'codex', version: '1.2', authState: 'authenticated' } as Runtime
let root: Root | null = null
let host: HTMLDivElement | null = null
function mount(props: Partial<React.ComponentProps<typeof FirstRunOnboarding>> = {}) {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
  const complete = vi.fn()
  const defaults = { runtimes: [], scanning: false, error: null, onScan: vi.fn(), onCreate: vi.fn(async () => null), onFinish: complete, onSaveName: vi.fn() }
  const render = (next: typeof props = {}) => root!.render(<FirstRunOnboarding {...defaults} {...props} {...next} />)
  act(() => render())
  return { complete, host, render }
}
function button(name: string) { return [...(host?.querySelectorAll('button') ?? [])].find((item) => item.textContent?.includes(name))! }
function input(value: string, label: string) {
  const target = [...(host?.querySelectorAll<HTMLLabelElement>('label') ?? [])].find((item) => item.textContent?.toLowerCase().startsWith(label.toLowerCase()))?.querySelector<HTMLInputElement>('input')
    ?? host?.querySelector<HTMLInputElement>('input')
  if (!target) throw new Error('Input missing: ' + label)
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(target, value)
    target.dispatchEvent(new Event('input', { bubbles: true }))
  })
}
afterEach(() => { if (root) act(() => root?.unmount()); host?.remove(); root = null; host = null; mocks.rpc.mockReset() })

describe('FirstRunOnboarding', () => {
  // 22 December 2026 (A-16): something that works comes first, then a name, then the look.
  it('starts with the coding agents and ends with the look', () => {
    mocks.rpc.mockResolvedValue({ models: [] })
    const { host: mounted } = mount({ runtimes: [runtime] })
    expect(mounted.querySelector('h1')?.textContent).toBe('Coding agents')
    expect(mounted.textContent).toContain('One is enough to start.')
    expect(mounted.querySelector('[role="group"][aria-label="Step 1 of 4"]')).not.toBeNull()
    act(() => button('Continue').click())
    expect(mounted.querySelector('h1')?.textContent).toBe('Meet your CEO')
    act(() => button('Back').click())
    expect(mounted.querySelector('h1')?.textContent).toBe('Coding agents')
  })

  // Frost was retired on 27 October 2026: onboarding offers Haze and Stone, each as a live window with one already chosen.
  it('shows Haze and Stone as windows, with a look already chosen, and saves the one it ends on', async () => {
    const { complete, host: mounted } = mount({ initialStep: 0, runtimes: [runtime] })
    act(() => button('Skip').click())
    const cards = [...mounted.querySelectorAll<HTMLElement>('.look-window-choice')]
    expect(cards.map((card) => card.dataset.look)).toEqual(['haze', 'stone'])
    expect(cards.map((card) => card.getAttribute('aria-label'))).toEqual(['Haze', 'Stone'])
    expect([...mounted.querySelectorAll<HTMLElement>('.sp-window')].map((item) => item.dataset.look)).toEqual(['haze', 'stone'])
    expect(cards.map((card) => card.getAttribute('aria-checked'))).toEqual(['true', 'false'])
    await act(async () => { cards[1].click(); await Promise.resolve() })
    expect(mocks.rpc).toHaveBeenCalledWith('settings.set', { key: 'appearance.style', value: 'stone' })
    expect(document.documentElement.dataset.style).toBe('stone')
    await act(async () => { cards[0].click(); await Promise.resolve() })
    expect(document.documentElement.dataset.style).toBe('haze')
    mocks.rpc.mockClear()
    await act(async () => { button('Start using Retinue').click(); await Promise.resolve() })
    expect(mocks.rpc).toHaveBeenCalledWith('settings.set', { key: 'appearance.style', value: 'haze' })
    expect(complete).toHaveBeenCalledOnce()
  })

  it('goes on without an agent to the name and the look', () => {
    const saveName = vi.fn()
    const { complete, host: mounted } = mount({ onSaveName: saveName })
    expect(mounted.textContent).toContain('Not found')
    act(() => button('Continue without an agent').click())
    expect(mounted.textContent).toContain('What should we call you?')
    act(() => button('Skip').click())
    expect(saveName).toHaveBeenCalledWith('')
    act(() => button('Start using Retinue').click())
    expect(complete).toHaveBeenCalledOnce()
  })

  it('has one row of buttons: a template under review takes it over, and gives it back', async () => {
    mocks.pick.mockResolvedValue('token')
    mocks.preview.mockResolvedValue({ previewId: 'p', counts: {}, warnings: [], agents: [], projects: [] })
    mocks.rpc.mockImplementation(async (method: string) => method === 'backup.import' ? {} : { models: [] })
    const { host: mounted } = mount({ initialStep: 2, runtimes: [runtime] })
    const row = () => [...mounted.querySelectorAll('.first-run-actions button')].map((item) => item.textContent)
    expect(row()).toEqual(['Back', 'Create CEO'])
    await act(async () => { button('from a template').click() })
    expect(row()).toEqual(['Cancel', 'Bring them in'])
    act(() => button('Cancel').click())
    expect(row()).toEqual(['Back', 'Create CEO'])
    await act(async () => { button('from a template').click() })
    await act(async () => { button('Bring them in').click() })
    expect(mocks.rpc).toHaveBeenCalledWith('backup.import', expect.objectContaining({ previewId: 'p' }))
    expect(mounted.textContent).toContain('What should we call you?')
    expect(row()).toEqual(['Skip', 'Continue'])
  })

  it('renders onboarding step two with found and missing agent rows', () => {
    const found = mount({ initialStep: 1, runtimes: [runtime] })
    const codex = found.host.querySelector<HTMLElement>('[data-provider="codex"]')
    expect(codex?.textContent).toContain('Signed in')
    expect(codex?.querySelector('.provider-logo')).not.toBeNull()
    act(() => root?.unmount())
    found.host.remove()
    root = null
    host = null

    const missing = mount({ initialStep: 1, runtimes: [] })
    expect(missing.host.querySelectorAll('.onboarding-runtime')).toHaveLength(5)
    expect([...missing.host.querySelectorAll('.onboarding-install')].map((item) => item.getAttribute('aria-label'))).toEqual(['Install Claude Code', 'Install Codex', 'Install OpenCode', 'Install Antigravity', 'Install Grok Build'])
    expect(missing.host.querySelector('[data-provider="claude"]')?.textContent).toContain('Not found on this Windows device')
  })

  it('asks before installing the displayed publisher release, then rescans', async () => {
    const onScan = vi.fn()
    mocks.rpc.mockImplementation(async (method: string) => {
      if (method === 'runtime.install.plan') return { plan: {
        provider: 'codex', displayName: 'Codex', mode: 'manage', version: '1.2',
        sourceHost: 'github.com', bytes: 1_000_000, digestPrefix: '9f2c41ab07de',
        digestAlgorithm: 'sha256', target: 'Retinue/agents/codex', supported: true,
        installed: { version: null, damaged: false }, autoUpdate: false,
      } }
      if (method === 'runtime.install') return { jobId: 'new-codex', version: '1.2' }
      if (method === 'runtime.install.status') return { job: { phase: 'done', version: '1.2' } }
      throw new Error(method)
    })
    const { host: mounted } = mount({ initialStep: 1, onScan })
    await act(async () => mounted.querySelector<HTMLButtonElement>('[aria-label="Install Codex"]')!.click())
    expect(mocks.rpc.mock.calls).toEqual([['runtime.install.plan', { provider: 'codex' }]])
    expect(mounted.querySelector('.agent-install')?.textContent).toContain('github.com')
    await act(async () => button('Install 1.2').click())
    expect(mocks.rpc).toHaveBeenCalledWith('runtime.install', { provider: 'codex', confirm: true, version: '1.2', digestPrefix: '9f2c41ab07de' })
    expect(onScan).toHaveBeenCalledOnce()
  })

  it('refreshes the model selection when a scan disables the selected coding agent', async () => {
    const claude: Runtime = { ...runtime, id: 'runtime-claude', provider: 'claude' }
    mocks.rpc.mockImplementation(async (_method, { runtimeId }) => ({
      runtimeId, provider: runtimeId === claude.id ? claude.provider : runtime.provider, validated: true, fallback: false,
      models: [{ id: runtimeId === claude.id ? 'claude-sonnet-5-5' : 'gpt-6-luna', displayName: 'Default model', supportedThinking: [], serviceTiers: [], isDefault: true }],
    }))
    const onCreate = vi.fn(async () => null)
    const { render } = mount({ initialStep: 2, runtimes: [runtime, claude], onCreate })
    await act(async () => undefined)
    expect(mocks.rpc).toHaveBeenCalledWith('runtime.models', { runtimeId: runtime.id })

    await act(async () => render({ runtimes: [{ ...runtime, disabled: true }, claude] }))
    expect(mocks.rpc).toHaveBeenLastCalledWith('runtime.models', { runtimeId: claude.id })
    await act(async () => button('Create CEO').click())
    expect(onCreate).toHaveBeenCalledWith(expect.objectContaining({ runtimeId: claude.id, model: 'claude-sonnet-5-5' }))
  })

  it('shows each OpenCode gateway state from the normalized runtime record', () => {
    const openCode: Runtime = { id: 'runtime-opencode', provider: 'opencode', gatewayAuthStates: { opencode: 'authenticated', 'opencode-go': 'authenticated' } }
    const { host: mounted } = mount({ initialStep: 1, runtimes: [openCode] })
    expect(mounted.querySelector('[data-provider="opencode"]')?.textContent).toContain('Zen: signed in · Go: signed in')
  })

  it('shows found agent details and sends the whole first-bot draft to create', async () => {
    mocks.rpc.mockResolvedValue({ runtimeId:'runtime-codex', provider:'codex', validated:true, fallback:false, models:[
      { id:'gpt-6-sol', displayName:'GPT-6 Sol', supportedThinking:['low','medium','high','xhigh','max','ultra'], serviceTiers:[], isDefault:true },
      { id:'gpt-6-luna', displayName:'GPT-6 Luna', supportedThinking:['low','medium','high','xhigh','max'], serviceTiers:[], isDefault:false },
    ] })
    const create = vi.fn(async () => ({ id: 'agent-1' } as Agent))
    const saveName = vi.fn()
    const { host: mounted } = mount({ runtimes: [runtime], onCreate: create, onSaveName: saveName })
    expect(mounted.textContent).toContain('1.2')
    expect(mounted.textContent).toContain('Signed in')
    await act(async () => { button('Continue').click(); await Promise.resolve(); await Promise.resolve() })
    input('Max', 'name')
    // The first bot is customised here: a portrait is already chosen, and the grid opens on request.
    expect(mounted.querySelector('.onboarding-bot-look')).toBeNull()
    act(() => button('Change look').click())
    expect(mounted.querySelector('.onboarding-bot-look')).not.toBeNull()
    vi.useFakeTimers()
    try {
      await act(async () => { button('Create CEO').click(); await Promise.resolve() })
      expect(create).toHaveBeenCalledWith(expect.objectContaining({ runtimeId: 'runtime-codex', name: 'Max', model: 'gpt-6-luna', approvalMode: 'auto', look: expect.objectContaining({ photo: expect.stringMatching(/^photo-/) }) }))
      act(() => { vi.advanceTimersByTime(700) })
    } finally { vi.useRealTimers() }
    // The CEO exists now, so there is no way back to make another.
    expect(button('Back')).toBeUndefined()
    input('Sam', 'your name')
    act(() => button('Continue').click())
    expect(saveName).toHaveBeenCalledWith('Sam')
    expect(create).toHaveBeenCalledOnce()
  })

  it('shows skeleton rows while the first agent scan is running', () => {
    const { host: mounted } = mount({ initialStep: 1, runtimes: [], scanning: true })
    expect(mounted.querySelector('.onboarding-runtimes .skeleton-row')).not.toBeNull()
    expect(mounted.querySelector('.onboarding-runtimes')?.getAttribute('aria-busy')).toBe('true')
    expect(mounted.textContent).toContain('Scanning…')
  })

  it('omits an unconfirmed version command and links to the official docs', () => {
    const { host: mounted } = mount({ runtimes: [runtime] })
    const codex = mounted.querySelector<HTMLElement>('[data-provider="codex"]')
    expect(viewText(codex ?? document.body)).toContain('Version check command not confirmed; see the official docs.')
    expect(helpTipBubble(codex)?.querySelector('.onboarding-version-note')).not.toBeNull()
    expect(helpTipBubble(codex)?.querySelector<HTMLAnchorElement>('.onboarding-doc-link')?.href).toBe(PROVIDER_GUIDES.codex.docsUrl)
    expect(codex?.querySelector('[aria-label="Copy Codex version command"]')).toBeNull()
  })

  // 22 December 2026: Claude Code 2.1.348 knew Opus 5.6 but could not run it, and the list just left it out.
  it('names models the coding agent is too old for, and lists them again once it is updated', async () => {
    const claude = { ...runtime, id: 'runtime-claude', provider: 'claude', version: '2.1.348' } as Runtime
    const row = (id: string, displayName: string) => ({ id, displayName, supportedThinking: [], serviceTiers: [], isDefault: false })
    const reply = { runtimeId: claude.id, provider: 'claude', validated: true, fallback: false }
    let updated = false
    mocks.rpc.mockImplementation(async (method: string) => {
      if (method === 'runtime.models') return updated
        ? { ...reply, models: [row('claude-sonnet-5-6', 'Sonnet 5.6')], needsUpdate: [] }
        : { ...reply, models: [row('claude-sonnet-5-5', 'Sonnet 5.5')], needsUpdate: ['Opus 5.6', 'Sonnet 5.6'] }
      return new Promise(() => undefined)
    })
    const { host: mounted, render } = mount({ initialStep: 2, runtimes: [claude] })
    await act(async () => { await Promise.resolve(); await Promise.resolve() })
    expect(mounted.textContent).toContain('Opus 5.6 and Sonnet 5.6 need a newer Claude Code.')
    act(() => button('Update Claude Code').click())
    expect(document.querySelector('.agent-install')?.textContent).toContain('Update Claude Code')
    expect(mocks.rpc).toHaveBeenCalledWith('runtime.install.plan', { provider: 'claude' })
    updated = true
    await act(async () => { render({ runtimes: [{ ...claude, version: '2.1.355' }] }); await Promise.resolve(); await Promise.resolve() })
    expect(mounted.textContent).not.toContain('a newer Claude Code')
    expect(selectValue(mounted, 'Model')).toBe('claude-sonnet-5-6')
  })

  it('introduces the Manager and says "employee" in both looks', async () => {
    mocks.rpc.mockResolvedValue({ runtimeId: 'runtime-codex', provider: 'codex', validated: true, fallback: false, models: [
      { id: 'gpt-6-sol', displayName: 'GPT-6 Sol', supportedThinking: [], serviceTiers: [], isDefault: true },
    ] })
    setThemeStyle('haze')
    const { host: mounted } = mount({ initialStep: 2, runtimes: [runtime] })
    await act(async () => { await Promise.resolve(); await Promise.resolve() })
    expect(mounted.textContent).toContain('Meet your CEO')
    expect(mounted.textContent).toContain('plans the work with you')
    expect(button('Create CEO')).toBeTruthy()
    act(() => setThemeStyle('stone'))
    expect(mounted.textContent).toContain('plans the work with you')
    expect(mounted.textContent).not.toMatch(/\bblob\b/i)
    expect(button('Create CEO')).toBeTruthy()
    act(() => setThemeStyle('haze'))
  })
})
