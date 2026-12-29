// Retinue Web's stand-in for `src/tauri.ts` (owner, 28 November 2026; AGENTS.md "Retinue Web"), wired by the
// `../tauri` alias in `vite.web.config.ts`. It is the full main window in the owner's own browser on this
// computer, so `inDesktop` is true and every daemon call goes to the daemon's loopback web listener
// (`webTransport.ts`). The terminal is the daemon's own (Lane W), so a tab runs one too. What only the
// desktop shell can do (windows, tray, dialogs, dictation, updates) answers as the phone client does: a
// harmless empty value where a caller expects one, or "use the desktop app" for an action.
// `webTauri.parity.test.ts` fails when an export goes missing.

import { parsePermissionsPolicy, type PermissionsPolicy } from '../approvalContract'
import type { UsageAnalyticsRequest } from '../analyticsTypes'
import { parseCapabilities, parseExecSnapshot, parseModelCatalog } from '../executionContract'
import type { DaemonEvent, DaemonSupervisor, JsonRecord, Snapshot, WindowBackdrop } from '../types'
import { normalizeAnalytics } from '../ui/analyticsFormat'
import type { SettingsPageName } from '../ui/settingsIndex'
import type { UpdateCheckResult, UpdateInfo, UpdatePhaseState, UpdatePreferences, UpdateProgress, UpdatesState } from '../updatesContract'
import { openEvents, rpc as webRpc, type WebConnectionStatus } from './webTransport'

/** The desktop module's unlisten type; duplicated so no Tauri package is imported. */
export type UnlistenFn = () => void

/** True: this is the main window, talking to the real daemon (only the shell around it is a browser). */
export const inDesktop = true
/** False: real data, not the fixture preview. */
export const previewMode = false

const NOT_AVAILABLE = 'Not available in Retinue Web. Use the Retinue desktop app for this.'
const notAvailable = () => new Error(NOT_AVAILABLE)

export async function rpc<T>(method: string, params: JsonRecord = {}): Promise<T> {
  return webRpc<T>(method, params)
}

let cursor = 0
async function resyncFromSnapshot(): Promise<void> {
  try {
    const snapshot = await rpc<Snapshot>('app.snapshot')
    if (typeof snapshot?.sequence === 'number') cursor = Math.max(cursor, snapshot.sequence)
  } catch {
    // The socket reconnects and the next snapshot fetch retries.
  }
}

export async function fetchSnapshot() {
  const snapshot = await rpc<Snapshot>('app.snapshot')
  // A fresh snapshot is the new floor for the event cursor.
  if (typeof snapshot?.sequence === 'number') cursor = Math.max(cursor, snapshot.sequence)
  return snapshot
}

// ---------------------------------------------------------------------------
// Shared event fan-out: one socket, many listeners.

const eventHandlers = new Set<(event: DaemonEvent) => void>()
const connectionHandlers = new Set<(connected: boolean) => void>()
let unsubscribe: UnlistenFn | null = null
let lastStatus: WebConnectionStatus = 'connecting'

function publishConnection(status: WebConnectionStatus): void {
  if (status === lastStatus) return
  lastStatus = status
  const connected = status === 'online'
  for (const handler of [...connectionHandlers]) handler(connected)
}

function ensureSubscription(): void {
  if (unsubscribe) return
  unsubscribe = openEvents({
    // A live frame (the daemon's terminal) is outside the replay window: it is delivered as it is and
    // never moves the cursor, whose value is normally the frame's own sequence (Lane W).
    onEvent: (event) => {
      if (event.live !== true && typeof event.sequence === 'number') cursor = Math.max(cursor, event.sequence)
      for (const handler of [...eventHandlers]) handler(event)
    },
    onStatus: publishConnection,
    onResync: () => { void resyncFromSnapshot() },
  }, () => cursor)
}

function releaseSubscription(): void {
  if (eventHandlers.size > 0 || connectionHandlers.size > 0) return
  unsubscribe?.()
  unsubscribe = null
}

export async function listenForDaemonEvents(handler: (event: DaemonEvent) => void): Promise<UnlistenFn> {
  eventHandlers.add(handler)
  ensureSubscription()
  return () => { eventHandlers.delete(handler); releaseSubscription() }
}

