// @vitest-environment happy-dom
import { act, useState } from 'react'
import type { Runtime } from '../types'
import { EMPTY_DISCOVERY_STATUS, useRuntimeDiscovery } from './runtimeDiscovery'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { chooseOption, helpTipText, selectOptions, selectTrigger, selectValue } from './testSelect'
import { DEFAULT_EXPERIMENTS, EXPERIMENTS } from './experiments'
import { SettingsSheet } from './SettingsSheet'
import { resetCatalogCacheForTests } from './catalogCache'
import { ModelVisibilityContext, parseHiddenModels } from './modelVisibility'
import { setThemeStyle } from '../blob/retinue'

const mocks = vi.hoisted(() => ({ rpc: vi.fn(), invoke: vi.fn(), setCompanionMonitor: vi.fn(), setCompanionVisibility: vi.fn(), setCloseToTray: vi.fn() }))
vi.mock('../tauri', () => ({
  listenForDaemonEvents: vi.fn(async () => () => undefined),
  inDesktop: true,
  previewMode: false,
  rpc: mocks.rpc,
  permissionsPolicyGet: vi.fn(async () => ({ defaultMode: 'ask', perAgent: [] })),
  companionMonitorOptions: vi.fn(async () => []),
  currentCompanionMonitor: vi.fn(async () => null),
  setCompanionMonitor: mocks.setCompanionMonitor,
  setCompanionVisibility: mocks.setCompanionVisibility,
  setCloseToTray: mocks.setCloseToTray,
  readWallpaper: vi.fn(async () => new Uint8Array()),
  selectWallpaperImage: vi.fn(async () => null),
  importWallpaper: vi.fn(async () => undefined),
  clearWallpaper: vi.fn(async () => undefined),
}))
vi.mock('../desktopIntegrations', () => ({ autostartEnabled: vi.fn(async () => false), setAutostartEnabled: vi.fn(async () => undefined) }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke, isTauri: () => true }))
vi.mock('@tauri-apps/api/event', () => ({ emit: vi.fn(async () => undefined), listen: vi.fn(async () => () => undefined) }))

;(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
let host: HTMLDivElement
let root: Root
let localCache = new Map<string, string>()
beforeEach(() => {
  localCache = new Map<string, string>()
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => localCache.get(key) ?? null,
    setItem: (key: string, value: string) => { localCache.set(key, String(value)) },
    removeItem: (key: string) => { localCache.delete(key) },
    clear: () => localCache.clear(),
  })
  mocks.rpc.mockReset()
  mocks.invoke.mockReset()
  mocks.setCompanionMonitor.mockReset()
  mocks.setCompanionVisibility.mockReset()
  mocks.setCloseToTray.mockReset()
})
afterEach(() => { if (root) act(() => root.unmount()); host?.remove(); vi.unstubAllGlobals() })

