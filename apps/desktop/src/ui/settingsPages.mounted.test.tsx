// @vitest-environment happy-dom
// Rules that hold on every settings page: each control names its setting, and moving about starts at the top.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ rpc: vi.fn() }))
vi.mock('../tauri', async (original) => ({
  ...await original<typeof import('../tauri')>(), inDesktop: true, previewMode: false, rpc: h.rpc,
  listenForDaemonEvents: vi.fn(async () => () => undefined),
  permissionsPolicyGet: vi.fn(async () => ({ defaultMode: 'ask', perAgent: [] })),
  companionMonitorOptions: vi.fn(async () => []), currentCompanionMonitor: vi.fn(async () => null),
}))
vi.mock('../desktopIntegrations', () => ({ autostartEnabled: vi.fn(async () => false), setAutostartEnabled: vi.fn(async () => undefined) }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => true), isTauri: () => true }))
vi.mock('@tauri-apps/api/event', () => ({ emit: vi.fn(async () => undefined), listen: vi.fn(async () => () => undefined) }))

import { SettingsSheet, type SettingsPageId } from './SettingsSheet'
import { SETTINGS_INDEX } from './settingsIndex'

let root: Root, host: HTMLDivElement
beforeEach(() => {
  ;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
  h.rpc.mockReset(); h.rpc.mockImplementation(async (method: string) => method === 'settings.get' ? { settings: {} } : {})
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
})
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = '' })
const settle = (ms = 0) => act(async () => { await new Promise((resolve) => setTimeout(resolve, ms)) })
async function open(page: SettingsPageId) {
  await act(async () => root.render(<SettingsSheet snapshot={null} initialPage={page} onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
  await settle(); await settle()
}
const press = (element: Element, key: string) => act(async () => { element.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true })) })
async function search(text: string) {
  const input = host.querySelector<HTMLInputElement>('.settings-search input')!
  await act(async () => { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, text); input.dispatchEvent(new Event('input', { bubbles: true })) })
  return input
}
const PAGES: SettingsPageId[] = ['General', 'Appearance', 'Chat', 'Keyboard', 'Companion', 'Agents', 'Approvals', 'Memory', 'Health']

describe('settings pages', () => {
  it.each(PAGES)('%s: every switch and list names a setting that search knows (B-28)', async (page) => {
    await open(page)
    const known = new Set<string>(SETTINGS_INDEX.map((entry) => entry.key))
    const controls = [...host.querySelectorAll('.settings-content :is([role="switch"], [role="combobox"], [role="radiogroup"])')]
    expect(controls.filter((node) => !node.closest('[data-setting]')).map((node) => node.getAttribute('aria-label') ?? node.outerHTML.slice(0, 120))).toEqual([])
    const keys = [...host.querySelectorAll<HTMLElement>('.settings-content [data-setting]')].map((node) => node.dataset.setting!)
    expect(keys.length).toBeGreaterThan(0)
    expect(keys.filter((key) => !known.has(key))).toEqual([])
  })

  it('starts a page at the top and moves the focus into it (B-07)', async () => {
    await open('General')
    const content = host.querySelector<HTMLElement>('.settings-content')!
    content.scrollTop = 400
    await act(async () => { [...host.querySelectorAll<HTMLButtonElement>('.settings-nav button')].find((button) => button.textContent === 'Appearance')!.click() })
    await settle()
    expect(content.scrollTop).toBe(0)
    expect(document.activeElement).toBe(content)
  })

  it('walks the search with the arrow keys and opens the chosen row (B-05)', async () => {
    await open('General')
    const input = await search('density')
    const chosen = () => host.querySelector('[role="option"][aria-selected="true"]')
    expect(chosen()?.textContent).toContain('Density')
    expect(input.getAttribute('aria-activedescendant')).toBe(chosen()!.id)
    await press(input, 'Enter'); await settle(120)
    expect(host.querySelector('.settings-content')?.getAttribute('data-settings-page')).toBe('Appearance')
    expect(host.querySelector('[data-setting="appearance.density"]')?.classList.contains('settings-flash')).toBe(true)
  })

  it('says what was not found, and Escape clears the words before it closes anything (B-05)', async () => {
    await open('General')
    const input = await search('zzzz')
    expect(host.querySelector('.settings-search-empty')?.textContent).toContain('zzzz')
    await press(input, 'Escape')
    expect(input.value).toBe('')
    expect(host.querySelector('.settings-nav-group')).not.toBeNull()
  })

  it('offers the two window layouts right after Look', async () => {
    await open('Appearance')
    const keys = [...host.querySelectorAll<HTMLElement>('.settings-content [data-setting]')].map((node) => node.dataset.setting)
    expect(keys.indexOf('appearance.layout')).toBe(keys.indexOf('appearance.style') + 1)
    const row = host.querySelector('[data-setting="appearance.layout"]')!
    await act(async () => { [...row.querySelectorAll<HTMLButtonElement>('[role="radio"]')].find((button) => button.textContent === 'Desk')!.click() })
    await settle()
    expect(h.rpc).toHaveBeenCalledWith('settings.set', { key: 'appearance.layout', value: 'desk' })
  })

  it('says so, and offers another try, when the settings did not load', async () => {
    h.rpc.mockImplementation(async (method: string) => { if (method === 'settings.get') throw new Error('offline'); return {} })
    await open('General')
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('Your settings did not load')
    expect(host.querySelector('.settings-content [role="switch"]')).toBeNull()
  })
})