export async function listenForDaemonConnection(handler: (connected: boolean) => void): Promise<UnlistenFn> {
  connectionHandlers.add(handler)
  ensureSubscription()
  handler(lastStatus === 'online')
  return () => { connectionHandlers.delete(handler); releaseSubscription() }
}

// ---------------------------------------------------------------------------
// Daemon reads.

export async function permissionsPolicyGet(): Promise<PermissionsPolicy> {
  return parsePermissionsPolicy(await rpc('permissions.policy.get'))
}

export async function runtimeCapabilities(runtimeId: string, agentId?: string) {
  return parseCapabilities(await rpc('runtime.capabilities', agentId ? { runtimeId, agentId } : { runtimeId }))
}

export async function runtimeModels(runtimeId: string, refresh = false) {
  return parseModelCatalog(await rpc('runtime.models', refresh ? { runtimeId, refresh: true } : { runtimeId }))
}

export async function execSnapshotLatest(sessionId: string) {
  return parseExecSnapshot(await rpc('exec.snapshot.latest', { sessionId }))
}

export async function fetchUsageAnalytics(request: UsageAnalyticsRequest) {
  const params: JsonRecord = { from: request.from, to: request.to, bucket: request.bucket, tz: request.tz }
  if (request.projectPath) params.projectPath = request.projectPath
  if (request.agentId) params.agentId = request.agentId
  const parsed = normalizeAnalytics(await rpc('usage.analytics', params))
  if (!parsed) throw new Error('internal: Usage analytics could not be loaded.')
  return parsed
}

// ---------------------------------------------------------------------------
// Re-exported exactly as the desktop module does.

export { parseAutoResolved, parseBypassActive, parsePermissionsPolicy } from '../approvalContract'
export type { AutoResolvedAction, BypassNotice, PermissionsPolicy } from '../approvalContract'

// ---------------------------------------------------------------------------
// Window/session selection. Harmless in memory: Retinue Web has one window, and the
// values only label which conversation the shell is showing.

let activeSession: string | null = null
let activeRuntime: string | null = null

export async function setActiveSession(sessionId: string | null): Promise<void> { activeSession = sessionId }
export async function getActiveSession(): Promise<string | null> { return activeSession }
export async function setActiveRuntime(runtimeId: string | null): Promise<void> { activeRuntime = runtimeId }
export async function getActiveRuntime(): Promise<string | null> { return activeRuntime }

/** Harmless no-op: there is one window and no settings sheet to open. */
const openHandlers = new Set<(sessionId: string | null) => void>()
/** The page is the window: opening a conversation from a notification only has to select it. */
export async function showMainWindow(sessionId?: string | null): Promise<void> { if (sessionId) for (const handler of openHandlers) handler(sessionId) }
export async function showMainSettings(sessionId?: string | null, page?: SettingsPageName): Promise<void> { void sessionId; void page }
export async function setCompanionVisibility(visible: boolean): Promise<void> { void visible }
export async function setCloseToTray(enabled: boolean): Promise<void> { void enabled }
export async function refreshTrayMenu(): Promise<void> { /* no tray in Retinue Web */ }
export async function setCompanionMode(mode: 'hidden' | 'petit' | 'home' | 'home-chat' | 'welcome', animate = true): Promise<void> { void mode; void animate }
export type CompanionEdge = 'n' | 's' | 'e' | 'w' | 'ne' | 'nw' | 'se' | 'sw'
export async function companionResizeBegin(edge: CompanionEdge): Promise<void> { void edge }
export async function companionResizeStep(): Promise<void> { /* Retinue Web has no companion window */ }
export async function companionResizeEnd(): Promise<[number, number] | null> { return null }
export async function setCompanionSizePreset(preset: 'large' | 'normal' | 'default'): Promise<boolean> { return preset === 'large' }
export async function quitRetinue(): Promise<void> { /* Retinue Web cannot quit the host */ }
export async function startDaemonEventStream(): Promise<void> { /* the socket opens with the first listener */ }
export async function ensureDaemon(): Promise<void> { /* the host runs the daemon */ }