describe('Model visibility in Coding agents', () => {
  it('counts the full catalogue, filters long lists, and saves scoped switches and bulk actions', async () => {
    // The screen counter is sent on a timer and can land after a save, so only the saves are compared.
    const lastSave = () => mocks.rpc.mock.calls.filter(([method]) => method === 'settings.set').at(-1)?.[1]
    resetCatalogCacheForTests()
    const runtime = { id: 'models-codex', provider: 'codex', status: 'online' }
    const models = [
      { id: 'default', displayName: 'Standard', isDefault: true },
      { id: 'team/custom', displayName: 'Team review' },
      ...Array.from({ length: 7 }, (_, index) => ({ id: `model-${index}`, displayName: `Model ${index}` })),
    ]
    const initial = '{"claude":["kept"],"codex":["team/custom"]}'
    mocks.invoke.mockResolvedValue(true)
    mocks.rpc.mockImplementation(async (method: string) => {
      if (method === 'settings.get') return { settings: { 'models.hidden': initial } }
      if (method === 'runtime.models') return { runtimeId: runtime.id, provider: runtime.provider, models, validated: true }
      return {}
    })
    function Harness() {
      const [hidden, setHidden] = useState(() => parseHiddenModels(initial))
      return <ModelVisibilityContext.Provider value={{ hidden, ready: true }}>
        <SettingsSheet snapshot={{ runtimes: [runtime] }} initialPage="Agents" initialModelRuntime={runtime.id}
          onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()}
          onSaveModelVisibility={async (value) => {
            await mocks.rpc('settings.set', { key: 'models.hidden', value })
            setHidden(parseHiddenModels(value))
          }} />
      </ModelVisibilityContext.Provider>
    }
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => root.render(<Harness />))
    expect(host.querySelector('.runtime-entry-head')?.textContent).toContain('8/9 models shown')
    const filter = host.querySelector<HTMLInputElement>('[aria-label="Filter models"]')!
    const section = filter.closest('section')!
    const modelSwitch = () => section.querySelector<HTMLButtonElement>('[aria-label="Show Team review"]')!
    expect(modelSwitch().getAttribute('aria-checked')).toBe('false')
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(filter, 'team/custom')
      filter.dispatchEvent(new Event('input', { bubbles: true }))
    })
    expect(section.querySelectorAll('[role="switch"]')).toHaveLength(1)
    await act(async () => modelSwitch().click())
    expect(modelSwitch().getAttribute('aria-checked')).toBe('true')
    expect(host.querySelector('.runtime-entry-head')?.textContent).toContain('9/9 models shown')
    expect(lastSave()).toEqual({ key: 'models.hidden', value: '{"claude":["kept"]}' })
    const bulk = (name: string) => [...section.querySelectorAll('button')].find((item) => item.textContent === name)!
    await act(async () => bulk('Hide all but default').click())
    expect(host.querySelector('.runtime-entry-head')?.textContent).toContain('1/9 models shown')
    expect(modelSwitch().getAttribute('aria-checked')).toBe('false')
    await act(async () => bulk('Show all').click())
    expect(host.querySelector('.runtime-entry-head')?.textContent).toContain('9/9 models shown')
    expect(lastSave()).toEqual({ key: 'models.hidden', value: '{"claude":["kept"]}' })
  })
})

