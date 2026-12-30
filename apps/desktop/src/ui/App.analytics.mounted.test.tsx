// @vitest-environment happy-dom
import { StrictMode, act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Agent, DaemonEvent, Runtime, Session, Snapshot } from '../types'
import { analyticsFixtures } from './analyticsFixtures'
import { buildAnalyticsRequest, resolvedTimeZone } from './analyticsFormat'

// The bot editor loads as its own chunk; resolve it before the first mount so a
// settle() flush sees the real page rather than the Suspense fallback.
beforeAll(async () => { await import('./BlobPage') }, 60000)

const h = vi.hoisted(() => ({
  rpc: vi.fn(), fetchSnapshot: vi.fn(), ensureDaemon: vi.fn(), startDaemonEventStream: vi.fn(),
  getActiveSession: vi.fn(), getActiveRuntime: vi.fn(), setActiveSession: vi.fn(), setActiveRuntime: vi.fn(),
  setCompanionMode: vi.fn(), setCompanionVisibility: vi.fn(), showMainWindow: vi.fn(), showMainSettings: vi.fn(),
  companionMonitorOptions: vi.fn(), currentCompanionMonitor: vi.fn(), setCompanionMonitor: vi.fn(), refreshTrayMenu: vi.fn(),
  listenForDaemonEvents: vi.fn(), listenForDaemonConnection: vi.fn(), listenForActiveSession: vi.fn(),
  listenForActiveRuntime: vi.fn(), listenForOpenSettings: vi.fn(), directListen: vi.fn(), emit: vi.fn(),
  getCurrentWindow: vi.fn(), openProjectFolder: vi.fn(), fetchUsageAnalytics: vi.fn(),
  selectMarkdownExportPath: vi.fn(), writeMarkdownExport: vi.fn(), selectBlobExportPath: vi.fn(), writeBlobExport: vi.fn(), selectBackupExportPath: vi.fn(), writeBackupExport: vi.fn(),
  selectBlobImportPath: vi.fn(), readBlobImport: vi.fn(),
}))

vi.mock('../desktopIntegrations', () => ({ autostartEnabled: async () => false, setAutostartEnabled: async () => undefined, sendDesktopNotification: async () => undefined, flashMainWindow: async () => undefined }))
vi.mock('../tauri', () => ({
  inDesktop: true,
  listenForDaemonSupervisor: async () => () => undefined,
  daemonSupervisorState: async () => ({ state: 'running', attempt: 0, nextRetryMs: null, lastExitCode: null }),
  restartDaemonNow: async () => ({ state: 'running', attempt: 0, nextRetryMs: null, lastExitCode: null }),
  listenForTerminalOutput: async () => () => undefined,
  listenForTerminalExit: async () => () => undefined,
  setApprovalBadge: async () => undefined,
  previewMode: false,
  rpc: h.rpc,
  permissionsPolicyGet: async () => ({ defaultMode: 'ask', perAgent: [] }),
  fetchSnapshot: h.fetchSnapshot,
  ensureDaemon: h.ensureDaemon,
  startDaemonEventStream: h.startDaemonEventStream,
  getActiveSession: h.getActiveSession,
  getActiveRuntime: h.getActiveRuntime,
  setActiveSession: h.setActiveSession,
  setActiveRuntime: h.setActiveRuntime,
  companionMonitorOptions: h.companionMonitorOptions,
  currentCompanionMonitor: h.currentCompanionMonitor,
  setCompanionMonitor: h.setCompanionMonitor,
  refreshTrayMenu: h.refreshTrayMenu,
  setCompanionMode: h.setCompanionMode,
  setCompanionVisibility: h.setCompanionVisibility,
  showMainWindow: h.showMainWindow,
  showMainSettings: h.showMainSettings,
  listenForDaemonEvents: h.listenForDaemonEvents,
  listenForDaemonConnection: h.listenForDaemonConnection,
  listenForActiveSession: h.listenForActiveSession,
  listenForActiveRuntime: h.listenForActiveRuntime,
  listenForOpenSettings: h.listenForOpenSettings,
  openProjectFolder: h.openProjectFolder,
  selectLocalFile: vi.fn(), inspectLocalFile: vi.fn(),
  selectMarkdownExportPath: h.selectMarkdownExportPath, writeMarkdownExport: h.writeMarkdownExport,
  selectBlobExportPath: h.selectBlobExportPath, writeBlobExport: h.writeBlobExport, selectBackupExportPath: h.selectBackupExportPath, writeBackupExport: h.writeBackupExport,
  selectBlobImportPath: h.selectBlobImportPath, readBlobImport: h.readBlobImport,
  openInEditor: vi.fn(), revealInExplorer: vi.fn(), resolveProjectFile: vi.fn(),
  quitRetinue: vi.fn(), setCloseToTray: vi.fn(),
  fetchUsageAnalytics: h.fetchUsageAnalytics,
  updatesGetState: async () => ({ currentVersion: '0.1.0', channel: 'beta' as const, autoCheck: true, lastCheckedAt: null, available: null, devBuild: false }),
  updatesSetPreferences: async () => ({ currentVersion: '0.1.0', channel: 'beta' as const, autoCheck: true, lastCheckedAt: null, available: null, devBuild: false }),
  updatesCheck: async () => ({ status: 'up_to_date' as const, checkedAt: '2026-10-02T00:00:00.000Z' }),
  updatesInstall: async () => undefined,
  listenForUpdateAvailable: async () => () => undefined,
  listenForUpdateProgress: async () => () => undefined,
}))