/** The daemon supervisor lives in the desktop shell; Retinue Web sees it as running. */
const REMOTE_SUPERVISOR: DaemonSupervisor = { state: 'running', attempt: 0, nextRetryMs: null, lastExitCode: null }
export async function listenForDaemonSupervisor(_handler: (state: DaemonSupervisor) => void): Promise<UnlistenFn> { return () => undefined }
export async function daemonSupervisorState(): Promise<DaemonSupervisor> { return REMOTE_SUPERVISOR }
export async function restartDaemonNow(): Promise<DaemonSupervisor> { return REMOTE_SUPERVISOR }
export async function setApprovalBadge(count: number): Promise<void> { void count }

/** Empty values where a caller expects a list or a nullable display name. */
export async function companionMonitorOptions(): Promise<string[]> { return [] }
export async function currentCompanionMonitor(): Promise<string | null> { return null }
export async function setCompanionMonitor(monitorName: string): Promise<void> { void monitorName }

export async function listenForActiveSession(handler: (sessionId: string | null) => void): Promise<UnlistenFn> {
  openHandlers.add(handler)
  return () => { openHandlers.delete(handler) }
}
export async function listenForActiveRuntime(handler: (runtimeId: string | null) => void): Promise<UnlistenFn> {
  void handler
  return () => undefined
}
export async function listenForOpenSettings(handler: (page: SettingsPageName | null) => void): Promise<UnlistenFn> {
  void handler
  return () => undefined
}

// ---------------------------------------------------------------------------
// File dialogs and local-file work. A dialog that cannot open returns `null`,
// which every caller already reads as "cancelled"; anything that would hand
// back host file contents throws.

export async function openProjectFolder(): Promise<string | null> { return null }
export async function selectLocalFile(): Promise<string | null> { return null }
export async function selectMarkdownExportPath(): Promise<string | null> { return null }
export async function selectBlobExportPath(name: string): Promise<string | null> { void name; return null }
export async function selectBlobImportPath(): Promise<string | null> { return null }
export async function selectBackupExportPath(_suggestedName?: string): Promise<string | null> { return null }
export async function selectBackupImportPath(): Promise<string | null> { return null }
export async function selectDiagnosticsExportPath(): Promise<string | null> { return null }

export async function stagePromptFile(bytes: Uint8Array, name: string): Promise<string> { void bytes; void name; throw notAvailable() }
export async function stagePromptAttachment(bytes: Uint8Array): Promise<string> { void bytes; throw notAvailable() }
/** The browser reads its own clipboard through the page; the shell's native image read is not here. */
export async function readClipboardImage(): Promise<Uint8Array> { throw notAvailable() }
export async function writeDiagnosticsExport(selectionToken: string): Promise<{ path: string; sizeBytes: number; files: { name: string; sizeBytes: number }[] }> { void selectionToken; throw notAvailable() }
export async function writeMarkdownExport(selectionToken: string, text: string): Promise<void> { void selectionToken; void text; throw notAvailable() }
export async function readBlobImport(selectionToken: string): Promise<string> { void selectionToken; throw notAvailable() }
export async function writeBlobExport(selectionToken: string, text: string): Promise<void> { void selectionToken; void text; throw notAvailable() }

/** The parts of an export a caller may switch off; bots are always included. */
export type BackupInclude = {
  memory?: boolean
  skills?: boolean
  automations?: boolean
  settings?: boolean
}
export type BackupExportRequest = BackupInclude & { agentIds?: string[] }

export type BackupStats = { bots: number; memory: number; skills: number; automations: number; settings: number }

/** Preview of the diagnostics export: what the zip would contain. */
export type DiagnosticsPreview = {
  generatedAt: string
  fileName: string
  files: { name: string; sizeBytes: number }[]
}

export async function writeBackupExport(token: string, include?: BackupExportRequest): Promise<{ path: string; stats: BackupStats }> {
  void token
  void include
  throw notAvailable()
}

export async function previewBackupImport(token: string): Promise<never> { void token; throw notAvailable() }

export async function inspectLocalFile(path: string): Promise<{ path: string; fileName: string; sizeBytes: number }> { void path; throw notAvailable() }
export async function openInEditor(path: string, projectRoot?: string | null): Promise<void> { void path; void projectRoot; throw notAvailable() }
export async function saveGeneratedImage(sessionId: string, mediaId: string): Promise<boolean> { void sessionId; void mediaId; throw notAvailable() }
export async function revealInExplorer(path: string, projectRoot?: string | null): Promise<void> { void path; void projectRoot; throw notAvailable() }
export async function resolveProjectFile(path: string, projectRoot?: string | null): Promise<string> { void path; void projectRoot; throw notAvailable() }
export type RuntimeTerminalProvider = 'claude' | 'codex' | 'opencode'
export type RuntimeTerminalAction = 'login' | 'install'
export type RuntimeTerminalResult = { launched: boolean; terminal: 'wt' | 'powershell' }
/** Sign-in terminals run on the host, never in Retinue Web. */
export async function runtimeTerminal(provider: RuntimeTerminalProvider, action: RuntimeTerminalAction, accountId?: string | null): Promise<never> { void provider; void action; void accountId; throw notAvailable() }