describe('General settings mounted controls', () => {

  it('offers the two looks and font settings', async () => {
    mocks.invoke.mockResolvedValue(true)
    mocks.rpc.mockImplementation(async (method: string) => method === 'settings.get' ? { settings: {} } : {})
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => root.render(<SettingsSheet snapshot={null} initialPage="Appearance" onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    // 14 November 2026 (owner): Settings shows the two looks as full-width rectangles.
    expect([...host.querySelectorAll('.look-card-choice .look-card-name')].map((button) => button.textContent)).toEqual(['Haze','Stone'])
    expect([...host.querySelectorAll<SVGElement>('.appearance-page .look-swatch')].map((swatch) => swatch.dataset.look)).toEqual(['haze', 'stone'])
    expect(host.querySelector('.appearance-page .look-window')).toBeNull()
    await act(async () => { [...host.querySelectorAll<HTMLButtonElement>('.look-card-choice')].find((button) => button.textContent?.includes('Stone'))?.click(); await Promise.resolve() })
    expect(mocks.rpc).toHaveBeenCalledWith('settings.set', { key: 'appearance.style', value: 'stone' })
    // Wallpaper and glass belonged to Frost, retired on 27 October 2026.
    expect(host.textContent).not.toContain('Wallpaper')
    expect(host.textContent).not.toContain('Look options')
    // Each font list opens from its row.
    await act(async () => { host.querySelector<HTMLButtonElement>('[aria-label^="Interface font"]')!.click() })
    const font = [...host.querySelectorAll<HTMLButtonElement>('.font-row')].find((button) => button.querySelector('.font-row-name')?.textContent === 'Geist')
    await act(async () => { font?.click(); await Promise.resolve() })
    expect(mocks.rpc).toHaveBeenCalledWith('settings.set', { key: 'appearance.font', value: 'geist' })
    expect(localCache.get('retinue.font')).toBe('geist')
    await act(async () => { host.querySelector<HTMLButtonElement>('[aria-label^="Code font"]')!.click() })
    const codeSearch = host.querySelector<HTMLInputElement>('[aria-label="Search code fonts"]')!
    const codeChoices = codeSearch.closest('.font-choice')!.querySelector('.font-list')!.textContent ?? ''
    expect(codeChoices).toContain('JetBrains Mono')
    expect(codeChoices).not.toContain('IBM Plex Sans')
  })

  it('loads and saves the busy-send preference in Chat', async () => {
    mocks.invoke.mockResolvedValue(false)
    mocks.rpc.mockImplementation(async (method: string) => method === 'settings.get' ? { settings: { 'composer.busySendMode': 'queue' } } : {})
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => root.render(<SettingsSheet snapshot={null} initialPage="Chat" onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    expect(selectValue(host, 'When you send while an employee is working')).toBe('queue')
    await chooseOption(host, 'When you send while an employee is working', 'steer')
    expect(mocks.rpc).toHaveBeenCalledWith('settings.set', { key: 'composer.busySendMode', value: 'steer' })
  })

  // Memory's switch lives on the Memory page, with its own tests.
  const FEATURE_PAGES = { changeReview: 'Chat', messageActions: 'Chat', search: 'Chat', autoTitles: 'Chat', undo: 'Chat', sessionAwareness: 'Chat', shortcuts: 'Keyboard', resumeAfterUsageLimits: 'General', autoRetry: 'General', approvalBadge: 'General', sidebarModel: 'Appearance', botLock: 'Approvals' } as const
  it.each(EXPERIMENTS.filter(({ name }) => name !== 'memory'))('starts $label at its default on its own page and saves its exact setting key', async ({ name, label }) => {
    mocks.invoke.mockResolvedValue(true)
    mocks.rpc.mockImplementation(async (method: string) => method === 'settings.get' ? { settings: {} } : {})
    const onExperimentChange = vi.fn()
    const initial = DEFAULT_EXPERIMENTS[name]
    setThemeStyle(name === 'sidebarModel' ? 'stone' : 'haze')
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => root.render(<SettingsSheet snapshot={null} initialPage={FEATURE_PAGES[name as keyof typeof FEATURE_PAGES]} onExperimentChange={onExperimentChange} onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    const toggle = host.querySelector<HTMLButtonElement>(`[aria-label="${label}"]`)!
    expect(toggle.getAttribute('aria-checked')).toBe(String(initial))
    const row = toggle.closest('.settings-row')
    expect(row?.textContent).not.toContain('Experimental')
    expect(helpTipText(row)?.length).toBeGreaterThan(20)
    await act(async () => { toggle.click(); await new Promise((resolve) => setTimeout(resolve, 0)) })
    expect(mocks.rpc).toHaveBeenCalledWith('settings.set', { key: `experimental.${name}`, value: !initial })
    expect(onExperimentChange).toHaveBeenCalledWith(name, !initial)
    setThemeStyle('haze')
  })

  it('offers the usage bar as an explained switch that saves and reports the change', async () => {
    mocks.invoke.mockResolvedValue(true)
    mocks.rpc.mockImplementation(async (method: string) => method === 'settings.get' ? { settings: {} } : {})
    const onUsageBarChange = vi.fn()
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => root.render(<SettingsSheet snapshot={null} initialPage="General" usageBarEnabled={false} onUsageBarChange={onUsageBarChange} onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    const group = [...host.querySelectorAll('.settings-group')].find((section) => section.querySelector('h3')?.textContent === 'Usage')
    const usageBarRow = [...(group?.querySelectorAll('.settings-row') ?? [])].find((row) => row.querySelector('[aria-label="Usage bar"]'))
    expect(helpTipText(usageBarRow)).toContain('plan limits')
    const toggle = usageBarRow?.querySelector<HTMLButtonElement>('[aria-label="Usage bar"]')
    expect(toggle?.getAttribute('aria-checked')).toBe('false')
    await act(async () => { toggle!.click(); await new Promise((resolve) => setTimeout(resolve, 0)) })
    expect(mocks.rpc).toHaveBeenCalledWith('settings.set', { key: 'experimental.usageBar', value: true })
    expect(onUsageBarChange).toHaveBeenCalledWith(true)
  })

  it('keeps Claude dynamic workflows off by default and stores the opt-in setting', async () => {
    mocks.invoke.mockResolvedValue(true)
    mocks.rpc.mockImplementation(async (method: string) => method === 'settings.get' ? { settings: {} } : {})
    const changed = vi.fn()
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => root.render(<SettingsSheet snapshot={null} initialPage="Agents" claudeWorkflowsEnabled={false} onClaudeWorkflowsChange={changed} onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    const toggle = host.querySelector<HTMLButtonElement>('[aria-label="Claude dynamic workflows"]')!
    expect(toggle.getAttribute('aria-checked')).toBe('false')
    expect(helpTipText(toggle.closest('.settings-row'))).toContain('workflows')
    await act(async () => { toggle.click(); await new Promise((resolve) => setTimeout(resolve, 0)) })
    expect(mocks.rpc).toHaveBeenCalledWith('settings.set', { key:'claude.enableWorkflows', value:true })
    expect(changed).toHaveBeenCalledWith(true)
  })

  it('offers Usage tips as an independent switch', async () => {
    mocks.invoke.mockResolvedValue(true)
    mocks.rpc.mockImplementation(async (method: string) => method === 'settings.get' ? { settings: {} } : {})
    const onUsageTipsChange = vi.fn()
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => root.render(<SettingsSheet snapshot={null} initialPage="General" usageBarEnabled={false} usageTipsEnabled={false} onUsageTipsChange={onUsageTipsChange} onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    const toggle = host.querySelector<HTMLButtonElement>('[aria-label="Usage tips"]')!
    expect(toggle.getAttribute('aria-checked')).toBe('false')
    const row = toggle.closest('.settings-row')!
    expect(helpTipText(row)).toContain('75%')
    await act(async () => { toggle.click(); await new Promise((resolve) => setTimeout(resolve, 0)) })
    expect(mocks.rpc).toHaveBeenCalledWith('settings.set', { key: 'experimental.usageTips', value: true })
    expect(onUsageTipsChange).toHaveBeenCalledWith(true)
    expect(host.querySelector<HTMLButtonElement>('[aria-label="Usage bar"]')?.getAttribute('aria-checked')).toBe('false')
  })

  it('has no Experimental page, groups its tabs, and shows bot-list options only where they change something', async () => {
    mocks.invoke.mockResolvedValue(true)
    mocks.rpc.mockImplementation(async (method: string) => method === 'settings.get' ? { settings: {} } : {})
    setThemeStyle('haze')
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => root.render(<SettingsSheet snapshot={null} initialPage="Appearance" onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    expect([...host.querySelectorAll('.settings-nav-label')].map((label) => label.textContent)).toEqual(['App', 'Work', 'Connections', 'Privacy & security', 'System'])
    expect(host.querySelector('.settings-nav')?.textContent).not.toContain('Experimental')
    // 12 December 2026: the Telemetry tab is the one experimental entry, and it
    // carries the same badge component as the theme packs.
    const telemetryTab = [...host.querySelectorAll<HTMLButtonElement>('.settings-nav button')].find((button) => button.textContent?.startsWith('Telemetry'))
    expect(telemetryTab?.querySelector('.theme-pack-tag')?.textContent).toBe('Experiment')
    expect(host.querySelector('[aria-label="Model and effort under the name"]')).toBeNull()
    act(() => setThemeStyle('stone'))
    expect(host.querySelector<HTMLButtonElement>('[aria-label="Model and effort under the name"]')?.getAttribute('aria-checked')).toBe('false')
    act(() => setThemeStyle('haze'))
  })

  it('offers theme, text size, companion placement and hotkey controls, and persists appearance changes', async () => {
    mocks.invoke.mockResolvedValue(true)
    mocks.rpc.mockImplementation(async (method: string) => method === 'settings.get' ? { settings: { 'appearance.theme': 'system', 'appearance.textSize': 'default' } } : {})
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => root.render(<SettingsSheet snapshot={null} initialPage="Appearance" onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    expect([...host.querySelectorAll('[role="radiogroup"][aria-label="Dark or light"] button')].map((button) => button.textContent)).toContain('Light')
    expect(host.textContent).toContain('Interface font')
    expect(host.textContent).toContain('Code font')
    expect([...host.querySelectorAll('[role="radiogroup"][aria-label="Text size"] [role="radio"]')].map((button) => button.textContent)).toEqual(['Small','Default','Large','Larger'])
    expect([...host.querySelectorAll('[role="radiogroup"][aria-label="Density"] [role="radio"]')].map((button) => button.textContent)).toEqual(['Compact','Default','Roomy'])
    await act(async () => { [...host.querySelectorAll<HTMLButtonElement>('[role="radiogroup"][aria-label="Dark or light"] button')].find((button) => button.textContent === 'Light')?.click(); await Promise.resolve() })
    expect(mocks.rpc).toHaveBeenCalledWith('settings.set', { key: 'appearance.theme', value: 'light' })
    expect(document.documentElement.dataset.theme).toBe('light')
    // Companion placement and the hotkey live on Companion.
    await act(async () => root.render(<SettingsSheet snapshot={null} initialPage="Companion" onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    expect(selectTrigger(host, 'Companion start position')).not.toBeNull()
    expect(host.querySelector('[aria-label="Show/hide with Ctrl+Alt+B"]')).not.toBeNull()
  })

  it('offers the global "Employees working at once" limit and saves it', async () => {
    mocks.invoke.mockResolvedValue(true)
    mocks.rpc.mockImplementation(async (method: string) => method === 'settings.get' ? { settings: { 'concurrency.botsAtOnce': 4 } } : {})
    setThemeStyle('haze')
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => root.render(<SettingsSheet snapshot={null} initialPage="General" onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    // FIX39 item 18: this is the only concurrency limit, shown as a General setting.
    expect(selectValue(host, 'employees working at once')).toBe('4')
    const options = await selectOptions(host, 'employees working at once')
    expect(options.map((option) => option.value)).toEqual(Array.from({ length: 16 }, (_, index) => String(index + 1)))
    await chooseOption(host, 'employees working at once', '2')
    expect(mocks.rpc).toHaveBeenCalledWith('settings.set', { key: 'concurrency.botsAtOnce', value: 2 })
  })

  it('shows a startup hotkey conflict in the error banner and turns the switch off', async () => {
    mocks.invoke.mockResolvedValue(false)
    mocks.rpc.mockImplementation(async (method: string) => method === 'settings.get' ? { settings: { 'companion.hotkey': true } } : {})
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => root.render(<SettingsSheet snapshot={null} initialPage="Companion" onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    expect(host.querySelector('[role="alert"]')?.textContent).toBe('Ctrl+Alt+B is used by another app. The companion shortcut is off.')
    expect(host.querySelector('[aria-label="Show/hide with Ctrl+Alt+B"]')?.getAttribute('aria-checked')).toBe('false')
    expect(mocks.rpc).toHaveBeenCalledWith('settings.set', { key: 'companion.hotkey', value: false })
  })

  it('follows the look in its copy without a restart', async () => {
    mocks.invoke.mockResolvedValue(true)
    mocks.rpc.mockImplementation(async (method: string) => method === 'settings.get' ? { settings: {} } : {})
    setThemeStyle('haze')
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => root.render(<SettingsSheet snapshot={null} initialPage="General" onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    expect(host.querySelector('[aria-label="Notify when an employee finishes or needs approval"]')).not.toBeNull()
    // The characters are employees in both looks.
    act(() => setThemeStyle('stone'))
    expect(host.querySelector('[aria-label="Notify when an employee finishes or needs approval"]')).not.toBeNull()
    expect(host.querySelector('[aria-label="Notify when a blob finishes or needs approval"]')).toBeNull()
    act(() => setThemeStyle('haze'))
  })

  it('persists the companion launch preference and starts from the window visibility', async () => {
    mocks.invoke.mockResolvedValue(false)
    mocks.setCompanionVisibility.mockResolvedValue(undefined)
    mocks.rpc.mockImplementation(async (method: string) => method === 'settings.get' ? { settings: { 'companion.openAtStartup': false } } : {})
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => root.render(<SettingsSheet snapshot={null} initialPage="Companion" onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    const launchSwitch = host.querySelector<HTMLButtonElement>('[aria-label="Open the companion when Retinue starts"]')
    expect(launchSwitch?.getAttribute('aria-checked')).toBe('false')
    await act(async () => launchSwitch?.click())
    expect(mocks.rpc).toHaveBeenCalledWith('settings.set', { key: 'companion.openAtStartup', value: true })
    expect(launchSwitch?.getAttribute('aria-checked')).toBe('true')
    expect(host.querySelector('[aria-label="Show companion"]')?.getAttribute('aria-checked')).toBe('false')
  })
})


describe('Agents scan feedback', () => {
  it('disables Scan again, spins during discovery and updates rows and result on completion', async () => {
    let finish!: (value: { runtimes: Runtime[] }) => void
    const pending = new Promise<{ runtimes: Runtime[] }>((resolve) => { finish = resolve })
    mocks.invoke.mockResolvedValue(false)
    mocks.rpc.mockImplementation(async (method: string) => method === 'runtime.refresh' ? pending : method === 'settings.get' ? { settings: {} } : {})
    function Harness() {
      const [runtimes, setRuntimes] = useState<Runtime[]>([])
      const { status, scan } = useRuntimeDiscovery(setRuntimes)
      return <SettingsSheet snapshot={{ runtimes }} scanStatus={status} initialPage="Agents" onClose={vi.fn()} onRefresh={async () => { await scan() }} onError={vi.fn()} onOpenAgent={vi.fn()} />
    }
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => root.render(<Harness />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    const button = [...host.querySelectorAll<HTMLButtonElement>('button')].find((item) => item.textContent === 'Scan again')!
    await act(async () => button.click())
    expect(button.textContent).toBe('Scanning…')
    expect(button.disabled).toBe(true)
    expect(button.querySelector('.spinning')).not.toBeNull()
    act(() => button.click())
    expect(mocks.rpc.mock.calls.filter(([method]) => method === 'runtime.refresh')).toHaveLength(1)
    await act(async () => { finish({ runtimes: [{ id: 'codex', provider: 'codex', version: '1.2.3' }, { id: 'claude', provider: 'claude' }, { id: 'opencode', provider: 'opencode' }] }); await Promise.resolve() })
    expect(button.textContent).toBe('Scan again')
    expect(button.disabled).toBe(false)
    expect(host.querySelector('.settings-scan-status')?.textContent).toContain('Found 3 coding agents · just now')
    expect(host.querySelectorAll('.runtime-entry-head')).toHaveLength(3)
  })

  it('shows the last failed step, safe message and timestamp above the runtime rows', async () => {
    mocks.invoke.mockResolvedValue(false)
    mocks.rpc.mockImplementation(async (method: string) => method === 'settings.get' ? { settings: {} } : {})
    const at = Date.now() - 120_000
    const status = { ...EMPTY_DISCOVERY_STATUS, completedAt: at, failure: { step: 'Finding coding agents', message: 'Finding coding agents timed out.', at } }
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => root.render(<SettingsSheet snapshot={{ runtimes: [{ id: 'codex', provider: 'codex', probeStep: 'Protocol check', probeError: 'Probe timed out.' }] }} scanStatus={status} initialPage="Agents" onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    const line = host.querySelector('.settings-scan-status')!
    expect(line.textContent).toContain('Finding coding agents: Finding coding agents timed out.')
    expect(line.querySelector('time')?.getAttribute('datetime')).toBe(new Date(at).toISOString())
    expect(line.querySelector('time')?.textContent).toBe(new Date(at).toLocaleString())
    expect(host.querySelector('.runtime-entry-head .runtime-probe-error')?.textContent).toBe('Codex · Protocol check: Probe timed out.')
    await act(async () => { (host.querySelector('.runtime-entry-head') as HTMLButtonElement).click() })
    expect(host.querySelector('.runtime-recovery-guidance')?.textContent).toContain('Update or repair this CLI, then choose Scan again above.')
  })

  it('lists a coding agent that is switched off with the ones not in use, on the same page', async () => {
    // Providers is part of Coding agents now (B-25, 22 December 2026), so there is no other page to be sent to.
    mocks.invoke.mockResolvedValue(false)
    const row = (provider: string, displayName: string, enabled: boolean, main = false) => ({ provider, displayName, main, enabled, found: true, version: null })
    mocks.rpc.mockImplementation(async (method: string) => method === 'settings.get' ? { settings: { 'runtimes.disabled': ['antigravity', 'grok'] } } : method === 'provider.list' ? { providers: [row('codex', 'Codex', true, true), row('antigravity', 'Antigravity', false), row('grok', 'Grok Build', false)] } : {})
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    const runtimes = [{ id: 'rt-codex', provider: 'codex' }, { id: 'rt-agy', provider: 'antigravity' }, { id: 'rt-grok', provider: 'grok' }]
    await act(async () => root.render(<SettingsSheet snapshot={{ runtimes }} scanStatus={EMPTY_DISCOVERY_STATUS} initialPage="Agents" onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    expect([...host.querySelectorAll('.runtime-entry-head strong')].map((node) => node.textContent)).toEqual(['Codex'])
    const off = (name: string) => host.querySelector(`[aria-label="Use ${name}"]`)
    expect(off('Antigravity')?.getAttribute('aria-checked')).toBe('false')
    expect(off('Grok Build')?.getAttribute('aria-checked')).toBe('false')
    // An old link to Providers lands here too.
    await act(async () => root.render(<SettingsSheet key="again" snapshot={{ runtimes }} scanStatus={EMPTY_DISCOVERY_STATUS} initialPage="Providers" onClose={vi.fn()} onRefresh={vi.fn()} onError={vi.fn()} onOpenAgent={vi.fn()} />))
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 0)) })
    expect(host.querySelector('.settings-sheet h2')?.textContent).toBe('Coding agents')
  })
})
