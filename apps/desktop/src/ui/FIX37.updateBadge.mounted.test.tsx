// @vitest-environment happy-dom
// The app update's states now live in the one top-right update pill (owner,
// 12 December 2026), so the FIX37 badge guarantees are proved here against
// `UpdatePill`: nothing while idle, a real bar while downloading, one confirm
// before install, "Restarting" while the shell installs, a quiet retry, and the
// startup outcome. Agent updates keep their own suite in CliUpdatesNotice.
import { readFileSync } from 'node:fs'
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { IDLE_UPDATE_PHASE, type UpdatePhaseState } from '../updatesContract'
import { platform, setPlatform } from '../transport/platform'
import { UpdatePill, CLI_UPDATES_DISMISSED_KEY, updatesKey, type CliUpdate } from './CliUpdatesNotice'

const h = vi.hoisted(() => ({
  updatesPhase: vi.fn(),
  listenForUpdateState: vi.fn(),
  updatesInstall: vi.fn(),
  updatesCheck: vi.fn(),
  listenForUpdateOutcome: vi.fn(),
  rpc: vi.fn(),
  listenForDaemonEvents: vi.fn(),
}))

vi.mock('../tauri', () => ({
  inDesktop: true,
  previewMode: false,
  updatesPhase: h.updatesPhase,
  listenForUpdateState: h.listenForUpdateState,
  updatesInstall: h.updatesInstall,
  updatesCheck: h.updatesCheck,
  listenForUpdateOutcome: h.listenForUpdateOutcome,
  rpc: h.rpc,
  listenForDaemonEvents: h.listenForDaemonEvents,
}))

function phase(partial: Partial<UpdatePhaseState> = {}): UpdatePhaseState {
  return { ...IDLE_UPDATE_PHASE, ...partial }
}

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
    async settle() { await act(async () => { for (let index = 0; index < 8; index++) await Promise.resolve() }) },
    async frame() { await act(async () => { await new Promise((resolve) => requestAnimationFrame(() => resolve(undefined))) }) },
    unmount() { act(() => root.unmount()); host.remove() },
  }
}

const views: Array<{ unmount: () => void }> = []
afterEach(() => { for (const view of views.splice(0)) view.unmount(); vi.restoreAllMocks() })

let updates: CliUpdate[] = []
beforeEach(() => {
  for (const mock of Object.values(h)) mock.mockReset()
  localStorage.clear()
  updates = []
  h.updatesPhase.mockResolvedValue(IDLE_UPDATE_PHASE)
  h.listenForUpdateState.mockResolvedValue(() => undefined)
  h.updatesInstall.mockResolvedValue(undefined)
  h.updatesCheck.mockResolvedValue({ status: 'available', checkedAt: '2026-10-18T10:00:00.000Z' })
  h.listenForUpdateOutcome.mockResolvedValue(() => undefined)
  h.rpc.mockImplementation(async (method: string) => {
    if (method === 'runtime.updates.list' || method === 'runtime.updates.check') return { checkedAt: '2026-12-03T10:00:00Z', updates }
    throw new Error(`unexpected ${method}`)
  })
  h.listenForDaemonEvents.mockResolvedValue(() => undefined)
  vi.stubGlobal('matchMedia', wideWindow())
  history.replaceState({}, '', '/')
})

const claude: CliUpdate = { provider: 'claude', displayName: 'Claude Code', installedVersion: '2.1.40', latestVersion: '2.1.52', mode: 'adopt', canUpdate: true, blocked: null }

async function renderPill(props: { appEnabled?: boolean; affected?: number } = {}) {
  const view = mount(<UpdatePill onOpenAgents={() => undefined} onOpenUpdates={() => undefined} {...props} />)
  views.push(view)
  await view.settle()
  return view
}

const trigger = () => document.querySelector<HTMLButtonElement>('[data-update-pill]')
const popover = () => document.querySelector<HTMLElement>('[data-cli-updates-popover]')

