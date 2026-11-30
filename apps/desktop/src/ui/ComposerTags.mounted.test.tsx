// @vitest-environment happy-dom
// The composer shows the employees and projects a draft names with @ and # as
// chips while typing. Display only: the text that is sent is unchanged.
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

import { App } from './App'
import type { Agent, Project, Runtime, Session, Snapshot } from '../types'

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
function session(partial: Pick<Session, 'id' | 'runtimeId'> & Partial<Session>): Session {
  return { title: '', projectPath: 'C:/work/site', state: 'idle', updatedAt: stamp, messages: [], ...partial }
}
function project(partial: Pick<Project, 'id' | 'name' | 'path' | 'sortOrder'> & Partial<Project>): Project {
  return { ...partial }
}

const claudeRuntime = runtime({ id: 'runtime-claude', provider: 'claude' })
const claude = agent({ id: 'agent-claude', name: 'Claude', color: '#f38c6f', runtimeId: 'runtime-claude', sortOrder: 0 })
const ada = agent({ id: 'agent-ada', name: 'Ada', color: '#7cc4ff', runtimeId: 'runtime-claude', sortOrder: 1 })
const claudeSession = session({ id: 'session-claude', runtimeId: 'runtime-claude', agentId: 'agent-claude', title: 'Landing page copy' })
// Waveora carries an emoji icon; Beacon has none, so it shows ProjectIcon's folder placeholder.
const waveora = project({ id: 'project-waveora', name: 'Waveora', path: 'C:/work/waveora', sortOrder: 0, overrides: { icon: { kind: 'emoji', value: '🌊', color: null } } })
const beacon = project({ id: 'project-beacon', name: 'Beacon', path: 'C:/work/beacon', sortOrder: 1 })

function snapshot(overrides: Partial<Snapshot> = {}): Snapshot {
  return { sequence: 20, runtimes: [claudeRuntime], agents: [claude, ada], sessions: [claudeSession], permissions: [], usage: [], usageSummary: { inputTokens: 100, outputTokens: 50 }, budgets: [], projects: [waveora, beacon], ...overrides }
}

async function settleMicrotasks() { for (let index = 0; index < 20; index++) await Promise.resolve() }

function mountApp() {
  const host = document.createElement('div')
  document.body.append(host)
  const root: Root = createRoot(host)
  let unmounted = false
  act(() => root.render(<StrictMode><App /></StrictMode>))
  return {
    host,
    async settle() { await act(async () => { await settleMicrotasks(); await vi.advanceTimersByTimeAsync(40); await settleMicrotasks() }) },
    unmount() { if (unmounted) return; unmounted = true; act(() => root.unmount()); host.remove() },
  }
}

let mounted: ReturnType<typeof mountApp>[] = []
function startApp() { const view = mountApp(); mounted.push(view); return view }

function configure(snapshotValue = snapshot(), activeSession = 'session-claude') {
  h.fetchSnapshot.mockResolvedValue(snapshotValue)
  h.ensureDaemon.mockResolvedValue(undefined)
  h.startDaemonEventStream.mockResolvedValue(undefined)
  h.getActiveSession.mockResolvedValue(activeSession)
  h.getActiveRuntime.mockResolvedValue('runtime-claude')
  for (const key of ['setActiveSession', 'setActiveRuntime', 'setCompanionMode', 'setCompanionVisibility', 'setCompanionMonitor', 'refreshTrayMenu'] as const) h[key].mockResolvedValue(undefined)
  h.companionMonitorOptions.mockResolvedValue([])
  h.currentCompanionMonitor.mockResolvedValue(null)
  h.rpc.mockImplementation(async (method: string) => {
    if (method === 'events.replay') return { replayAvailable: true, events: [] }
    if (method === 'settings.get') return { settings: {} }
    if (method === 'skills.forAgent') return { skills: [] }
    if (method === 'agent.get') return { agent: claude }
    if (method === 'session.model.update') return { session: claudeSession }
    return {}
  })
  const stop = vi.fn()
  for (const key of ['listenForDaemonEvents', 'listenForDaemonConnection', 'listenForActiveSession', 'listenForActiveRuntime', 'listenForOpenSettings', 'directListen'] as const) h[key].mockResolvedValue(stop)
  h.getCurrentWindow.mockReturnValue({ onDragDropEvent: vi.fn().mockResolvedValue(stop) })
}