vi.mock('@tauri-apps/api/event', () => ({ listen: h.directListen, emit: h.emit }))
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: h.getCurrentWindow }))
vi.mock('../blob/soundCues', () => ({
  playCompanionCue: vi.fn(), unlockCompanionAudioFromGesture: vi.fn(),
  setCompanionSoundsEnabled: vi.fn(), setCompanionSoundVolume: vi.fn(), disposeCompanionAudio: vi.fn(),
}))
vi.mock('../blob/BlobCanvas', () => ({ BlobCanvas: (props: Record<string, unknown>) => <span data-shape={(props.look as { shape?: string } | null | undefined)?.shape ?? 'mascot'} /> }))

import { App } from './App'

const stamp = '2026-10-01T00:00:00.000Z'
function runtime(partial: Pick<Runtime, 'id' | 'provider'> & Partial<Runtime>): Runtime {
  return { status: 'online', protocolFamily: 'local', version: '1.0.0', ...partial }
}
function agent(partial: Pick<Agent, 'id' | 'name' | 'color' | 'runtimeId' | 'sortOrder'> & Partial<Agent>): Agent {
  return {
    description: '', instructions: '', model: null, thinking: null, serviceTier: null, customArgs: [], customEnv: {},
    maxConcurrency: 1, defaultProject: null, archived: false, createdAt: stamp, updatedAt: stamp, ...partial,
  }
}
const claude = agent({ id: 'agent-claude', name: 'Claude', color: 'coral', runtimeId: 'runtime-claude', sortOrder: 0 })
const sessions: Session[] = [
  { id: 'session-claude', runtimeId: 'runtime-claude', agentId: 'agent-claude', title: 'Landing page copy', projectPath: 'C:/work/site', state: 'idle', updatedAt: stamp, contextUsed: 413000, contextSize: 828000, messages: [{ id: 'm1', role: 'user', text: 'Make the heading concise.', createdAt: stamp }, { id: 'm2', role: 'assistant', text: 'I shortened the heading.', createdAt: stamp }] },
]

function snapshot(): Snapshot {
  return { sequence: 4, runtimes: [runtime({ id: 'runtime-claude', provider: 'claude' })], agents: [claude], sessions, permissions: [], usage: [] }
}

const mounted: Array<{ unmount: () => void }> = []

// These tests drive the bot roster, which since 8 November 2026 is the
// sidebar's Team view (Projects is the default). Open it the way a saved
// choice would.
function showTeamView() {
  const read = localStorage.getItem.bind(localStorage)
  try { localStorage.getItem = ((key: string) => key === 'retinue.sidebar.view' ? 'bots' : read(key)) as typeof localStorage.getItem } catch { /* a stub that refuses assignment keeps its own answers */ }
}

function startApp() {
  window.history.replaceState({}, '', '/')
  const host = document.createElement('div')
  document.body.append(host)
  const root: Root = createRoot(host)
  showTeamView()
  act(() => { root.render(<StrictMode><App /></StrictMode>) })
  const view = {
    host,
    async settle() {
      await act(async () => {
        for (let index = 0; index < 20; index += 1) await Promise.resolve()
        await vi.advanceTimersByTimeAsync(40)
        for (let index = 0; index < 20; index += 1) await Promise.resolve()
      })
    },
    unmount() { act(() => root.unmount()); host.remove() },
  }
  mounted.push(view)
  return view
}