async function openPopover(view: Awaited<ReturnType<typeof renderPill>>) {
  const node = trigger()
  expect(node).not.toBeNull()
  node!.focus()
  await act(async () => { node!.click() })
  await view.frame()
  return popover()!
}

describe('the one update pill: the app update', () => {
  it('renders nothing while idle or checking', async () => {
    await renderPill()
    expect(trigger()).toBeNull()

    h.updatesPhase.mockResolvedValue(phase({ phase: 'checking' }))
    await renderPill()
    expect(trigger()).toBeNull()
  })

  it('shows the download label, a loading bar and the percentage, and opens the app section', async () => {
    h.updatesPhase.mockResolvedValue(phase({ phase: 'downloading', version: '0.1.0-beta.32', downloadedBytes: 42, totalBytes: 100 }))
    const view = await renderPill()
    const node = trigger()!
    expect(node.getAttribute('data-update-pill')).toBe('running')
    expect(node.textContent).toContain('42%')
    expect(node.querySelector<HTMLElement>('.update-bar > i')?.style.width).toBe('42%')
    expect(node.getAttribute('aria-label')).toBe('Retinue update downloading 42%')
    expect(node.querySelector('.update-pill-count')?.textContent).toBe('1')

    const card = await openPopover(view)
    expect(card.querySelector('[data-update-app="downloading"]')?.textContent).toContain('Downloading update')
    expect(card.querySelector('[data-update-app="downloading"] .update-bar > i')?.getAttribute('style')).toContain('42%')
    expect(card.querySelector('[data-update-app="downloading"]')?.textContent).toContain('42%')
  })

  it('uses an indeterminate bar when the total size is unknown', async () => {
    h.updatesPhase.mockResolvedValue(phase({ phase: 'downloading', version: '0.1.0-beta.32', downloadedBytes: 512, totalBytes: null }))
    const view = await renderPill()
    expect(trigger()?.textContent).toContain('Updating')
    expect(trigger()?.querySelector('.update-bar')).toBeNull()
    await openPopover(view)
    expect(document.querySelector('[data-update-app="downloading"] .update-bar.is-indeterminate')).not.toBeNull()
  })

  it('offers Restart to update when ready, asks once, then says Restarting while the shell installs', async () => {
    let push: (next: UpdatePhaseState) => void = () => undefined
    h.listenForUpdateState.mockImplementation(async (handler: (next: UpdatePhaseState) => void) => { push = handler; return () => undefined })
    h.updatesPhase.mockResolvedValue(phase({ phase: 'ready', version: '0.1.0-beta.32' }))
    const view = await renderPill()
    const node = trigger()!
    expect(node.getAttribute('data-update-pill')).toBe('available')
    expect(node.textContent).toContain('Update')
    expect(node.textContent).toContain('1')
    expect(node.getAttribute('title')).toBe('Retinue 0.1.0-beta.32 is ready to restart')
    expect(node.querySelector('.update-pill-app-mark')).not.toBeNull()

    await openPopover(view)
    const restart = document.querySelector<HTMLButtonElement>('[data-update-app-action]')!
    expect(restart.textContent).toBe('Restart to update')
    expect(restart.querySelector('svg.lucide-rotate-cw')).not.toBeNull()
    h.updatesInstall.mockImplementation(() => new Promise(() => undefined))
    await act(async () => { restart.click() })
    // The owner confirms in the update dialog first (owner, 3 December 2026, after Codex).
    expect(h.updatesInstall).not.toHaveBeenCalled()
    expect(document.querySelector('[data-update-dialog="confirm"]')).not.toBeNull()
    await act(async () => { document.querySelector<HTMLButtonElement>('[data-update-dialog-confirm]')!.click() })
    await view.settle()
    expect(h.updatesInstall).toHaveBeenCalledTimes(1)
    expect(document.querySelector('[data-update-dialog="updating"]')?.textContent).toContain('Updating Retinue')

    // The shell owns the install phase; a pushed installing state is what the pill follows.
    await act(async () => { push(phase({ phase: 'installing', version: '0.1.0-beta.32' })) })
    expect(trigger()?.getAttribute('data-update-pill')).toBe('running')
    expect(trigger()?.textContent).toContain('Restarting')
  })

  // Owner, 26 December 2026: nothing reopens Retinue on Linux, so no word there promises it.
  it('on Linux installs, then says to quit and open Retinue again', async () => {
    const before = platform()
    setPlatform({ kind: before.kind, os: 'linux' })
    try {
      let push: (next: UpdatePhaseState) => void = () => undefined
      h.listenForUpdateState.mockImplementation(async (handler: (next: UpdatePhaseState) => void) => { push = handler; return () => undefined })
      h.updatesPhase.mockResolvedValue(phase({ phase: 'ready', version: '0.1.0-beta.32' }))
      const view = await renderPill()
      expect(trigger()?.getAttribute('title')).toBe('Retinue 0.1.0-beta.32 is ready to install')
      await openPopover(view)
      const install = document.querySelector<HTMLButtonElement>('[data-update-app-action]')!
      expect(install.textContent).toBe('Install update')
      let finish: () => void = () => undefined
      h.updatesInstall.mockImplementation(() => new Promise<void>((resolve) => { finish = resolve }))
      await act(async () => { install.click() })
      expect(document.querySelector('[data-update-dialog="confirm"]')?.textContent).toBe('Install the update?Retinue 0.1.0-beta.32 is ready. When it is installed, quit and open Retinue again.CancelInstall update')
      await act(async () => { document.querySelector<HTMLButtonElement>('[data-update-dialog-confirm]')!.click() })
      await act(async () => { push(phase({ phase: 'installing', version: '0.1.0-beta.32' })) })
      expect(trigger()?.textContent).toContain('Updating')
      await act(async () => { push(phase({ phase: 'installed', version: '0.1.0-beta.32' })); finish() })
      await view.settle()
      expect(document.querySelector('[data-update-dialog="installed"]')?.textContent).toBe('Retinue 0.1.0-beta.32Installed. Quit and open Retinue again.Close')
      expect(trigger()?.textContent).toContain('Installed')
      expect(trigger()?.getAttribute('data-update-pill')).toBe('available')
      expect(document.body.textContent).not.toMatch(/restart/i)
      expect(document.querySelector('.update-badge-spin')).toBeNull()
    } finally { setPlatform(before) }
  })

  it('shows a quiet retry on error and never the raw message', async () => {
    h.updatesPhase.mockResolvedValue(phase({ phase: 'error', version: '0.1.0-beta.32', message: 'SECRET_RAW_STACK' }))
    const view = await renderPill()
    expect(trigger()?.getAttribute('data-update-pill')).toBe('failed')
    expect(trigger()?.textContent).toContain('Update failed')
    expect(trigger()?.textContent).not.toContain('SECRET_RAW_STACK')
    await openPopover(view)
    expect(document.body.textContent).not.toContain('SECRET_RAW_STACK')
    await act(async () => { document.querySelector<HTMLButtonElement>('[data-update-app-action]')!.click() })
    await view.settle()
    expect(h.updatesCheck).toHaveBeenCalledTimes(1)
  })

  it('follows the pushed phase event after the initial state', async () => {
    let push: (next: UpdatePhaseState) => void = () => undefined
    h.listenForUpdateState.mockImplementation(async (handler: (next: UpdatePhaseState) => void) => { push = handler; return () => undefined })
    const view = await renderPill()
    expect(trigger()).toBeNull()
    await act(async () => { push(phase({ phase: 'ready', version: '0.2.0' })) })
    expect(trigger()?.getAttribute('data-update-pill')).toBe('available')
    void view
  })

  it('renders nothing in the companion window', async () => {
    history.replaceState({}, '', '/?companion=1')
    h.updatesPhase.mockResolvedValue(phase({ phase: 'ready', version: '0.1.0-beta.32' }))
    await renderPill()
    expect(trigger()).toBeNull()
  })

  it('shrinks to marks and the count below the compact width', async () => {
    vi.stubGlobal('matchMedia', narrowWindow())
    h.updatesPhase.mockResolvedValue(phase({ phase: 'ready', version: '0.1.0-beta.34' }))
    await renderPill()
    const node = trigger()!
    expect(node.classList.contains('is-compact')).toBe(true)
    expect(node.textContent).not.toContain('Update')
    expect(node.textContent).toContain('1')
    expect(node.getAttribute('aria-label')).toBe('Retinue 0.1.0-beta.34 is ready to restart')
    expect(node.querySelector('.update-pill-app-mark')).not.toBeNull()
  })

  it('keeps the bar and percentage in the compact width', async () => {
    vi.stubGlobal('matchMedia', narrowWindow())
    h.updatesPhase.mockResolvedValue(phase({ phase: 'downloading', version: '0.1.0-beta.34', downloadedBytes: 42, totalBytes: 100 }))
    await renderPill()
    expect(trigger()?.classList.contains('is-compact')).toBe(true)
    expect(trigger()?.textContent).toContain('42%')
    expect(trigger()?.querySelector('.update-bar')).not.toBeNull()
  })

  it('keeps the full label at a wide window', async () => {
    h.updatesPhase.mockResolvedValue(phase({ phase: 'ready', version: '0.1.0-beta.34' }))
    await renderPill()
    expect(trigger()?.textContent).toContain('Update')
  })

  it('says Updated after a quiet update and Update did not finish after a failed one', async () => {
    let outcome: (next: { kind: 'updated' | 'incomplete'; from: string; to: string }) => void = () => undefined
    h.listenForUpdateOutcome.mockImplementation(async (handler: typeof outcome) => { outcome = handler; return () => undefined })
    await renderPill()
    await act(async () => { outcome({ kind: 'updated', from: '0.1.0-beta.98', to: '0.1.0-beta.99' }) })
    expect(trigger()?.getAttribute('data-update-pill')).toBe('updated')
    expect(trigger()?.textContent).toContain('Updated')
    expect(trigger()?.querySelector('.update-pill-check')).not.toBeNull()

    await act(async () => { outcome({ kind: 'incomplete', from: '0.1.0-beta.98', to: '0.1.0-beta.99' }) })
    expect(trigger()?.getAttribute('data-update-pill')).toBe('failed')
    expect(trigger()?.textContent).toContain('Update did not finish')
    expect(trigger()?.querySelector('.cli-updates-trigger-alert')).not.toBeNull()
  })

  it('hides the app control when the shell has no updater', async () => {
    h.updatesPhase.mockResolvedValue(phase({ phase: 'ready', version: '0.1.0-beta.32' }))
    await renderPill({ appEnabled: false })
    expect(trigger()).toBeNull()
  })
})

