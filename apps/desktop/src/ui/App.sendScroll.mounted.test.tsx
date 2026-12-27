// @vitest-environment happy-dom
// Sending a prompt from any scroll position brings the owner's own message into view,
// honours prefers-reduced-motion, follows the streaming reply, and stops if the owner scrolls away.
import { StrictMode, act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({
  rpc: vi.fn(), fetchSnapshot: vi.fn(), ensureDaemon: vi.fn(), startDaemonEventStream: vi.fn(),
  getActiveSession: vi.fn(), getActiveRuntime: vi.fn(), setActiveSession: vi.fn(), setActiveRuntime: vi.fn(),
  setCompanionMode: vi.fn(), setCompanionVisibility: vi.fn(), showMainWindow: vi.fn(), showMainSettings: vi.fn(),
  companionMonitorOptions: vi.fn(), currentCompanionMonitor: vi.fn(), setCompanionMonitor: vi.fn(), refreshTrayMenu: vi.fn(),
  listenForDaemonEvents: vi.fn(), listenForDaemonConnection: vi.fn(), listenForActiveSession: vi.fn(),
  listenForActiveRuntime: vi.fn(), listenForOpenSettings: vi.fn(), directListen: vi.fn(), emit: vi.fn(),
  getCurrentWindow: vi.fn(),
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
  openProjectFolder: vi.fn(), selectLocalFile: vi.fn(), inspectLocalFile: vi.fn(),
  openInEditor: vi.fn(), revealInExplorer: vi.fn(), resolveProjectFile: vi.fn(),
  quitRetinue: vi.fn(), setCloseToTray: vi.fn(),
  stagePromptAttachment: vi.fn(),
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
vi.mock('../blob/BlobCanvas', async () => {
  const ReactModule = await import('react')
  return {
    BlobCanvas: (props: Record<string, unknown>) => ReactModule.createElement('canvas', {
      className: 'blob-canvas', role: 'img',
      'aria-label': `${String(props.label ?? 'Agent')}, ${String(props.mood ?? 'idle')}`,
      width: typeof props.size === 'number' ? props.size : 52,
      height: typeof props.size === 'number' ? props.size : 52,
    }),
  }
})

import { App, jumpLatestShown } from './App'
import type { Agent, DaemonEvent, Runtime, Session, Snapshot } from '../types'

const stamp = '2026-10-01T00:00:00.000Z'
const claudeRuntime: Runtime = { id: 'runtime-claude', provider: 'claude', status: 'online', protocolFamily: 'local', version: '1.0.0' }
const claude: Agent = {
  id: 'agent-claude', name: 'Claude', color: '#f38c6f', runtimeId: 'runtime-claude', sortOrder: 0,
  description: '', instructions: '', model: null, thinking: null, serviceTier: null, customArgs: [], customEnv: {},
  maxConcurrency: 1, defaultProject: null, archived: false, createdAt: stamp, updatedAt: stamp,
}
const existingSession: Session = {
  id: 'session-1',
  runtimeId: 'runtime-claude',
  agentId: 'agent-claude',
  title: 'Long history',
  projectPath: 'C:/work/site',
  state: 'idle',
  updatedAt: stamp,
  messages: [
    { id: 'm1', role: 'user', content: 'Earlier question', createdAt: stamp },
    { id: 'm2', role: 'assistant', content: 'Earlier reply', createdAt: stamp },
  ],
}

const eventListeners = new Set<(event: DaemonEvent) => void>()
let mounted: Array<{ unmount: () => void }> = []

function emitDaemonEvent(event: DaemonEvent) {
  for (const listener of [...eventListeners]) listener(event)
}

async function settleMicrotasks() { for (let index = 0; index < 20; index++) await Promise.resolve() }

function mountApp() {
  const host = document.createElement('div')
  document.body.append(host)
  const root: Root = createRoot(host)
  let unmounted = false
  act(() => root.render(<StrictMode><App /></StrictMode>))
  const handle = {
    host,
    async settle() { await act(async () => { await settleMicrotasks(); await vi.advanceTimersByTimeAsync(40); await settleMicrotasks() }) },
    unmount() { if (unmounted) return; unmounted = true; act(() => root.unmount()); host.remove() },
  }
  mounted.push(handle)
  return handle
}

beforeEach(() => {
  vi.useFakeTimers()
  vi.setSystemTime(new Date('2026-10-02T12:00:00.000Z'))
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  vi.stubGlobal('localStorage', { getItem: vi.fn(() => null), setItem: vi.fn(), removeItem: vi.fn(), clear: vi.fn() })
  eventListeners.clear()
  for (const mock of Object.values(h)) if (typeof mock === 'function' && 'mockReset' in mock) (mock as ReturnType<typeof vi.fn>).mockReset()
  const snap: Snapshot = { sequence: 20, runtimes: [claudeRuntime], agents: [claude], sessions: [existingSession], permissions: [], usage: [], usageSummary: { inputTokens: 100, outputTokens: 50 }, budgets: [], projects: [] }
  h.fetchSnapshot.mockResolvedValue(snap)
  h.ensureDaemon.mockResolvedValue(undefined)
  h.startDaemonEventStream.mockResolvedValue(undefined)
  h.getActiveSession.mockResolvedValue('session-1')
  h.getActiveRuntime.mockResolvedValue('runtime-claude')
  for (const key of ['setActiveSession', 'setActiveRuntime', 'setCompanionMode', 'setCompanionVisibility', 'setCompanionMonitor', 'refreshTrayMenu'] as const) h[key].mockResolvedValue(undefined)
  h.companionMonitorOptions.mockResolvedValue([])
  h.currentCompanionMonitor.mockResolvedValue(null)
  h.rpc.mockImplementation(async (method: string) => {
    if (method === 'events.replay') return { replayAvailable: true, events: [] }
    if (method === 'settings.get') return { settings: {} }
    if (method === 'skills.forAgent') return { skills: [] }
    if (method === 'agent.get') return { agent: claude }
    if (method === 'session.get') return { session: existingSession }
    if (method === 'session.prompt') return { session: existingSession }
    return {}
  })
  const stop = vi.fn()
  h.listenForDaemonEvents.mockImplementation(async (cb: (event: DaemonEvent) => void) => {
    eventListeners.add(cb)
    return () => { eventListeners.delete(cb) }
  })
  for (const key of ['listenForDaemonConnection', 'listenForActiveSession', 'listenForActiveRuntime', 'listenForOpenSettings', 'directListen'] as const) h[key].mockResolvedValue(stop)
  h.getCurrentWindow.mockReturnValue({ onDragDropEvent: vi.fn().mockResolvedValue(stop) })
})

afterEach(() => {
  for (const view of mounted.splice(0)) view.unmount()
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  window.history.replaceState({}, '', '/')
})

function stubScrollMetrics(node: HTMLElement, initial: { scrollHeight: number; clientHeight: number; scrollTop: number }) {
  let scrollHeight = initial.scrollHeight
  let clientHeight = initial.clientHeight
  let scrollTop = initial.scrollTop
  Object.defineProperty(node, 'scrollHeight', { configurable: true, get: () => scrollHeight })
  Object.defineProperty(node, 'clientHeight', { configurable: true, get: () => clientHeight })
  Object.defineProperty(node, 'scrollTop', { configurable: true, get: () => scrollTop, set: (value: number) => { scrollTop = value } })
  const scrollTo = vi.fn((options?: ScrollToOptions | number) => {
    if (typeof options === 'number') scrollTop = options
    else if (options && typeof options.top === 'number') scrollTop = options.top
  })
  node.scrollTo = scrollTo as unknown as typeof node.scrollTo
  return {
    scrollTo,
    setScrollHeight: (next: number) => { scrollHeight = next },
    setScrollTop: (next: number) => { scrollTop = next },
    getScrollTop: () => scrollTop,
  }
}

describe('transcript scroll on send', () => {
  it('returns to the bottom when the owner sends while scrolled up, follows streaming, and does not fight manual scroll-up', async () => {
    const view = mountApp()
    await view.settle()

    const list = view.host.querySelector<HTMLElement>('.message-list')!
    const metrics = stubScrollMetrics(list, { scrollHeight: 1600, clientHeight: 400, scrollTop: 100 })

    // Simulate the owner scrolling up to read older messages.
    await act(async () => {
      list.dispatchEvent(new Event('scroll'))
      await settleMicrotasks()
    })
    expect(view.host.querySelector('.jump-latest.is-shown')).not.toBeNull()

    // Type and send a new prompt.
    const textarea = view.host.querySelector<HTMLTextAreaElement>('.composer-box textarea')!
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(textarea, 'Follow-up question')
      textarea.setSelectionRange(18, 18)
      textarea.dispatchEvent(new Event('input', { bubbles: true }))
      await settleMicrotasks()
    })
    const sendButton = view.host.querySelector<HTMLButtonElement>('button[aria-label="Send message"], .composer-send')!
    await act(async () => {
      sendButton.click()
      await settleMicrotasks()
    })

    expect(metrics.scrollTo).toHaveBeenCalledWith({ top: 1600, behavior: 'smooth' })
    expect(metrics.getScrollTop()).toBe(1600)
    expect(view.host.querySelector('.jump-latest.is-shown')).toBeNull()

    // The send's own scroll takes 260 ms and nothing cuts it short (A-38); then streamed output follows while stuck to the bottom.
    await act(async () => { await vi.advanceTimersByTimeAsync(320) })
    metrics.setScrollHeight(1900)
    await act(async () => {
      emitDaemonEvent({ sequence: 21, type: 'message.delta', payload: { sessionId: 'session-1', turnId: 't2', messageId: 'm4', role: 'assistant', delta: 'Streaming reply…' } })
      await settleMicrotasks()
    })
    expect(metrics.getScrollTop()).toBe(1900)

    // Once the owner scrolls away during streaming, further chunks must not fight them.
    metrics.setScrollTop(250)
    await act(async () => {
      list.dispatchEvent(new Event('scroll'))
      await settleMicrotasks()
    })
    metrics.setScrollHeight(2100)
    await act(async () => {
      emitDaemonEvent({ sequence: 22, type: 'message.delta', payload: { sessionId: 'session-1', turnId: 't2', messageId: 'm4', role: 'assistant', delta: ' more text' } })
      await settleMicrotasks()
    })
    expect(metrics.getScrollTop()).toBe(250)
  })

  it('also scrolls to the bottom when a queued/steered owner message enters via daemon event and honours prefers-reduced-motion', async () => {
    vi.spyOn(window, 'matchMedia').mockImplementation((query: string) => ({
      matches: query.includes('prefers-reduced-motion'),
      media: query,
      onchange: null,
      addListener: vi.fn(),
      removeListener: vi.fn(),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      dispatchEvent: vi.fn(),
    }) as MediaQueryList)

    const view = mountApp()
    await view.settle()

    const list = view.host.querySelector<HTMLElement>('.message-list')!
    const metrics = stubScrollMetrics(list, { scrollHeight: 1500, clientHeight: 400, scrollTop: 80 })
    await act(async () => {
      list.dispatchEvent(new Event('scroll'))
      await settleMicrotasks()
    })
    expect(view.host.querySelector('.jump-latest.is-shown')).not.toBeNull()

    // A queued or steered owner prompt arrives in sessionMessages.
    await act(async () => {
      emitDaemonEvent({
        sequence: 21,
        type: 'message.completed',
        payload: { sessionId: 'session-1', message: { id: 'm-queued', role: 'user', content: 'Queued prompt', createdAt: '2026-10-02T12:00:01.000Z' } }
      })
      await settleMicrotasks()
    })

    expect(metrics.scrollTo).toHaveBeenCalledWith({ top: 1500, behavior: 'auto' })
    expect(metrics.getScrollTop()).toBe(1500)
  })

  it('opens another conversation at its latest message even when the last one was scrolled up (issue #13)', async () => {
    const second: Session = { ...existingSession, id: 'session-2', title: 'Second chat', messages: [{ id: 'n1', role: 'user', content: 'Other question', createdAt: stamp }, { id: 'n2', role: 'assistant', content: 'Other reply', createdAt: stamp }] }
    h.fetchSnapshot.mockResolvedValue({ sequence: 20, runtimes: [claudeRuntime], agents: [claude], sessions: [existingSession, second], permissions: [], usage: [], usageSummary: { inputTokens: 0, outputTokens: 0 }, budgets: [], projects: [] })
    h.rpc.mockImplementation(async (method: string, params?: { sessionId?: string; id?: string }) => {
      if (method === 'events.replay') return { replayAvailable: true, events: [] }
      if (method === 'settings.get') return { settings: {} }
      if (method === 'skills.forAgent') return { skills: [] }
      if (method === 'agent.get') return { agent: claude }
      if (method === 'session.get') return { session: (params?.sessionId ?? params?.id) === 'session-2' ? second : existingSession }
      return {}
    })
    // Every transcript list, whichever element React keeps, measures 1600 tall with a 400 view.
    const tops = new WeakMap<Element, number>()
    const list = (node: Element) => node.classList.contains('message-list')
    const proto = HTMLElement.prototype
    const saved = { h: Object.getOwnPropertyDescriptor(proto, 'scrollHeight'), c: Object.getOwnPropertyDescriptor(proto, 'clientHeight'), t: Object.getOwnPropertyDescriptor(proto, 'scrollTop') }
    Object.defineProperty(proto, 'scrollHeight', { configurable: true, get(this: Element) { return list(this) ? 1600 : 0 } })
    Object.defineProperty(proto, 'clientHeight', { configurable: true, get(this: Element) { return list(this) ? 400 : 0 } })
    Object.defineProperty(proto, 'scrollTop', { configurable: true, get(this: Element) { return tops.get(this) ?? 0 }, set(this: Element, value: number) { tops.set(this, value) } })
    try {
      const view = mountApp()
      await view.settle()
      const first = view.host.querySelector<HTMLElement>('.message-list')!
      first.scrollTop = 100
      await act(async () => { first.dispatchEvent(new Event('scroll')); await settleMicrotasks() })
      expect(view.host.querySelector('.jump-latest.is-shown')).not.toBeNull()
      const row = view.host.querySelector<HTMLButtonElement>('.convo-open[title="Second chat"]')!
      await act(async () => { row.click(); await settleMicrotasks() })
      await view.settle()
      const now = view.host.querySelector<HTMLElement>('.message-list')!
      expect(now.scrollTop).toBe(1600)
      expect(view.host.querySelector('.jump-latest.is-shown')).toBeNull()
    } finally {
      for (const [key, descriptor] of [['scrollHeight', saved.h], ['clientHeight', saved.c], ['scrollTop', saved.t]] as const) {
        if (descriptor) Object.defineProperty(proto, key, descriptor); else delete (proto as unknown as Record<string, unknown>)[key]
      }
    }
  })

  it('jumps straight to the latest message in one click, and stays put near the threshold (issue #14)', async () => {
    const view = mountApp()
    await view.settle()
    const list = view.host.querySelector<HTMLElement>('.message-list')!
    const metrics = stubScrollMetrics(list, { scrollHeight: 1600, clientHeight: 400, scrollTop: 100 })
    await act(async () => { list.dispatchEvent(new Event('scroll')); await settleMicrotasks() })
    const button = view.host.querySelector<HTMLButtonElement>('.jump-latest')!
    expect(button.classList.contains('is-shown')).toBe(true)
    // Scrolling to just inside the show line keeps it shown (no blinking) and it is the same element.
    metrics.setScrollTop(1600 - 400 - 200)
    await act(async () => { list.dispatchEvent(new Event('scroll')); await settleMicrotasks() })
    expect(view.host.querySelector('.jump-latest')).toBe(button)
    expect(button.classList.contains('is-shown')).toBe(true)
    await act(async () => { button.click(); await settleMicrotasks() })
    expect(metrics.getScrollTop()).toBe(1600)
    expect(metrics.scrollTo).not.toHaveBeenCalled()
    expect(view.host.querySelector('.jump-latest')).toBe(button)
    expect(button.classList.contains('is-shown')).toBe(false)
    expect(button.tabIndex).toBe(-1)
  })

  it('shows past 360px, hides under 72px, and holds in between', () => {
    expect(jumpLatestShown(false, 400)).toBe(true)
    expect(jumpLatestShown(true, 200)).toBe(true)
    expect(jumpLatestShown(false, 200)).toBe(false)
    expect(jumpLatestShown(true, 50)).toBe(false)
  })
})
