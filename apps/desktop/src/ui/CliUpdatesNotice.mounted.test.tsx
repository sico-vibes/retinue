// @vitest-environment happy-dom
// Coding-agent updates above the sidebar's bottom row (owner, 3 December 2026).
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { CLI_UPDATES_DISMISSED_KEY, CliUpdatesNotice, finishSentence, updateButtonLabel, type CliUpdate } from './CliUpdatesNotice'

type Event = { type: string; payload?: unknown }
const h = vi.hoisted(() => ({ rpc: vi.fn(), listen: vi.fn(), push: (_event: { type: string; payload?: unknown }) => undefined as void }))

vi.mock('../tauri', () => ({ rpc: h.rpc, listenForDaemonEvents: h.listen }))

const claude: CliUpdate = { provider: 'claude', displayName: 'Claude Code', installedVersion: '2.1.40', latestVersion: '2.1.52', mode: 'adopt', canUpdate: true, blocked: null }
const codex: CliUpdate = { provider: 'codex', displayName: 'Codex', installedVersion: '0.130.0', latestVersion: '0.133.1', mode: 'manage', canUpdate: true, blocked: null }

function mount(node: ReactNode) {
  const host = document.createElement('div')
  document.body.append(host)
  const root: Root = createRoot(host)
  act(() => { root.render(node) })
  return {
    host,
    async settle() { await act(async () => { for (let index = 0; index < 4; index++) await Promise.resolve() }) },
    unmount() { act(() => root.unmount()); host.remove() },
  }
}

const views: Array<{ unmount: () => void }> = []
afterEach(() => { for (const view of views.splice(0)) view.unmount() })

let list: CliUpdate[] = []
beforeEach(() => {
  const store = new Map<string, string>()
  vi.stubGlobal('localStorage', { getItem: (key: string) => store.get(key) ?? null, setItem: (key: string, value: string) => { store.set(key, value) }, removeItem: (key: string) => { store.delete(key) } })
  list = [claude, codex]
  h.rpc.mockReset()
  h.listen.mockReset()
  h.rpc.mockImplementation(async (method: string) => {
    if (method === 'runtime.updates.list' || method === 'runtime.updates.check') return { checkedAt: '2026-12-03T10:00:00Z', updates: list }
    if (method === 'runtime.updates.installAll') return { started: ['claude', 'codex'], skipped: [] }
    throw new Error(`unexpected ${method}`)
  })
  h.listen.mockImplementation(async (handler: (event: Event) => void) => { h.push = handler; return () => undefined })
})

async function open() {
  const view = mount(<CliUpdatesNotice onOpenAgents={() => undefined} />)
  views.push(view)
  await view.settle()
  return view
}

describe('coding agent updates notice', () => {
  it('shows nothing when no installed agent is behind', async () => {
    list = []
    await open()
    expect(document.querySelector('[data-cli-updates]')).toBeNull()
  })

  it('lists each agent with both versions and says them in the tooltip', async () => {
    await open()
    const notice = document.querySelector('[data-cli-updates]')!
    expect(notice.textContent).toContain('2 coding agent updates')
    expect(document.querySelector('[data-cli-update="codex"]')?.textContent).toContain('0.130.0→0.133.1')
    expect(notice.getAttribute('title')).toBe('Claude Code 2.1.40 → 2.1.52\nCodex 0.130.0 → 0.133.1')
  })

  it('updates all with one button, follows each install, then says how it went', async () => {
    const view = await open()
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

  it("shows the installer's own latest line while it runs", async () => {
    const view = await open()
    await act(async () => { document.querySelector<HTMLButtonElement>('[data-cli-updates-all]')!.click() })
    await view.settle()
    await act(async () => { h.push({ type: 'runtime.install.changed', payload: { provider: 'claude', phase: 'installing', bytesDone: 0, bytesTotal: 0, line: 'Downloading 2.1.52 · 38%' } }) })
    expect(document.querySelector('[data-cli-update="claude"] .cli-updates-line')?.textContent).toBe('Downloading 2.1.52 · 38%')
    // A later event without a line keeps the last one rather than blanking it.
    await act(async () => { h.push({ type: 'runtime.install.changed', payload: { provider: 'claude', phase: 'installing' } }) })
    expect(document.querySelector('[data-cli-update="claude"] .cli-updates-line')?.textContent).toBe('Downloading 2.1.52 · 38%')
  })

  it("says each row's own reason and names what the button will update", async () => {
    const grok: CliUpdate = { provider: 'grok', displayName: 'Grok Build', installedVersion: '1.0.92', latestVersion: '1.0.100', mode: 'adopt', canUpdate: true, blocked: 'needs_consent' }
    const opencode: CliUpdate = { provider: 'opencode', displayName: 'OpenCode', installedVersion: '2.2.1', latestVersion: '2.2.9', mode: 'adopt', canUpdate: false, blocked: 'unsupported', reason: 'This install belongs to a system-wide package manager; Retinue will not raise an admin prompt.' }
    list = [claude, grok, opencode]
    await open()
    expect(document.querySelector('[data-cli-update="grok"]')?.textContent).toContain('Needs your OK once: Review')
    expect(document.querySelector('[data-cli-update="opencode"]')?.textContent).toContain('system-wide package manager')
    expect(document.querySelector('[data-cli-updates-all]')?.textContent).toBe('Update Claude Code')
    expect(document.querySelector('[data-cli-updates-review]')).not.toBeNull()
  })

  it("makes Review the main action when nothing can run without the owner's OK", async () => {
    list = [{ ...claude, blocked: 'needs_consent' }]
    await open()
    expect(document.querySelector('[data-cli-updates-all]')).toBeNull()
    expect(document.querySelector('[data-cli-updates-review]')?.className).toContain('primary-button')
  })

  it('stays dismissed for the same versions and returns for a newer one', async () => {
    const view = await open()
    await act(async () => { document.querySelector<HTMLButtonElement>('button[aria-label="Dismiss until a newer version"]')!.click() })
    expect(document.querySelector('[data-cli-updates]')).toBeNull()
    expect(localStorage.getItem(CLI_UPDATES_DISMISSED_KEY)).toBe('claude@2.1.52,codex@0.133.1')

    list = [claude, { ...codex, latestVersion: '0.134.0' }]
    await act(async () => { h.push({ type: 'runtime.updates.changed', payload: { count: 2 } }) })
    await view.settle()
    expect(document.querySelector('[data-cli-updates]')).not.toBeNull()
  })

  it('says why a row cannot update now and never counts it as ready', async () => {
    list = [{ ...claude, canUpdate: false, blocked: 'running_turn' }, codex]
    await open()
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
    expect(updateButtonLabel([row('Claude Code'), row('Codex', 'needs_consent')])).toBe('Update Claude Code')
    expect(updateButtonLabel([row('Claude Code'), row('Codex'), row('Grok Build', 'unsupported', false)])).toBe('Update 2 agents')
  })
})