function buttonNamed(root: ParentNode, name: string) {
  // Menus draw at the page root, so a name not found in the app is looked for in the whole page.
  const named = (button: Element) => (button.textContent ?? '').replace(/\s+/g, ' ').trim() === name || button.getAttribute('aria-label') === name
  return [...root.querySelectorAll('button')].find(named) ?? [...document.querySelectorAll('button')].find(named)
}

async function click(element: Element | null | undefined) {
  if (!element) throw new Error('missing element')
  await act(async () => { (element as HTMLElement).click() })
}

beforeEach(() => {
  vi.useFakeTimers()
  vi.setSystemTime(new Date('2026-10-02T12:00:00.000Z'))
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  vi.stubGlobal('localStorage', { getItem: vi.fn((key: string) => key === 'retinue.profile.name' ? 'Ada' : null), setItem: vi.fn(), removeItem: vi.fn(), clear: vi.fn() })
  for (const mock of Object.values(h)) if (typeof mock === 'function' && 'mockReset' in mock) mock.mockReset()
  const stop = vi.fn()
  h.fetchSnapshot.mockResolvedValue(snapshot())
  h.ensureDaemon.mockResolvedValue(undefined)
  h.startDaemonEventStream.mockResolvedValue(undefined)
  h.getActiveSession.mockResolvedValue('session-claude')
  h.getActiveRuntime.mockResolvedValue('runtime-claude')
  h.setActiveSession.mockResolvedValue(undefined)
  h.setActiveRuntime.mockResolvedValue(undefined)
  h.companionMonitorOptions.mockResolvedValue([])
  h.currentCompanionMonitor.mockResolvedValue(null)
  h.refreshTrayMenu.mockResolvedValue(undefined)
  h.openProjectFolder.mockResolvedValue(null)
  h.rpc.mockImplementation(async (method: string) => {
    if (method === 'events.replay') return { replayAvailable: true, events: [] }
    if (method === 'settings.get') return { settings: {} }
    if (method === 'agent.get') return { agent: claude }
    return {}
  })
  h.listenForDaemonEvents.mockResolvedValue(stop)
  h.listenForDaemonConnection.mockResolvedValue(stop)
  h.listenForActiveSession.mockResolvedValue(stop)
  h.listenForActiveRuntime.mockResolvedValue(stop)
  h.listenForOpenSettings.mockResolvedValue(stop)
  h.directListen.mockResolvedValue(stop)
  h.getCurrentWindow.mockReturnValue({ onDragDropEvent: vi.fn().mockResolvedValue(stop) })
  h.fetchUsageAnalytics.mockResolvedValue(analyticsFixtures.full)
  h.selectMarkdownExportPath.mockResolvedValue('selected-markdown-token')
  h.writeMarkdownExport.mockResolvedValue(undefined)
  h.selectBlobExportPath.mockResolvedValue('selected-blob-export-token')
  h.writeBlobExport.mockResolvedValue(undefined)
  h.selectBackupExportPath.mockResolvedValue('selected-backup-export-token')
  h.writeBackupExport.mockResolvedValue({ path: 'C:/Users/me/Claude.retinue-backup.json', stats: {} })
  h.selectBlobImportPath.mockResolvedValue('selected-blob-import-token')
  h.readBlobImport.mockResolvedValue(JSON.stringify({ format: 'retinue.blob.v1', name: 'Imported helper', description: 'Shared', colour: '#aabbcc', instructions: 'Use concise answers.', model: null, thinking: null, speed: null, look: { shape: 'droplet', seed: 'imported' }, defaultApprovalMode: 'ask' }))
})

afterEach(() => {
  for (const view of mounted.splice(0)) view.unmount()
  vi.useRealTimers()
  vi.unstubAllGlobals()
  window.history.replaceState({}, '', '/')
})

// The Usage screen loads on first use (the app preloads it when idle). These tests run on fake
// timers, so load its module before they mount the app, as the idle preload would have.
beforeAll(async () => { await import('./AnalyticsView') })