export type HarnessUpdateResult = { provider: string; version: string }
/** Coding-agent CLI updates install on the host, never in Retinue Web. */
export async function harnessLatestVersion(provider: string): Promise<string> { void provider; throw notAvailable() }
export async function harnessUpdate(provider: string, currentVersion: string): Promise<HarnessUpdateResult> { void provider; void currentVersion; throw notAvailable() }

// ---------------------------------------------------------------------------
// Updates belong to the host install, not to Retinue Web.
//   `updatesGetState` → null (callers treat it as "no state to show").
//   `updatesCheck`    → the same error result the desktop returns off-shell.

export async function updatesGetState(): Promise<UpdatesState | null> { return null }
export async function updatesSetPreferences(preferences: UpdatePreferences): Promise<never> { void preferences; throw notAvailable() }
export async function updatesCheck(): Promise<UpdateCheckResult> { return { status: 'error', checkedAt: '', error: 'unavailable' } }
export async function updatesInstall(): Promise<void> { throw notAvailable() }
// Retinue Web never runs the desktop updater: no phase to report, no events to hear.
export async function updatesPhase(): Promise<UpdatePhaseState | null> { return null }
export async function listenForUpdateState(handler: (state: UpdatePhaseState) => void): Promise<UnlistenFn> { void handler; return () => undefined }
// The update marker is the desktop shell's; a browser never restarts into an update.
export async function listenForUpdateOutcome(handler: (outcome: { kind: 'updated' | 'incomplete'; from: string; to: string }) => void): Promise<UnlistenFn> { void handler; return () => undefined }
export async function listenForUpdateAvailable(handler: (info: UpdateInfo) => void): Promise<UnlistenFn> {
  void handler
  return () => undefined
}
export async function listenForUpdateProgress(handler: (progress: UpdateProgress) => void): Promise<UnlistenFn> {
  void handler
  return () => undefined
}

// ---------------------------------------------------------------------------
// Speech and dictation are native features on the host.

export type SpeechModelSummary = {
  id: string
  label: string
  description: string
  language: string
  streaming: boolean
  recommended: boolean
  sizeBytes: number
}

export type DictationEventPayload = { type: string; owner?: string; text?: string }

/** Empty values: no models in Retinue Web, and dictation is never ready here. */
export async function speechModels(): Promise<SpeechModelSummary[]> { return [] }
export async function dictationModelStatus(modelId: string): Promise<{ modelId: string; ready: boolean; sizeBytes: number }> {
  return { modelId, ready: false, sizeBytes: 0 }
}
export async function dictationCloudWarm(): Promise<{ clientReady: boolean; signedIn: boolean; dnsOk: boolean }> {
  return { clientReady: false, signedIn: false, dnsOk: false }
}

export async function downloadSpeechModel(modelId: string): Promise<{ modelId: string; directory: string }> { void modelId; throw notAvailable() }
export async function startDictation(modelId: string, owner = 'desktop'): Promise<void> { void modelId; void owner; throw notAvailable() }
/** Stopping is a no-op: Retinue Web never started dictation. */
export async function stopDictation(owner = 'desktop'): Promise<void> { void owner }
export async function cancelDictation(owner = 'desktop'): Promise<void> { void owner }

export async function listenForDictation(handler: (event: DictationEventPayload) => void): Promise<UnlistenFn> {
  void handler
  return () => undefined
}
export async function listenForDictationToggle(handler: () => void): Promise<UnlistenFn> {
  void handler
  return () => undefined
}
export async function listenForSpeechDownload(handler: (progress: { modelId: string; completed: number; total: number }) => void): Promise<UnlistenFn> {
  void handler
  return () => undefined
}

