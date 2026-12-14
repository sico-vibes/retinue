// @vitest-environment happy-dom
// Coding-agent updates in the one top-right update pill (owner, 10 and 12 December 2026).
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { CLI_UPDATES_DISMISSED_KEY, CliUpdatesNotice, finishSentence, updateButtonLabel, type CliUpdate } from './CliUpdatesNotice'

type Event = { type: string; payload?: unknown }
const h = vi.hoisted(() => ({ rpc: vi.fn(), listen: vi.fn(), push: (_event: { type: string; payload?: unknown }) => undefined as void }))

vi.mock('../tauri', () => ({ rpc: h.rpc, listenForDaemonEvents: h.listen }))

const claude: CliUpdate = { provider: 'claude', displayName: 'Claude Code', installedVersion: '2.1.40', latestVersion: '2.1.52', mode: 'adopt', canUpdate: true, blocked: null }
const codex: CliUpdate = { provider: 'codex', displayName: 'Codex', installedVersion: '0.130.0', latestVersion: '0.133.1', mode: 'manage', canUpdate: true, blocked: null }

function wideWindow() {
  return (query: string) => ({ matches: false, media: query, onchange: null, addEventListener: () => undefined, removeEventListener: () => undefined, addListener: () => undefined, removeListener: () => undefined, dispatchEvent: () => false })
}

function narrowWindow() {
  return (query: string) => ({ matches: /max-width/.test(query), media: query, onchange: null, addEventListener: () => undefined, removeEventListener: () => undefined, addListener: () => undefined, removeListener: () => undefined, dispatchEvent: () => false })
}

function mount(node: ReactNode) {
  const host = document.createElement('div')
  document.body.append(host)
  const root: Root = createRoot(host)
  act(() => { root.render(node) })
  return {
    host,
    async settle() { await act(async () => { for (let index = 0; index < 4; index++) await Promise.resolve() }) },
    async frame() { await act(async () => { await new Promise((resolve) => requestAnimationFrame(() => resolve(undefined))) }) },
    unmount() { act(() => root.unmount()); host.remove() },
  }
}

const views: Array<{ unmount: () => void }> = []
afterEach(() => { for (const view of views.splice(0)) view.unmount(); vi.restoreAllMocks() })

let list: CliUpdate[] = []
beforeEach(() => {
  const store = new Map<string, string>()
  vi.stubGlobal('localStorage', { getItem: (key: string) => store.get(key) ?? null, setItem: (key: string, value: string) => { store.set(key, value) }, removeItem: (key: string) => { store.delete(key) } })
  vi.stubGlobal('matchMedia', wideWindow())
  history.replaceState({}, '', '/')
  list = [claude, codex]
  h.rpc.mockReset()
  h.listen.mockReset()
  h.rpc.mockImplementation(async (method: string, params?: Record<string, unknown>) => {
    if (method === 'runtime.updates.list' || method === 'runtime.updates.check') return { checkedAt: '2026-12-03T10:00:00Z', updates: list }
    if (method === 'runtime.updates.installAll') return { started: ['claude', 'codex'], skipped: [] }
    if (method === 'runtime.install.plan') {
      const provider = String(params?.provider ?? '')
      const row = list.find((item) => item.provider === provider)
      return { plan: { provider, version: row?.latestVersion ?? '1.0.0', digestPrefix: row?.mode === 'manage' ? '9f2c41ab07de' : null, supported: true, mode: row?.mode ?? 'adopt', runsTurn: false } }
    }
    if (method === 'runtime.install') return { jobId: `job-${String(params?.provider ?? '')}`, provider: params?.provider, version: params?.version }
    throw new Error(`unexpected ${method}`)
  })
  h.listen.mockImplementation(async (handler: (event: Event) => void) => { h.push = handler; return () => undefined })
})

async function renderNotice(onOpenAgents: () => void = () => undefined) {
  const view = mount(<CliUpdatesNotice onOpenAgents={onOpenAgents} />)
  views.push(view)
  await view.settle()
  return view
}

async function openPopover(onOpenAgents: () => void = () => undefined) {
  const view = await renderNotice(onOpenAgents)
  const trigger = document.querySelector<HTMLButtonElement>('[data-cli-updates]')!
  trigger.focus()
  await act(async () => { trigger.click() })
  await view.frame()
  return { view, trigger }
}