describe('the one update pill: agents and both', () => {
  it('shows one pill with the agents logos, a count and the words, and the agent popover', async () => {
    updates = [claude]
    const view = await renderPill()
    const node = trigger()!
    expect(node.getAttribute('data-update-pill')).toBe('available')
    expect(node.textContent).toContain('Update')
    expect(node.textContent).toContain('1')
    expect(node.querySelectorAll('.provider-logo').length).toBe(1)
    expect(node.querySelector('.update-pill-app-mark')).toBeNull()

    const card = await openPopover(view)
    expect(card.querySelector('header strong')?.textContent).toBe('1 agent update')
    expect(card.querySelector('[data-cli-update="claude"]')?.textContent).toContain('2.1.40→2.1.52')
    // One settings button, an icon with its name as the label (13 December 2026), replaced the "Settings → …" links.
    expect(document.querySelector('[data-cli-updates-settings]')?.getAttribute('aria-label')).toBe('Agent settings')
  })

  it('combines the app and the agents in one count, one heading and one popover', async () => {
    updates = [{ ...claude, blocked: 'running_turn', reason: 'Waits for its current turn' }]
    h.updatesPhase.mockResolvedValue(phase({ phase: 'ready', version: '0.1.0-beta.99' }))
    const view = await renderPill()
    const node = trigger()!
    expect(node.getAttribute('data-update-pill')).toBe('available')
    expect(node.textContent).toContain('2')
    expect(node.querySelector('.update-pill-app-mark')).not.toBeNull()
    expect(node.querySelectorAll('.provider-logo').length).toBe(1)

    const card = await openPopover(view)
    expect(card.querySelector('header strong')?.textContent).toBe('Retinue and 1 agent update')
    expect(card.querySelector('[data-update-app="ready"]')?.textContent).toContain('Restart to update')
    expect(card.querySelector('[data-cli-update="claude"]')?.textContent).toContain('Waits for its current turn')
    expect(card.querySelectorAll('[data-cli-updates-settings]').length).toBe(1)
  })

  it('still shows an app update when the agent list is dismissed', async () => {
    updates = [claude]
    localStorage.setItem(CLI_UPDATES_DISMISSED_KEY, updatesKey(updates))
    h.updatesPhase.mockResolvedValue(phase({ phase: 'ready', version: '0.1.0-beta.99' }))
    const view = await renderPill()
    expect(trigger()?.textContent).toContain('1')
    const card = await openPopover(view)
    expect(card.querySelector('[data-update-app="ready"]')).not.toBeNull()
    expect(card.querySelector('[data-cli-update="claude"]')).toBeNull()
  })

  it('does not call all-blocked when the app itself can update', async () => {
    updates = [{ ...claude, canUpdate: false, blocked: 'unsupported', reason: 'A system-wide copy' }]
    h.updatesPhase.mockResolvedValue(phase({ phase: 'ready', version: '0.1.0-beta.99' }))
    await renderPill()
    expect(trigger()?.getAttribute('data-update-pill')).toBe('available')
    expect(trigger()?.textContent).toContain('2')
  })

  it('does not restart the app while an agent update is running', async () => {
    updates = [claude]
    h.updatesPhase.mockResolvedValue(phase({ phase: 'ready', version: '0.1.0-beta.99' }))
    h.rpc.mockImplementation(async (method: string) => {
      if (method === 'runtime.updates.list' || method === 'runtime.updates.check') return { checkedAt: '2026-12-03T10:00:00Z', updates }
      if (method === 'runtime.install.plan') return { plan: { version: '2.1.52', supported: true, mode: 'adopt', runsTurn: false } }
      if (method === 'runtime.install') return { jobId: 'job-claude' }
      throw new Error(`unexpected ${method}`)
    })
    const view = await renderPill()
    await openPopover(view)
    const restart = document.querySelector<HTMLButtonElement>('[data-update-app-action]')!
    expect(restart.disabled).toBe(false)
    await act(async () => { document.querySelector<HTMLButtonElement>('[data-cli-update-one="claude"]')!.click() })
    await view.settle()
    expect(restart.disabled).toBe(true)
    expect(restart.title).toBe('Wait for the agent updates to finish')
  })

  it('states the count in the accessible label for one agent and for both', async () => {
    updates = [claude]
    h.updatesPhase.mockResolvedValue(phase({ phase: 'ready', version: '0.1.0-beta.99' }))
    await renderPill()
    const label = trigger()?.getAttribute('aria-label') ?? ''
    expect(label).toContain('Retinue 0.1.0-beta.99 is ready to restart')
    expect(label).toContain('1 agent update')
  })
})

describe('the app tile in the pill and the popover', () => {
  it('leaves display to the theme classes, so only one of its two images shows', () => {
    const css = readFileSync('src/ui/cliUpdates.css', 'utf8')
    for (const selector of ['.update-pill-app-mark img', '.update-app-mark img']) {
      const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
      const rule = css.match(new RegExp(`${escaped}\\s*\\{([^}]*)\\}`))?.[1] ?? ''
      expect(rule, selector).not.toMatch(/(^|;)\s*display\s*:/)
    }
  })
})