// The terminal is the daemon's own (Lane W, 28 November 2026), so a signed-in tab runs one through
// `/v1/rpc` and receives its four live frames on the tab's `/v1/events` socket.
export type TerminalShell = 'powershell' | 'pwsh' | 'cmd' | 'git-bash' | 'sh' | 'bash' | 'zsh' | 'fish'
export type TerminalStatus = 'running' | 'exited'
export type TerminalOpened = { id: string; sessionId: string; projectPath: string; cwd: string; shell: string; cols: number; rows: number; status: TerminalStatus; pid: number | null; exitCode: number | null; startedAt: string }
export type TerminalInfo = TerminalOpened & { running: boolean }
export type TerminalOutput = { id: string; seq: number; data: string }
export type TerminalExit = { id: string; exitCode: number | null }
export type TerminalGap = { id: string; from: number; to: number }
export type TerminalChanged = { id: string; status: TerminalStatus | 'closed' }
export type TerminalState = { terminal: TerminalOpened; history: string; seq: number }
export async function terminalOpen(sessionId: string, options: { cwd?: string | null; shell?: TerminalShell; cols?: number; rows?: number } = {}): Promise<TerminalOpened> {
  const reply = await rpc<{ terminal: TerminalOpened }>('terminal.open', { sessionId, cwd: options.cwd ?? null, shell: options.shell ?? null, cols: options.cols ?? null, rows: options.rows ?? null })
  return reply.terminal
}
export async function terminalWrite(id: string, data: string): Promise<void> { await rpc('terminal.write', { id, data }) }
export async function terminalResize(id: string, cols: number, rows: number): Promise<void> { await rpc('terminal.resize', { id, cols, rows }) }
export async function terminalClose(id: string): Promise<void> { await rpc('terminal.close', { id }) }
export async function terminalList(sessionId?: string | null): Promise<TerminalInfo[]> {
  const reply = await rpc<{ terminals?: TerminalOpened[] }>('terminal.list', sessionId ? { sessionId } : {})
  return (reply.terminals ?? []).map((terminal) => ({ ...terminal, running: terminal.status === 'running' }))
}
export async function terminalState(id: string): Promise<TerminalState> { return rpc<TerminalState>('terminal.state', { id }) }
export async function listenForTerminalOutput(handler: (output: TerminalOutput) => void): Promise<UnlistenFn> {
  return listenForDaemonEvents((event) => { if (event.type === 'terminal.output') handler(event.payload as TerminalOutput) })
}
export async function listenForTerminalExit(handler: (exit: TerminalExit) => void): Promise<UnlistenFn> {
  return listenForDaemonEvents((event) => { if (event.type === 'terminal.exit') handler(event.payload as TerminalExit) })
}
export async function listenForTerminalGap(handler: (gap: TerminalGap) => void): Promise<UnlistenFn> {
  return listenForDaemonEvents((event) => { if (event.type === 'terminal.gap') handler(event.payload as TerminalGap) })
}
export async function listenForTerminalChanged(handler: (change: TerminalChanged) => void): Promise<UnlistenFn> {
  return listenForDaemonEvents((event) => { if (event.type === 'terminal.changed') handler(event.payload as TerminalChanged) })
}

/** Retinue Web has no native window, so there is no frosted backdrop to apply or read. */
const NO_WEB_BACKDROP: WindowBackdrop = { effect: 'none', active: false, transparencyOff: false, reason: 'Not running in the desktop app.' }
export async function mainWindowReady(): Promise<void> { /* Retinue Web has no native window */ }
export async function applyWindowBackdrop(enabled: boolean, dark: boolean): Promise<WindowBackdrop> { void enabled; void dark; return NO_WEB_BACKDROP }
export async function windowBackdropState(): Promise<WindowBackdrop> { return NO_WEB_BACKDROP }

/** A browser tab has no desktop window, so it claims no window abilities; its terminal is the daemon's. */
export type PlatformCapabilities = {
  os: string
  sessionType: 'win32' | 'x11' | 'wayland' | 'unknown'
  glass: boolean
  alwaysOnTop: boolean
  globalShortcuts: boolean
  positionWindows: boolean
  terminal: boolean
}
export async function platformCapabilities(): Promise<PlatformCapabilities> {
  return { os: 'web', sessionType: 'unknown', glass: false, alwaysOnTop: false, globalShortcuts: false, positionWindows: false, terminal: true }
}