describe('coding agent updates header control and popover', () => {
  it('shows nothing when no installed agent is behind, and nothing in the companion window', async () => {
    list = []
    await renderNotice()
    expect(document.querySelector('[data-cli-updates]')).toBeNull()

    list = [claude]
    history.replaceState({}, '', '/?companion=1')
    await renderNotice()
    expect(document.querySelector('[data-cli-updates]')).toBeNull()
  })

  it('shows a compact header button with provider logos, count, and tooltip, then opens the top-right popover', async () => {
    const { view, trigger } = await openPopover()
    expect(trigger.tagName).toBe('BUTTON')
    expect(trigger.getAttribute('aria-haspopup')).toBe('dialog')
    expect(trigger.getAttribute('aria-expanded')).toBe('true')
    expect(trigger.textContent).toContain('Update')
    expect(trigger.textContent).toContain('2')
    expect(trigger.querySelectorAll('.provider-logo').length).toBe(2)
    expect(trigger.getAttribute('title')).toBe('Claude Code 2.1.40 → 2.1.52\nCodex 0.130.0 → 0.133.1')

    const popover = document.querySelector<HTMLElement>('[data-cli-updates-popover]')!
    expect(popover).not.toBeNull()
    expect(popover.getAttribute('role')).toBe('dialog')
    expect(popover.textContent).toContain('2 agent updates')
    expect(document.querySelector('[data-cli-update="codex"]')?.textContent).toContain('0.130.0→0.133.1')
    expect(document.querySelector('[data-cli-update-one="claude"]')?.textContent).toBe('Update')
    expect(document.querySelector('[data-cli-update-one="codex"]')?.textContent).toBe('Update')
    // Owner, 13 December 2026: one settings icon, not two "Settings →" links.
    expect(document.querySelector('[data-cli-updates-settings]')?.getAttribute('aria-label')).toBe('Agent settings')
    expect(document.querySelector('[data-cli-updates-app-settings]')).toBeNull()

    // Singular count when only one agent is behind.
    view.unmount()
    list = [codex]
    await renderNotice()
    expect(document.querySelector('[data-cli-updates]')?.textContent).toContain('Update')
    expect(document.querySelector('[data-cli-updates]')?.textContent).toContain('1')
  })

  it('shrinks cleanly at narrow widths while preserving the full accessible label', async () => {
    vi.stubGlobal('matchMedia', narrowWindow())
    await renderNotice()
    const trigger = document.querySelector<HTMLButtonElement>('[data-cli-updates]')!
    expect(trigger.classList.contains('is-compact')).toBe(true)
    expect(trigger.textContent).toBe('2')
    expect(trigger.getAttribute('aria-label')).toBe('2 agent updates')
    expect(trigger.querySelectorAll('.provider-logo').length).toBe(2)
  })

  it('traps focus in the popover, closes on Escape or outside click, and restores focus to the trigger', async () => {
    const { view, trigger } = await openPopover()
    const popover = document.querySelector<HTMLElement>('[data-cli-updates-popover]')!
    expect(popover.contains(document.activeElement)).toBe(true)
    const focusables = Array.from(popover.querySelectorAll<HTMLButtonElement>('button:not(:disabled)'))
    expect(focusables.length).toBeGreaterThan(2)

    // Tab from the last focusable wraps to the first; Shift+Tab from the first wraps to the last.
    const first = focusables[0]!
    const last = focusables[focusables.length - 1]!
    last.focus()
    await act(async () => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true })) })
    expect(document.activeElement).toBe(first)

    first.focus()
    await act(async () => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, bubbles: true })) })
    expect(document.activeElement).toBe(last)

    // Escape closes the popover and restores focus to the trigger.
    await act(async () => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })) })
    await view.settle()
    expect(document.querySelector('[data-cli-updates-popover]')).toBeNull()
    expect(trigger.getAttribute('aria-expanded')).toBe('false')
    expect(document.activeElement).toBe(trigger)

    // Re-open and close with an outside pointerdown.
    await act(async () => { trigger.click() })
    await view.frame()
    expect(document.querySelector('[data-cli-updates-popover]')).not.toBeNull()
    await act(async () => { document.body.dispatchEvent(new Event('pointerdown', { bubbles: true })) })
    await view.settle()
    expect(document.querySelector('[data-cli-updates-popover]')).toBeNull()
  })

  it('updates a single agent from its per-row Update button', async () => {
    const { view } = await openPopover()
    await act(async () => { document.querySelector<HTMLButtonElement>('[data-cli-update-one="codex"]')!.click() })
    await view.settle()
    expect(h.rpc).toHaveBeenCalledWith('runtime.install.plan', { provider: 'codex' })
    expect(h.rpc).toHaveBeenCalledWith('runtime.install', { provider: 'codex', confirm: true, version: '0.133.1', digestPrefix: '9f2c41ab07de' })

    await act(async () => { h.push({ type: 'runtime.install.changed', payload: { provider: 'codex', phase: 'downloading', bytesDone: 48, bytesTotal: 100 } }) })
    expect(document.querySelector('[data-cli-update="codex"]')?.textContent).toContain('48%')
    expect(document.querySelector('[data-cli-updates]')?.textContent).toContain('48%')

    list = [claude]
    await act(async () => { h.push({ type: 'runtime.install.changed', payload: { provider: 'codex', phase: 'done' } }) })
    await view.settle()
    expect(h.rpc).toHaveBeenCalledWith('runtime.updates.check')
    expect(document.querySelector('.cli-updates-finish-line')?.textContent).toBe('Updated Codex.')
  })

  it('updates all with one button, follows each install, then says how it went', async () => {
    const { view } = await openPopover()
    await act(async () => { document.querySelector<HTMLButtonElement>('[data-cli-updates-all]')!.click() })
    await view.settle()
    expect(h.rpc).toHaveBeenCalledWith('runtime.updates.installAll', { confirm: true })
    expect(document.querySelector('[data-cli-updates-all]')?.textContent).toBe('Updating…')

    await act(async () => { h.push({ type: 'runtime.install.changed', payload: { provider: 'claude', phase: 'downloading', bytesDone: 50, bytesTotal: 100 } }) })
    expect(document.querySelector('[data-cli-update="claude"]')?.textContent).toContain('50%')
    expect(document.querySelector('[data-cli-update="claude"] .update-bar')).not.toBeNull()

    list = []
    await act(async () => { h.push({ type: 'runtime.install.changed', payload: { provider: 'claude', phase: 'done' } }) })
    await act(async () => { h.push({ type: 'runtime.install.changed', payload: { provider: 'codex', phase: 'failed' } }) })
    await view.settle()
    expect(h.rpc).toHaveBeenCalledWith('runtime.updates.check')
    expect(document.querySelector('[data-cli-updates="finished"]')?.textContent).toContain('Updated Claude Code. Codex could not be updated.')
  })

  it('shows Retry and a failed badge when a row stays in the list after failing', async () => {
    const { view } = await openPopover()
    await act(async () => { document.querySelector<HTMLButtonElement>('[data-cli-updates-all]')!.click() })
    await view.settle()
    list = [codex]
    await act(async () => { h.push({ type: 'runtime.install.changed', payload: { provider: 'claude', phase: 'done' } }) })
    await act(async () => { h.push({ type: 'runtime.install.changed', payload: { provider: 'codex', phase: 'failed', line: 'sha256 mismatch' } }) })
    await view.settle()
    expect(document.querySelector('[data-cli-updates]')?.getAttribute('data-cli-updates')).toBe('failed')
    expect(document.querySelector('[data-cli-update="codex"]')?.textContent).toContain('Failed')
    expect(document.querySelector('[data-cli-update="codex"] .cli-updates-line')?.textContent).toBe('sha256 mismatch')
    expect(document.querySelector('[data-cli-update-one="codex"]')?.textContent).toBe('Retry')
  })

  it("shows the installer's own latest line while it runs", async () => {
    const { view } = await openPopover()
    await act(async () => { document.querySelector<HTMLButtonElement>('[data-cli-updates-all]')!.click() })
    await view.settle()
    await act(async () => { h.push({ type: 'runtime.install.changed', payload: { provider: 'claude', phase: 'installing', bytesDone: 0, bytesTotal: 0, line: 'Downloading 2.1.52 · 38%' } }) })
    expect(document.querySelector('[data-cli-update="claude"] .cli-updates-line')?.textContent).toBe('Downloading 2.1.52 · 38%')
    // A later event without a line keeps the last one rather than blanking it.
    await act(async () => { h.push({ type: 'runtime.install.changed', payload: { provider: 'claude', phase: 'installing' } }) })
    expect(document.querySelector('[data-cli-update="claude"] .cli-updates-line')?.textContent).toBe('Downloading 2.1.52 · 38%')
  })

  it("says each row's own reason, counts a new-host row in Update all, and opens agent settings from the icon", async () => {
    const onOpenAgents = vi.fn()
    const grok: CliUpdate = { provider: 'grok', displayName: 'Grok Build', installedVersion: '1.0.92', latestVersion: '1.0.100', mode: 'adopt', canUpdate: true, blocked: 'needs_consent', consentHost: 'x.ai' }
    const opencode: CliUpdate = { provider: 'opencode', displayName: 'OpenCode', installedVersion: '2.2.1', latestVersion: '2.2.9', mode: 'adopt', canUpdate: false, blocked: 'unsupported', reason: 'This install belongs to a system-wide package manager; Retinue will not raise an admin prompt.' }
    list = [claude, grok, opencode]
    await openPopover(onOpenAgents)
    expect(document.querySelector('[data-cli-update-one="grok"]')?.textContent).toBe('Update')
    expect(document.querySelector('[data-cli-update="opencode"]')?.textContent).toContain('system-wide package manager')
    expect(document.querySelector('[data-cli-updates-all]')?.textContent).toBe('Update 2 agents')
    expect(document.querySelector('[data-cli-updates-review]')).toBeNull()

    await act(async () => { document.querySelector<HTMLButtonElement>('[data-cli-updates-settings]')!.click() })
    expect(onOpenAgents).toHaveBeenCalledTimes(1)
    expect(document.querySelector('[data-cli-updates-popover]')).toBeNull()
  })

  it('asks once in place for a new download host, then starts that install and Update all for the rest', async () => {
    const grok: CliUpdate = { provider: 'grok', displayName: 'Grok Build', installedVersion: '1.0.92', latestVersion: '1.0.100', mode: 'adopt', canUpdate: true, blocked: 'needs_consent', consentHost: 'x.ai' }
    list = [claude, grok]
    const { view } = await openPopover()
    await act(async () => { document.querySelector<HTMLButtonElement>('[data-cli-updates-all]')!.click() })
    const consent = document.querySelector('[data-cli-updates-consent]')
    expect(consent?.textContent).toContain('Grok Build')
    expect(consent?.textContent).toContain('x.ai')
    expect(h.rpc).not.toHaveBeenCalledWith('runtime.install', expect.anything())
    await act(async () => { document.querySelector<HTMLButtonElement>('[data-cli-updates-allow]')!.click() })
    await view.settle()
    expect(h.rpc).toHaveBeenCalledWith('runtime.install', { provider: 'grok', confirm: true, version: '1.0.100' })
    expect(h.rpc).toHaveBeenCalledWith('runtime.updates.installAll', { confirm: true })
    expect(document.querySelector('[data-cli-updates-all]')?.textContent).toBe('Updating…')
  })

  it('stays dismissed for the same versions and returns for a newer one', async () => {
    const { view } = await openPopover()
    await act(async () => { document.querySelector<HTMLButtonElement>('button[aria-label="Dismiss until a newer version"]')!.click() })
    expect(document.querySelector('[data-cli-updates]')).toBeNull()
    expect(document.querySelector('[data-cli-updates-popover]')).toBeNull()
    expect(localStorage.getItem(CLI_UPDATES_DISMISSED_KEY)).toBe('claude@2.1.52,codex@0.133.1')

    list = [claude, { ...codex, latestVersion: '0.134.0' }]
    await act(async () => { h.push({ type: 'runtime.updates.changed', payload: { count: 2 } }) })
    await view.settle()
    expect(document.querySelector('[data-cli-updates]')).not.toBeNull()
  })

  it('says why a row cannot update now and never counts it as ready', async () => {
    list = [{ ...claude, canUpdate: false, blocked: 'running_turn' }, codex]
    await openPopover()
    expect(document.querySelector('[data-cli-update="claude"]')?.textContent).toContain('Waits for its current turn')
    expect(document.querySelector('[data-cli-updates-all]')?.textContent).toBe('Update Codex')
  })

  it('writes the closing sentence in plain words', () => {
    expect(finishSentence({ done: ['Codex', 'Claude Code'], failed: [] })).toBe('Updated Codex and Claude Code.')
    expect(finishSentence({ done: [], failed: ['Grok Build'] })).toBe('Grok Build could not be updated.')
  })
})

describe('update button words', () => {
  it('never shows a bare number', () => {
    const row = (displayName: string, blocked: string | null = null, canUpdate = true) => ({ displayName, blocked, canUpdate })
    expect(updateButtonLabel([row('Claude Code'), row('Codex')])).toBe('Update all')
    // A row waiting only for the owner's OK for its host is asked for in place, so Update all covers it (13 December 2026).
    expect(updateButtonLabel([row('Claude Code'), row('Codex', 'needs_consent')])).toBe('Update all')
    expect(updateButtonLabel([row('Claude Code'), row('Codex', 'running_turn')])).toBe('Update Claude Code')
    expect(updateButtonLabel([row('Claude Code'), row('Codex'), row('Grok Build', 'unsupported', false)])).toBe('Update 2 agents')
  })
})