describe('sidebar usage analytics', () => {
  it('shows all supported structured provider quotas in the shell and Usage sheet', async () => {
    h.rpc.mockImplementation(async (method: string) => {
      if (method === 'events.replay') return { replayAvailable: true, events: [] }
      // The usage bar (the sidebar's usage line) is on unless turned off.
      if (method === 'quota.list') return { quotas: [
        { provider: 'codex', runtimeId: 'runtime-codex', fetchedAt: '2026-10-02T11:55:00Z', snapshot: { limits: [{ label: 'Codex', primary: { usedPercent: 62, remainingPercent: 38, windowDurationMins: 300, resetsAt: '2026-10-02T17:00:00Z' }, secondary: { usedPercent: 27, remainingPercent: 73, windowDurationMins: 10080, resetsAt: '2026-10-09T17:00:00Z' } }] } },
        { provider: 'claude', runtimeId: 'runtime-claude', fetchedAt: '2026-10-02T11:55:00Z', snapshot: { limits: [{ label: 'Claude Code', primary: { usedPercent: 10, windowDurationMins: 300, resetsAt: '2026-10-02T17:00:00Z' }, secondary: null }] } },
        { provider: 'opencode', runtimeId: 'runtime-opencode', fetchedAt: '2026-10-02T11:55:00Z', lastError: 'unavailable', snapshot: { limits: [{ label: '5-hour', primary: { usedPercent: 120, windowDurationMins: 300, resetsAt: '2026-10-02T17:00:00Z' }, secondary: null }] } },
        { provider: 'generic-opencode', snapshot: { limits: [{ label: 'Generic provider', primary: { usedPercent: 99 } }] } },
      ] }
      if (method === 'usage.summary') return { from: '2026-10-02T00:00:00Z', to: '2026-10-02T12:00:00Z', inputTokens: 120, outputTokens: 80 }
      if (method === 'agent.get') return { agent: claude }
      return {}
    })
    const view = startApp()
    await view.settle()
    expect(view.host.querySelector('.context-window-indicator')?.getAttribute('aria-label')).toContain('50% of the context window used')
    expect(view.host.querySelector('[role="progressbar"][aria-label="Context window used"]')?.getAttribute('aria-valuenow')).toBe('50')
    expect(view.host.querySelector('.context-window-ring-value')?.getAttribute('stroke-dasharray')).toBeTruthy()
    expect(view.host.querySelector('.context-window-center')).toBeNull()
    // One line at the foot of the sidebar: the open employee's own coding agent, in both modes (owner, 14 December
    // 2026: "it shows me now the codex usage, but when I click on an employee that is assigned as open code, this should
    // dynamically … change"). The employee open here runs on Claude Code, so Codex's tighter 38% is not the one shown.
    expect(view.host.querySelector('.quota-bar')).toBeNull()
    const row = view.host.querySelector<HTMLButtonElement>('.sidebar-usage')
    // It reads "left" by default, as the Usage panel does; the tone stays on used.
    expect(row?.textContent).toContain('90%')
    expect(row?.getAttribute('aria-label')).toContain('Claude Code')
    expect(row?.getAttribute('aria-label')).toContain('Session 90% left')
    expect(row?.querySelector('.provider-logo')?.getAttribute('aria-hidden')).toBe('true')
    // The split ring (13 December 2026): the session arc's dash offset is the share left empty.
    expect((row?.querySelector('.usage-ring-value') as SVGPathElement | null)?.style.strokeDashoffset).toBe('10')
    // One panel with every provider's limits; nothing behind hover or a mode.
    await click(row)
    await view.settle()
    const popover = view.host.querySelector('.usage-popover')
    expect(popover?.getAttribute('role')).toBe('dialog')
    const codexBlock = popover!.querySelector('.usage-provider[data-provider="codex"]')
    expect(codexBlock?.textContent).toContain('Session')
    expect(codexBlock?.textContent).toContain('Weekly')
    expect(codexBlock?.textContent).toContain('38% left')
    expect(popover?.querySelector('.usage-provider[data-provider="opencode"]')?.textContent).toContain('Last reading')
    expect(popover?.textContent).not.toContain('Generic provider')
    await click(buttonNamed(view.host, 'Refresh plan usage'))
    expect(h.rpc).toHaveBeenCalledWith('quota.refresh')
    expect(buttonNamed(view.host, 'Refresh plan usage')?.hasAttribute('disabled')).toBe(true)
    // "All usage" goes straight to the Usage page.
    await click(view.host.querySelector<HTMLButtonElement>('.usage-popover-link'))
    await view.settle()
    expect(view.host.querySelector('.usage-popover')).toBeNull()
    expect(view.host.querySelector('.analytics-page')).not.toBeNull()
  })

  it('uses the stored reading before the first poll and keeps it through a reconnect', async () => {
    const stored = { provider: 'codex', accountId: '', runtimeId: 'runtime-codex', fetchedAt: '2026-10-02T11:55:00Z', lastAttemptAt: '2026-10-02T11:55:00Z', failureCount: 0, lastError: null, snapshot: { provider: 'codex', windows: [{ id: 'primary', kind: 'session', label: 'Session', usedPercent: 62, remainingPercent: 38, windowDurationMins: 300, resetsAt: '2026-10-02T17:00:00Z' }], limits: [] } }
    h.fetchSnapshot.mockImplementation(async () => ({ ...snapshot(), agents: [{ ...claude, runtimeId: 'runtime-codex' }], runtimes: [runtime({ id: 'runtime-codex', provider: 'codex' })], quotas: [stored] }))
    let connection: ((connected: boolean) => void) | null = null
    h.listenForDaemonConnection.mockImplementation(async (fn: (connected: boolean) => void) => { connection = fn; return vi.fn() })
    let settleList: ((value: { quotas: unknown[] }) => void) | null = null
    h.rpc.mockImplementation(async (method: string) => {
      if (method === 'events.replay') return { replayAvailable: true, events: [] }
      if (method === 'settings.get') return { settings: {} }
      if (method === 'agent.get') return { agent: claude }
      if (method === 'quota.list') return await new Promise((resolve) => { settleList = resolve })
      return {}
    })
    const view = startApp()
    await view.settle()
    const line = () => view.host.querySelector('.sidebar-usage') as HTMLButtonElement | null
    expect(line()?.textContent).toContain('38%')
    expect(line()?.getAttribute('aria-label')).toContain('Codex')
    // The quota.list answer arrives empty; the stored reading stays.
    await act(async () => { settleList?.({ quotas: [] }); await Promise.resolve() })
    await view.settle()
    expect(line()?.textContent).toContain('38%')
    // Reconnect: the fresh snapshot carries no quotas and the list still has none; nothing is lost.
    h.fetchSnapshot.mockImplementation(async () => ({ ...snapshot(), agents: [{ ...claude, runtimeId: 'runtime-codex' }], runtimes: [runtime({ id: 'runtime-codex', provider: 'codex' })] }))
    h.rpc.mockImplementation(async (method: string) => {
      if (method === 'events.replay') return { replayAvailable: true, events: [] }
      if (method === 'settings.get') return { settings: {} }
      if (method === 'agent.get') return { agent: claude }
      if (method === 'quota.list') return { quotas: [] }
      return {}
    })
    await act(async () => { connection?.(false); connection?.(true) })
    await view.settle()
    await view.settle()
    expect(line()?.textContent).toContain('38%')
    expect(line()?.getAttribute('aria-label')).toContain('Codex')
  })

  it('hides the usage line when the usage bar is turned off', async () => {
    h.rpc.mockImplementation(async (method: string) => {
      if (method === 'events.replay') return { replayAvailable: true, events: [] }
      if (method === 'settings.get') return { settings: { 'experimental.usageBar': false } }
      if (method === 'quota.list') return { quotas: [
        { provider: 'codex', runtimeId: 'runtime-codex', fetchedAt: '2026-10-02T11:55:00Z', snapshot: { limits: [{ label: 'Codex', primary: { usedPercent: 62, windowDurationMins: 300, resetsAt: '2026-10-02T17:00:00Z' }, secondary: null }] } },
      ] }
      return {}
    })
    const view = startApp()
    await view.settle()
    expect(view.host.querySelector('.sidebar-usage')).toBeNull()
    expect(view.host.querySelector('.quota-bar')).toBeNull()
  })

  it('opens analytics from Usage, requests the local timezone, and returns focus on Escape', async () => {
    const view = startApp()
    await view.settle()
    const profile = view.host.querySelector<HTMLButtonElement>('.profile-button')
    await click(profile)
    const usage = [...document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')].find((button) => button.textContent?.includes('Usage'))
    expect(usage?.disabled).toBe(false)
    await click(usage)
    await view.settle()
    expect(view.host.querySelector('.analytics-page')).not.toBeNull()
    expect(view.host.querySelector('.chat-header')).toBeNull()
    // The page takes the focus itself; it has no Back button (22 December 2026), Escape goes back.
    expect(document.activeElement).toBe(view.host.querySelector('.analytics-page'))
    const tz = resolvedTimeZone()
    const expected = buildAnalyticsRequest({ days: 7, bucket: 'day', now: new Date('2026-10-02T12:00:00.000Z'), timeZone: tz })
    const sent = h.fetchUsageAnalytics.mock.calls.map((call) => call[0] as { from: string; to: string; bucket: string; tz: string; agentId?: string })
    expect(sent.some((request) => request.from === expected.from && request.to === expected.to && request.bucket === 'day' && request.tz === tz && request.agentId === undefined)).toBe(true)
    await act(async () => { document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })) })
    await view.settle()
    expect(view.host.querySelector('.analytics-page')).toBeNull()
    expect(document.activeElement).toBe(profile)
  })

  it('keeps context percent unknown when the provider has not reported both window values', async () => {
    h.fetchSnapshot.mockResolvedValue({ ...snapshot(), sessions: [{ ...sessions[0], contextUsed: undefined, contextSize: undefined }] })
    const view = startApp()
    await view.settle()
    // With no reading and no plan limit there is nothing to say, so the ring is not drawn (A-27). It never shows a made-up figure.
    expect(view.host.querySelector('.context-window-indicator')).toBeNull()
    expect(view.host.querySelector('.composer-box')!.textContent).not.toMatch(/\d+%/)
    expect(view.host.querySelector('[role="progressbar"][aria-label="Context window used"]')).toBeNull()
  })

  it('syncs the message outline to scroll and supports keyboard navigation, scrubbing, previews and reduced motion', async () => {
    const scrollIntoView = vi.fn()
    Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', { configurable:true, value:scrollIntoView })
    vi.spyOn(HTMLElement.prototype, 'setPointerCapture').mockImplementation(() => undefined)
    vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({ matches:query.includes('prefers-reduced-motion'), media:query, onchange:null, addListener:vi.fn(), removeListener:vi.fn(), addEventListener:vi.fn(), removeEventListener:vi.fn(), dispatchEvent:vi.fn(() => true) }))
    h.fetchSnapshot.mockResolvedValue({ ...snapshot(), sessions:[{ ...sessions[0], messages:[
      { id:'outline-1', role:'user', text:'First question about a menu.' },
      { id:'outline-2', role:'assistant', text:'I will inspect the menu behavior.' },
      { id:'outline-3', role:'user', text:'Please change the menu label.' },
    ] }] })
    const view = startApp()
    await view.settle()
    const outline = view.host.querySelector<HTMLElement>('[role="slider"][aria-label="Conversation message position"]')!
    expect(outline.getAttribute('aria-valuemax')).toBe('3')
    act(() => outline.focus())
    await act(async () => outline.dispatchEvent(new KeyboardEvent('keydown', { key:'End', bubbles:true })))
    expect(outline.getAttribute('aria-valuenow')).toBe('3')
    expect(outline.getAttribute('aria-valuetext')).toContain('Message 3 of 3')
    expect(outline.getAttribute('aria-valuetext')).toContain('You: Please change the menu label.')
    expect(scrollIntoView).toHaveBeenCalledWith(expect.objectContaining({ block:'center', behavior:'auto' }))
    expect(view.host.querySelector('.conversation-outline-preview')?.textContent).toContain('Please change the menu label.')
    await act(async () => outline.dispatchEvent(new KeyboardEvent('keydown', { key:'Escape', bubbles:true })))
    expect(view.host.querySelector('.conversation-outline-preview')).toBeNull()

    const pointer = (type: string, y: number) => {
      const event = new Event(type, { bubbles:true })
      Object.defineProperties(event, { pointerId:{ value:1 }, clientY:{ value:y }, isPrimary:{ value:true } })
      return event
    }
    Object.defineProperty(outline, 'getBoundingClientRect', { configurable:true, value:() => ({ top:0, bottom:100, height:100, left:0, right:18, width:18, x:0, y:0, toJSON:() => ({}) }) })
    const scrollCallsBeforeHover = scrollIntoView.mock.calls.length
    await act(async () => { outline.dispatchEvent(pointer('pointermove', 50)) })
    expect(outline.getAttribute('aria-valuenow')).toBe('3')
    expect(scrollIntoView).toHaveBeenCalledTimes(scrollCallsBeforeHover)
    expect(view.host.querySelector('.conversation-outline-preview')).not.toBeNull()
    await act(async () => { outline.dispatchEvent(pointer('pointerdown', 0)) })
    await act(async () => { outline.dispatchEvent(pointer('pointermove', 100)); outline.dispatchEvent(pointer('pointerup', 100)) })
    expect(outline.getAttribute('aria-valuenow')).toBe('3')

    const list = view.host.querySelector<HTMLElement>('.message-list')!
    Object.defineProperty(list, 'getBoundingClientRect', { configurable:true, value:() => ({ top:0, bottom:300, height:300, left:0, right:600, width:600, x:0, y:0, toJSON:() => ({}) }) })
    const positions = [['outline-1', 0], ['outline-2', 110], ['outline-3', 270]] as const
    for (const [id, top] of positions) {
      const node = document.getElementById(`conversation-message-message%3A${id}`)!
      Object.defineProperty(node, 'getBoundingClientRect', { configurable:true, value:() => ({ top, bottom:top+30, height:30, left:20, right:500, width:480, x:20, y:top, toJSON:() => ({}) }) })
    }
    await act(async () => { list.dispatchEvent(new Event('scroll')); await vi.advanceTimersByTimeAsync(40) })
    expect(outline.getAttribute('aria-valuenow')).toBe('2')
    expect(document.getElementById('conversation-message-message%3Aoutline-3')).not.toBeNull()
  })

  it('samples long conversations without losing the full outline range', async () => {
    h.fetchSnapshot.mockResolvedValue({ ...snapshot(), sessions:[{ ...sessions[0], messages:Array.from({ length:160 }, (_, index) => ({ id:`long-${index}`, role:index % 2 ? 'assistant' : 'user', text:`Message ${index + 1}` })) }] })
    const view = startApp()
    await view.settle()
    const rail = view.host.querySelector<HTMLElement>('[role="slider"][aria-label="Conversation message position"]')!
    expect(rail.getAttribute('aria-valuemax')).toBe('160')
    expect(rail.querySelectorAll('.conversation-outline-tick')).toHaveLength(64)
    await act(async () => rail.dispatchEvent(new KeyboardEvent('keydown', { key:'End', bubbles:true })))
    expect(rail.getAttribute('aria-valuenow')).toBe('160')
    expect(rail.getAttribute('aria-valuetext')).toContain('Message 160')
  })

  it('mounts the message outline when an initially empty selected session receives its first messages', async () => {
    h.fetchSnapshot.mockResolvedValue({ ...snapshot(), sessions:[{ ...sessions[0], messages:[] }] })
    // Every listener hears the event, as with the real event bus: App is not the only one.
    const listeners: Array<(event: DaemonEvent) => void> = []
    const receive = (event: DaemonEvent) => { for (const listener of listeners) listener(event) }
    h.listenForDaemonEvents.mockImplementation(async (handler: (event: DaemonEvent) => void) => { listeners.push(handler); return vi.fn() })
    const view = startApp()
    await view.settle()
    expect(view.host.querySelector('[aria-label="Conversation message outline"]')).toBeNull()
    await act(async () => {
      receive({ v:1, type:'session.changed', sequence:5, payload:{ session:{ ...sessions[0], messages:[
        { id:'first-1', role:'user', text:'First message' },
        { id:'first-2', role:'assistant', text:'Second message' },
        { id:'first-3', role:'user', text:'Third message' },
      ] } } })
      for (let index=0; index<8; index+=1) await Promise.resolve()
    })
    expect(view.host.querySelector('[role="slider"][aria-label="Conversation message position"]')).not.toBeNull()
  })

  it('copies and exports the selected conversation through the mocked file bridge', async () => {
    const clipboardWrite = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: clipboardWrite } })
    const view = startApp()
    await view.settle()
    await click(buttonNamed(view.host, 'More options'))
    await click(buttonNamed(view.host, 'Copy as Markdown'))
    expect(clipboardWrite).toHaveBeenCalledWith(expect.stringContaining('# Landing page copy'))
    expect(clipboardWrite.mock.calls[0]?.[0]).toContain('Make the heading concise.')
    await click(buttonNamed(view.host, 'More options'))
    await click(buttonNamed(view.host, 'Export as Markdown…'))
    await view.settle()
    expect(h.selectMarkdownExportPath).toHaveBeenCalledOnce()
    expect(h.writeMarkdownExport).toHaveBeenCalledWith('selected-markdown-token', expect.stringContaining('I shortened the heading.'))
  })

  it('exports a blob setup and imports it as a draft without creating it', async () => {
    const view = startApp()
    await view.settle()
    const blobRow = view.host.querySelector<HTMLElement>('.team-row[data-agent-id="agent-claude"]')
    if (!blobRow) throw new Error('Missing blob row')
    await act(async () => { blobRow.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 12, clientY: 12 })) })
    await click(buttonNamed(view.host, 'Export employee…'))
    await view.settle()
    // Wave 13 (owner-approved plan): Export writes the bot with its approved notes and schedules, as a backup of one bot.
    expect(h.selectBackupExportPath).toHaveBeenCalledWith('Claude')
    expect(h.writeBackupExport).toHaveBeenCalledWith('selected-backup-export-token', { agentIds: ['agent-claude'], settings: false })
    expect(h.writeBlobExport).not.toHaveBeenCalled()

    await click(buttonNamed(view.host, 'Employee actions'))
    await click(buttonNamed(view.host, 'Import employee…'))
    await view.settle()
    expect(h.selectBlobImportPath).toHaveBeenCalledOnce()
    expect(h.readBlobImport).toHaveBeenCalledWith('selected-blob-import-token')
    expect(view.host.querySelector('[aria-label^="Attach imported employee to coding agent"]')).not.toBeNull()
    await click(buttonNamed(view.host, 'Continue'))
    await view.settle()
    expect(view.host.querySelector('.blob-page')).not.toBeNull()
    expect(view.host.querySelector<HTMLInputElement>('input[aria-label="Employee name"]')?.value).toBe('Imported helper')
    expect(view.host.querySelector('.blob-hero')).not.toBeNull()
    expect(h.rpc.mock.calls.some((call) => call[0] === 'agent.create')).toBe(false)
  })

  it('keeps the parent delete target through the pending request and closes only after the success action', async () => {
    let resolveDelete!: () => void
    h.rpc.mockImplementation(async (method: string) => {
      if (method === 'events.replay') return { replayAvailable:true, events:[] }
      // Phase 1: undo is on by default and defers the delete, and this test is about the immediate one.
      if (method === 'settings.get') return { settings:{ 'experimental.undo':false } }
      if (method === 'session.delete') return new Promise<void>((resolve) => { resolveDelete = resolve })
      return {}
    })
    const view = startApp()
    await view.settle()
    const blobRow = view.host.querySelector<HTMLElement>('.team-row[data-agent-id="agent-claude"]')
    if (!blobRow) throw new Error('Missing blob row')
    // Conversations are deleted from the blob's menu (one conversation per blob).
    await act(async () => { blobRow.dispatchEvent(new MouseEvent('contextmenu', { bubbles:true, cancelable:true, clientX:12, clientY:12 })) })
    await click(buttonNamed(view.host, 'Delete conversation…'))
    const dialog = view.host.querySelector<HTMLElement>('[role="dialog"]')!
    const deleteButton = dialog.querySelector<HTMLButtonElement>('.hold-confirm-button')!
    const pointer = (type: string) => { const event = new Event(type, { bubbles:true }); Object.defineProperty(event, 'pointerId', { value:3 }); return event }
    await act(async () => { deleteButton.dispatchEvent(pointer('pointerdown')); await vi.advanceTimersByTimeAsync(1050); deleteButton.dispatchEvent(pointer('pointerup')); await Promise.resolve() })
    expect(h.rpc).toHaveBeenCalledWith('session.delete', { sessionId:'session-claude' })
    expect(view.host.querySelector('[role="dialog"]')?.getAttribute('aria-busy')).toBe('true')
    expect(view.host.querySelector('.hold-confirm-success')).toBeNull()
    expect(view.host.querySelector('.composer-box textarea')?.getAttribute('aria-label')).toBe('Message Claude')
    await act(async () => { document.dispatchEvent(new KeyboardEvent('keydown', { key:'Escape', bubbles:true, cancelable:true })) })
    expect(view.host.querySelector('[role="dialog"]')).not.toBeNull()
    expect(view.host.querySelector('.hold-confirm-success')).toBeNull()

    await act(async () => { resolveDelete(); await Promise.resolve(); await Promise.resolve() })
    expect(view.host.querySelector('.hold-confirm-success')).not.toBeNull()
    expect(view.host.querySelector('.hold-confirm-success h2')?.textContent).toBe('Conversation deleted')
    expect(view.host.querySelector('.composer-box textarea')?.getAttribute('aria-label')).toBe('Message Claude')
    await click(buttonNamed(view.host, 'Done'))
    expect(view.host.querySelector('[role="dialog"]')).toBeNull()
    expect(h.rpc.mock.calls.filter((call) => call[0] === 'session.delete')).toHaveLength(1)
  })
})