beforeEach(() => {
  vi.useFakeTimers()
  vi.setSystemTime(new Date('2026-10-02T12:00:00.000Z'))
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  vi.stubGlobal('localStorage', { getItem: vi.fn(() => null), setItem: vi.fn(), removeItem: vi.fn(), clear: vi.fn() })
  for (const mock of Object.values(h)) if (typeof mock === 'function' && 'mockReset' in mock) (mock as ReturnType<typeof vi.fn>).mockReset()
  configure()
})

afterEach(() => {
  for (const view of mounted.splice(0)) view.unmount()
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  window.history.replaceState({}, '', '/')
})

function composer(view: ReturnType<typeof mountApp>) {
  const textarea = view.host.querySelector<HTMLTextAreaElement>('.composer-box textarea')
  if (!textarea) throw new Error('no composer textarea')
  return textarea
}
async function typeIn(view: ReturnType<typeof mountApp>, value: string) {
  const textarea = composer(view)
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(textarea, value)
    textarea.setSelectionRange(value.length, value.length)
    textarea.dispatchEvent(new Event('input', { bubbles: true }))
    await settleMicrotasks()
  })
}
const tagText = (node: Element | null) => node?.textContent ?? ''

describe('composer tags', () => {
  it('shows a chip for a named employee and each named project, with the icon or its placeholder', async () => {
    const view = startApp()
    await view.settle()

    await typeIn(view, '@Ada #Waveora #Beacon')
    const group = view.host.querySelector('[role="group"][aria-label="People and projects named in this draft"]')
    expect(group).not.toBeNull()

    const agentChip = view.host.querySelector('.composer-tag-agent')
    expect(tagText(agentChip)).toContain('Ada')
    expect(agentChip?.querySelector('canvas.blob-canvas')).not.toBeNull()

    const projectChips = [...view.host.querySelectorAll('.composer-tag-project')]
    const waveoraChip = projectChips.find((chip) => tagText(chip).includes('Waveora')) ?? null
    const beaconChip = projectChips.find((chip) => tagText(chip).includes('Beacon')) ?? null
    expect(tagText(waveoraChip)).toContain('Waveora')
    expect(waveoraChip?.querySelector('.project-icon-emoji')?.textContent).toBe('🌊')
    expect(tagText(beaconChip)).toContain('Beacon')
    expect(beaconChip?.querySelector('svg')).not.toBeNull()
  })

  it('removes only the chip whose token is deleted', async () => {
    const view = startApp()
    await view.settle()

    await typeIn(view, '@Ada #Waveora')
    expect(view.host.querySelectorAll('.composer-tag')).toHaveLength(2)

    await typeIn(view, 'ping @Ada')
    expect(view.host.querySelectorAll('.composer-tag')).toHaveLength(1)
    expect(tagText(view.host.querySelector('.composer-tag-agent'))).toContain('Ada')
    expect(view.host.querySelector('.composer-tag-project')).toBeNull()

    await typeIn(view, '#Waveora')
    expect(view.host.querySelectorAll('.composer-tag')).toHaveLength(1)
    expect(view.host.querySelector('.composer-tag-agent')).toBeNull()
    expect(tagText(view.host.querySelector('.composer-tag-project'))).toContain('Waveora')
  })

  it('shows no chips for a plain draft', async () => {
    const view = startApp()
    await view.settle()

    await typeIn(view, 'hello team, keep it short')
    expect(view.host.querySelector('.composer-tags')).toBeNull()
    expect(view.host.querySelectorAll('.composer-tag')).toHaveLength(0)
  })
})
