import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { UsageAnalyticsRequest } from './analyticsTypes'
import { parsePermissionsPolicy, type PermissionsPolicy } from './approvalContract'
import { parseCapabilities, parseExecSnapshot, parseModelCatalog } from './executionContract'
import type { DaemonEvent, DaemonSupervisor, JsonRecord, Snapshot, WindowBackdrop } from './types'
import { normalizeAnalytics } from './ui/analyticsFormat'
import { settingsPageFromEvent, type SettingsPageName } from './ui/settingsIndex'
import {
  knownUpdateError, parseUpdateCheck, parseUpdateInfo, parseUpdatePhaseState, parseUpdatePreferences, parseUpdateProgress, parseUpdatesState, safeUpdateFailureMessage, updateFailureCode,
  type UpdateCheckResult, type UpdateInfo, type UpdatePhaseState, type UpdatePreferences, type UpdateProgress, type UpdatesState,
} from './updatesContract'
import { reducedMotion } from './ui/reducedMotion'

export { parseAutoResolved, parseBypassActive, parsePermissionsPolicy } from './approvalContract'
export type { AutoResolvedAction, BypassNotice, PermissionsPolicy } from './approvalContract'

export const inDesktop = isTauri()
/** True only in the browser preview build, which replaces this module with fixtures. */
export const previewMode = false

export async function rpc<T>(method: string, params: JsonRecord = {}): Promise<T> {
  if (!inDesktop) throw new Error('The local Retinue daemon is available only in the desktop app.')
  return invoke<T>('daemon_rpc', { method, params })
}

/** Saves image bytes where the daemon can read them and returns the path. */
export async function stagePromptAttachment(bytes: Uint8Array): Promise<string> {
  if (!inDesktop) throw new Error('Attachments are available only in the desktop app.')
  return invoke<string>('stage_prompt_attachment', bytes)
}

/** Keeps a copy of a dropped file where the coding agent can open it and returns the path. */
export async function stagePromptFile(bytes: Uint8Array, name: string): Promise<string> {
  if (!inDesktop) throw new Error('Files can be attached only in the desktop app.')
  return invoke<string>('stage_prompt_file', bytes, { headers: { 'x-file-name': encodeURIComponent(name) } })
}

/** Reads PNG bytes from the native clipboard after a user paste gesture. */
export async function readClipboardImage(): Promise<Uint8Array> {
  if (!inDesktop) throw new Error('Clipboard images are available only in the desktop app.')
  return new Uint8Array(await invoke<ArrayBuffer>('clipboard_image'))
}
export async function openProjectFolder(): Promise<string | null> {
  if (!inDesktop) return null
  return invoke<string | null>('select_project_folder')
}

export async function selectLocalFile(): Promise<string | null> {
  if (!inDesktop) return null
  return invoke<string | null>('select_local_file')
}

export async function selectMarkdownExportPath(format: 'markdown' | 'html' = 'markdown'): Promise<string | null> {
  if (!inDesktop) return null
  return invoke<string | null>('select_markdown_export_path', format === 'html' ? { format } : {})
}

export async function writeMarkdownExport(selectionToken: string, text: string): Promise<void> {
  if (!inDesktop) throw new Error('Export to a file is available only in the desktop app.')
  await invoke('write_selected_export_text', { selectionToken, text })
}

export async function selectBlobExportPath(name: string): Promise<string | null> {
  if (!inDesktop) return null
  return invoke<string | null>('select_blob_export_path', { name })
}

export async function selectBlobImportPath(): Promise<string | null> {
  if (!inDesktop) return null
  return invoke<string | null>('select_blob_import_path')
}

export async function readBlobImport(selectionToken: string): Promise<string> {
  if (!inDesktop) throw new Error('Blob import is available only in the desktop app.')
  return invoke<string>('read_blob_import', { selectionToken })
}

export async function writeBlobExport(selectionToken: string, text: string): Promise<void> {
  await writeMarkdownExport(selectionToken, text)
}

/** The parts of an export a caller may switch off; bots are always included. */
export type BackupInclude = {
  memory?: boolean
  skills?: boolean
  automations?: boolean
  settings?: boolean
}

/** An export request: the switches above, plus `agentIds` for a bot template (only those bots, their approved notes and schedules, no settings). */
export type BackupExportRequest = BackupInclude & { agentIds?: string[] }

export type BackupStats = { bots: number; memory: number; skills: number; automations: number; settings: number }

/** Save dialog for a `.retinue-backup.json`; returns an opaque selection token. A bot template suggests the bot's name. */
export async function selectBackupExportPath(suggestedName?: string): Promise<string | null> {
  if (!inDesktop) return null
  return invoke<string | null>('select_backup_export_path', { suggestedName: suggestedName ?? null })
}

/** Open dialog for a `.retinue-backup.json`; returns an opaque selection token. */
export async function selectBackupImportPath(): Promise<string | null> {
  if (!inDesktop) return null
  return invoke<string | null>('select_backup_import_path')
}

/** Asks the daemon for a document and writes it to the chosen path. */
export async function writeBackupExport(token: string, include?: BackupExportRequest): Promise<{ path: string; stats: BackupStats }> {
  if (!inDesktop) throw new Error('Backups are available only in the desktop app.')
  return invoke<{ path: string; stats: BackupStats }>('backup_export_write', { selectionToken: token, include: include ?? null })
}

/**
 * Reads and validates a chosen backup file through the daemon. The file text
 * never reaches the renderer; the returned preview carries only counts,
 * conflicts and warnings. Import is completed by calling `rpc('backup.import',
 * { previewId, resolutions })` directly.
 */
export async function previewBackupImport(token: string) {
  if (!inDesktop) throw new Error('Backups are available only in the desktop app.')
  return invoke<{
    previewId: string
    counts: BackupStats
    conflicts: {
      bots: { exportId: string; name: string; existingAgentId: string }[]
      skills: { name: string; same: boolean }[]
      memory: { id: string; identical: boolean }[]
      settings: { key: string; current: unknown; incoming: unknown }[]
    }
    warnings: string[]
  }>('backup_import_preview', { selectionToken: token })
}

/** Preview of the diagnostics export: what the zip would contain. */
export type DiagnosticsPreview = {
  generatedAt: string
  fileName: string
  files: { name: string; sizeBytes: number }[]
}

/** Save dialog for the diagnostics `.zip`; returns an opaque selection token. */
export async function selectDiagnosticsExportPath(): Promise<string | null> {
  if (!inDesktop) return null
  return invoke<string | null>('select_diagnostics_export_path')
}

/** Asks the daemon for the diagnostics zip and writes it to the chosen path. */
export async function writeDiagnosticsExport(token: string): Promise<{ path: string; sizeBytes: number; files: { name: string; sizeBytes: number }[] }> {
  if (!inDesktop) throw new Error('Diagnostics are available only in the desktop app.')
  return invoke<{ path: string; sizeBytes: number; files: { name: string; sizeBytes: number }[] }>('diagnostics_export_write', { selectionToken: token })
}

export async function inspectLocalFile(path: string): Promise<{ path: string; fileName: string; sizeBytes: number }> {
  if (!inDesktop) throw new Error('Local file validation is available only in the desktop app.')
  return invoke<{ path: string; fileName: string; sizeBytes: number }>('inspect_local_file', { path })
}

export async function openInEditor(path: string, projectRoot?: string | null): Promise<void> {
  if (!inDesktop) throw new Error('Open-in-editor is available only in the desktop app.')
  await invoke('open_in_editor', { path, projectRoot: projectRoot ?? null })
}

/** Opens the save dialog and writes a generated image there. False when the owner cancels. The renderer never holds its path. */
export async function saveGeneratedImage(sessionId: string, mediaId: string): Promise<boolean> {
  if (!inDesktop) throw new Error('Saving is available only in the desktop app.')
  return invoke<boolean>('save_generated_image', { sessionId, mediaId })
}

export async function revealInExplorer(path: string, projectRoot?: string | null): Promise<void> {
  if (!inDesktop) throw new Error('File Explorer is available only in the desktop app.')
  await invoke('reveal_in_explorer', { path, projectRoot: projectRoot ?? null })
}

export async function resolveProjectFile(path: string, projectRoot?: string | null): Promise<string> {
  if (!inDesktop) throw new Error('Path resolution is available only in the desktop app.')
  return invoke<string>('resolve_project_file', { path, projectRoot: projectRoot ?? null })
}

/** The providers and actions `runtimeTerminal` accepts; never a command string. */
export type RuntimeTerminalProvider = 'claude' | 'codex' | 'opencode'
export type RuntimeTerminalAction = 'login' | 'install'
export type RuntimeTerminalResult = { launched: boolean; terminal: 'wt' | 'powershell' }

/**
 * Opens a visible terminal window running the provider's fixed login or install
 * command, so an expired CLI sign-in can be fixed without leaving the app. The
 * command text lives in the native table; only these values cross. With an
 * account id, the shell asks the daemon for that account's environment and runs
 * the provider's own sign-in for it, so the provider writes its own credential
 * into its own folder. Only sign-in takes an account.
 */
export async function runtimeTerminal(provider: RuntimeTerminalProvider, action: RuntimeTerminalAction, accountId?: string | null): Promise<RuntimeTerminalResult> {
  if (!inDesktop) throw new Error('Sign-in terminals are available only in the desktop app.')
  return invoke<RuntimeTerminalResult>('runtime_terminal', { provider, action, accountId: accountId ?? null })
}

export type HarnessUpdateResult = { provider: string; version: string }

export async function harnessLatestVersion(provider: string): Promise<string> {
  if (!inDesktop) throw new Error('Harness updates are available only in the desktop app.')
  return invoke<string>('harness_latest_version', { provider })
}

export async function harnessUpdate(provider: string, currentVersion: string): Promise<HarnessUpdateResult> {
  if (!inDesktop) throw new Error('Harness updates are available only in the desktop app.')
  return invoke<HarnessUpdateResult>('harness_update', { provider, currentVersion })
}

export async function showMainWindow(sessionId?: string | null): Promise<void> {
  if (!inDesktop) return
  await invoke('show_main_window', { sessionId: sessionId ?? await getActiveSession() })
}

export async function showMainSettings(sessionId?: string | null, page?: SettingsPageName): Promise<void> {
  if (!inDesktop) return
  await invoke('show_main_settings', { sessionId: sessionId ?? await getActiveSession(), page: page ?? null })
}

export async function setActiveSession(sessionId: string | null): Promise<void> {
  if (inDesktop) await invoke('set_active_session', { sessionId })
}

export async function getActiveSession(): Promise<string | null> {
  if (!inDesktop) return null
  return invoke<string | null>('get_active_session')
}

export async function setActiveRuntime(runtimeId: string | null): Promise<void> {
  if (inDesktop) await invoke('set_active_runtime', { runtimeId })
}

export async function getActiveRuntime(): Promise<string | null> {
  if (!inDesktop) return null
  return invoke<string | null>('get_active_runtime')
}

export async function setCompanionVisibility(visible: boolean): Promise<void> {
  if (inDesktop) await invoke('set_companion_visible', { visible })
}

export async function setCloseToTray(enabled: boolean): Promise<void> {
  if (inDesktop) await invoke('set_close_to_tray', { enabled })
}

export async function companionMonitorOptions(): Promise<string[]> {
  if (!inDesktop) return []
  return invoke<string[]>('companion_monitor_options')
}

export async function currentCompanionMonitor(): Promise<string | null> {
  if (!inDesktop) return null
  return invoke<string | null>('current_companion_monitor')
}

export async function setCompanionMonitor(monitorName: string): Promise<void> {
  if (inDesktop) await invoke('set_companion_monitor', { monitorName })
}

export async function refreshTrayMenu(): Promise<void> {
  if (inDesktop) await invoke('refresh_tray_menu')
}

export async function setCompanionMode(mode: 'hidden' | 'petit' | 'home' | 'home-chat' | 'welcome', animate = !reducedMotion()): Promise<void> {
  if (inDesktop) await invoke('set_companion_mode', { mode, animate })
}

/** The companion window is frameless, so the page draws its own resize handles and the shell resizes it from the real cursor position. */
export type CompanionEdge = 'n' | 's' | 'e' | 'w' | 'ne' | 'nw' | 'se' | 'sw'
export async function companionResizeBegin(edge: CompanionEdge): Promise<void> {
  if (inDesktop) await invoke('companion_resize_begin', { edge })
}
export async function companionResizeStep(): Promise<void> {
  if (inDesktop) await invoke('companion_resize_step')
}
/** Ends a drag; the shell remembers the size. Returns it in logical pixels, or null outside the desktop app. */
export async function companionResizeEnd(): Promise<[number, number] | null> {
  return inDesktop ? invoke<[number, number]>('companion_resize_end') : null
}
/** `large` grows the expanded companion, `normal` returns to the remembered size, `default` forgets it. Resolves to whether it is now large. */
export async function setCompanionSizePreset(preset: 'large' | 'normal' | 'default'): Promise<boolean> {
  return inDesktop ? invoke<boolean>('set_companion_size_preset', { preset }) : preset === 'large'
}

export async function quitRetinue(): Promise<void> {
  if (inDesktop) await invoke('quit_retinue')
}

export async function startDaemonEventStream(): Promise<void> {
  if (inDesktop) await invoke('daemon_events_start')
}

export async function ensureDaemon(): Promise<void> {
  if (inDesktop) await invoke('ensure_daemon')
}

/** Outside the desktop app the daemon is never supervised here, so it reads as running. */
const NO_SUPERVISOR: DaemonSupervisor = { state: 'running', attempt: 0, nextRetryMs: null, lastExitCode: null }

/** Every change of the daemon supervisor: running, restarting, gave up. */
export async function listenForDaemonSupervisor(handler: (state: DaemonSupervisor) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listen<DaemonSupervisor>('daemon-supervisor', (event) => handler(event.payload))
}

/** The supervisor's current reading, or `running` outside the desktop app. */
export async function daemonSupervisorState(): Promise<DaemonSupervisor> {
  if (!inDesktop) return NO_SUPERVISOR
  try { return await invoke<DaemonSupervisor>('daemon_supervisor_state') } catch { return NO_SUPERVISOR }
}

/** Restarts the daemon now, whatever the backoff was. */
export async function restartDaemonNow(): Promise<DaemonSupervisor> {
  if (!inDesktop) return NO_SUPERVISOR
  return invoke<DaemonSupervisor>('daemon_restart_now')
}

export async function listenForActiveSession(handler: (sessionId: string | null) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listen<string | null>('active-session', (event) => handler(event.payload))
}

export async function listenForActiveRuntime(handler: (runtimeId: string | null) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listen<string | null>('active-runtime', (event) => handler(event.payload))
}

export async function listenForOpenSettings(handler: (page: SettingsPageName | null) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listen('retinue-open-settings', (event) => handler(settingsPageFromEvent(event.payload)))
}

export async function listenForDaemonEvents(handler: (event: DaemonEvent) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listen<DaemonEvent>('daemon-event', (event) => handler(event.payload))
}

export async function listenForDaemonConnection(handler: (connected: boolean) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listen<boolean>('daemon-connection', (event) => handler(event.payload))
}

/** The window's snapshot: older idle conversations arrive as `partial` summaries and load when opened (wave 13). */
export async function fetchSnapshot() {
  return rpc<Snapshot>('app.snapshot', { lazy: true })
}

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

export async function updatesGetState(): Promise<UpdatesState | null> {
  if (!inDesktop) return null
  try { return parseUpdatesState(await invoke('updates_get_state')) } catch { return null }
}

export async function updatesSetPreferences(preferences: UpdatePreferences): Promise<UpdatesState> {
  if (!inDesktop) throw new Error(safeUpdateFailureMessage('unavailable'))
  const args = parseUpdatePreferences(preferences)
  const preferencesArgs: Record<string, unknown> = {}
  if (args.channel) preferencesArgs.channel = args.channel
  if (typeof args.autoCheck === 'boolean') preferencesArgs.autoCheck = args.autoCheck
  try {
    const parsed = parseUpdatesState(await invoke('updates_set_preferences', preferencesArgs))
    if (!parsed) throw new Error(safeUpdateFailureMessage(null))
    return parsed
  } catch (reason) {
    throw new Error(safeUpdateFailureMessage(reason))
  }
}

export async function updatesCheck(): Promise<UpdateCheckResult> {
  if (!inDesktop) return { status: 'error', checkedAt: '', error: 'unavailable' }
  try {
    return parseUpdateCheck(await invoke('updates_check')) ?? { status: 'error', checkedAt: '' }
  } catch (reason) {
    const code = knownUpdateError(updateFailureCode(reason))
    return { status: 'error', checkedAt: '', ...(code ? { error: code } : {}) }
  }
}

export async function updatesInstall(): Promise<void> {
  if (!inDesktop) throw new Error(safeUpdateFailureMessage('unavailable'))
  try { await invoke('updates_install') } catch (reason) { throw new Error(safeUpdateFailureMessage(reason)) }
}

export async function listenForUpdateAvailable(handler: (info: UpdateInfo) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listen('retinue-update-available', (event) => {
    const info = parseUpdateInfo(event.payload)
    if (info) handler(info)
  })
}

export async function listenForUpdateState(handler: (state: UpdatePhaseState) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listen('updates-state', (event) => {
    const state = parseUpdatePhaseState(event.payload)
    if (state) handler(state)
  })
}

/** What the shell's update marker found at this start, after a quiet update (`retinue-updated`, `retinue-update-incomplete`). */
export async function listenForUpdateOutcome(handler: (outcome: { kind: 'updated' | 'incomplete'; from: string; to: string }) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  const read = (kind: 'updated' | 'incomplete') => (event: { payload: unknown }) => {
    const payload = (event.payload ?? {}) as { from?: unknown; to?: unknown }
    if (typeof payload.from === 'string' && typeof payload.to === 'string') handler({ kind, from: payload.from, to: payload.to })
  }
  const stops = await Promise.all([listen('retinue-updated', read('updated')), listen('retinue-update-incomplete', read('incomplete'))])
  return () => { for (const stop of stops) stop() }
}

export async function updatesPhase(): Promise<UpdatePhaseState | null> {
  if (!inDesktop) return null
  try { return parseUpdatePhaseState(await invoke('updates_phase')) } catch { return null }
}

export async function listenForUpdateProgress(handler: (progress: UpdateProgress) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listen('retinue-update-progress', (event) => {
    const progress = parseUpdateProgress(event.payload)
    if (progress) handler(progress)
  })
}

export async function fetchUsageAnalytics(request: UsageAnalyticsRequest) {
  const params: JsonRecord = { from: request.from, to: request.to, bucket: request.bucket, tz: request.tz }
  if (request.projectPath) params.projectPath = request.projectPath
  if (request.agentId) params.agentId = request.agentId
  const parsed = normalizeAnalytics(await rpc('usage.analytics', params))
  if (!parsed) throw new Error('internal: Usage analytics could not be loaded.')
  return parsed
}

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

export async function speechModels(): Promise<SpeechModelSummary[]> {
  if (!inDesktop) return []
  return invoke<SpeechModelSummary[]>('speech_models')
}

export async function dictationModelStatus(modelId: string): Promise<{ modelId: string; ready: boolean; sizeBytes: number }> {
  if (!inDesktop) return { modelId, ready: false, sizeBytes: 0 }
  return invoke<{ modelId: string; ready: boolean; sizeBytes: number }>('speech_model_status', { modelId })
}

/** Warm the cloud dictation path (client, sign-in, DNS) without sending a request. */
export async function dictationCloudWarm(): Promise<{ clientReady: boolean; signedIn: boolean; dnsOk: boolean }> {
  if (!inDesktop) return { clientReady: false, signedIn: false, dnsOk: false }
  return invoke<{ clientReady: boolean; signedIn: boolean; dnsOk: boolean }>('dictation_cloud_warm')
}

export async function downloadSpeechModel(modelId: string): Promise<{ modelId: string; directory: string }> {
  if (!inDesktop) throw new Error('Speech models are available only in the desktop app.')
  return invoke<{ modelId: string; directory: string }>('speech_model_download', { modelId })
}

export async function startDictation(modelId: string, owner = 'desktop'): Promise<void> {
  if (!inDesktop) throw new Error('Dictation is available only in the desktop app.')
  await invoke('dictation_start', { modelId, owner })
}

export async function stopDictation(owner = 'desktop'): Promise<void> {
  if (!inDesktop) return
  await invoke('dictation_stop', { owner })
}

export async function cancelDictation(owner = 'desktop'): Promise<void> {
  if (!inDesktop) return
  await invoke('dictation_cancel', { owner })
}

export async function listenForDictation(handler: (event: DictationEventPayload) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listen<DictationEventPayload>('retinue-dictation', (event) => handler(event.payload))
}

export async function listenForDictationToggle(handler: () => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listen('retinue-dictation-toggle', () => handler())
}

export async function listenForSpeechDownload(handler: (progress: { modelId: string; completed: number; total: number }) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listen<{ modelId: string; completed: number; total: number }>('retinue-speech-download', (event) => handler(event.payload))
}

/** Main-window owned waiting badge; non-Windows platforms keep the tray tooltip. */
export async function setApprovalBadge(count: number): Promise<void> {
  if (inDesktop) await invoke('set_approval_badge', { count: Math.max(0, Math.floor(count)) })
}

/**
 * The terminal dock's shells, owned by the daemon so the window, a Retinue Web tab and (on Linux) a
 * headless host reach one implementation. Six methods and four live frame types; the contract is in
 * `docs/ipc-contract.md`. Nothing here writes a transcript, and a paired phone never gets one.
 */
export type TerminalShell = 'powershell' | 'pwsh' | 'cmd' | 'git-bash' | 'sh' | 'bash' | 'zsh' | 'fish'
export type TerminalStatus = 'running' | 'exited'
/** One terminal as the daemon reports it. `sessionId` is the conversation the tab belongs to. */
export type TerminalOpened = { id: string; sessionId: string; projectPath: string; cwd: string; shell: string; cols: number; rows: number; status: TerminalStatus; pid: number | null; exitCode: number | null; startedAt: string }
/** The list's row: the terminal plus the one word the dock reads. */
export type TerminalInfo = TerminalOpened & { running: boolean }
export type TerminalOutput = { id: string; seq: number; data: string }
export type TerminalExit = { id: string; exitCode: number | null }
/** The tab lagged and must repaint from `terminal.state`. */
export type TerminalGap = { id: string; from: number; to: number }
/** `closed` is the event's own word and is not a `TerminalStatus`. */
export type TerminalChanged = { id: string; status: TerminalStatus | 'closed' }
export type TerminalState = { terminal: TerminalOpened; history: string; seq: number }

const asTerminal = (value: unknown): TerminalOpened => value as TerminalOpened
const asTerminalInfo = (value: unknown): TerminalInfo => { const terminal = asTerminal(value); return { ...terminal, running: terminal.status === 'running' } }

export async function terminalOpen(sessionId: string, options: { cwd?: string | null; shell?: TerminalShell; cols?: number; rows?: number } = {}): Promise<TerminalOpened> {
  if (!inDesktop) throw new Error('Terminals are available only in the desktop app.')
  const reply = await rpc<{ terminal: unknown }>('terminal.open', { sessionId, cwd: options.cwd ?? null, shell: options.shell ?? null, cols: options.cols ?? null, rows: options.rows ?? null })
  return asTerminal(reply.terminal)
}
export async function terminalWrite(id: string, data: string): Promise<void> {
  if (!inDesktop) return
  await rpc('terminal.write', { id, data })
}
export async function terminalResize(id: string, cols: number, rows: number): Promise<void> {
  if (!inDesktop) return
  await rpc('terminal.resize', { id, cols, rows })
}
export async function terminalClose(id: string): Promise<void> {
  if (!inDesktop) return
  await rpc('terminal.close', { id })
}
/** Every terminal, or one conversation's. Live ones first, then exited ones not yet closed. */
export async function terminalList(sessionId?: string | null): Promise<TerminalInfo[]> {
  if (!inDesktop) return []
  const reply = await rpc<{ terminals?: unknown[] }>('terminal.list', sessionId ? { sessionId } : {})
  return (reply.terminals ?? []).map(asTerminalInfo)
}
/** The ring's last output and its sequence, so a reloaded page or a second window repaints. */
export async function terminalState(id: string): Promise<TerminalState> {
  if (!inDesktop) throw new Error('Terminals are available only in the desktop app.')
  const reply = await rpc<{ terminal: unknown; history: string; seq: number }>('terminal.state', { id })
  return { terminal: asTerminal(reply.terminal), history: reply.history, seq: reply.seq }
}

/** The daemon's live terminal frames, routed off the one `daemon-event` stream. */
async function listenForTerminalFrames(handler: (event: DaemonEvent) => void): Promise<UnlistenFn> {
  return listenForDaemonEvents((event) => { if (event.type.startsWith('terminal.')) handler(event) })
}
export async function listenForTerminalOutput(handler: (output: TerminalOutput) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listenForTerminalFrames((event) => { if (event.type === 'terminal.output') handler(event.payload as TerminalOutput) })
}
export async function listenForTerminalExit(handler: (exit: TerminalExit) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listenForTerminalFrames((event) => { if (event.type === 'terminal.exit') handler(event.payload as TerminalExit) })
}
export async function listenForTerminalGap(handler: (gap: TerminalGap) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listenForTerminalFrames((event) => { if (event.type === 'terminal.gap') handler(event.payload as TerminalGap) })
}
export async function listenForTerminalChanged(handler: (change: TerminalChanged) => void): Promise<UnlistenFn> {
  if (!inDesktop) return () => undefined
  return listenForTerminalFrames((event) => { if (event.type === 'terminal.changed') handler(event.payload as TerminalChanged) })
}

/** What the UI may show when the native backdrop is not what was asked for. */
const NO_DESKTOP_BACKDROP: WindowBackdrop = { effect: 'none', active: false, transparencyOff: false, reason: 'Not running in the desktop app.' }

/**
 * Applies or clears the native frosted-glass backdrop of the main window.
 *
 * The blur is the OS compositor's, not CSS, so it is a native request; it
 * resolves to an honest report even when Windows will not draw it, and never
 * throws into the UI.
 */
/** Tells the shell the main window has painted, so it can be shown (8 November
 * 2026: showing it before restoring its size left stray lines from the first
 * frame). The shell also shows it on a timer if this never arrives. */
export async function mainWindowReady(): Promise<void> {
  if (!inDesktop) return
  try { await invoke('main_window_ready') } catch { /* an older shell shows the window itself */ }
}

export async function applyWindowBackdrop(enabled: boolean, dark: boolean): Promise<WindowBackdrop> {
  if (!inDesktop) return NO_DESKTOP_BACKDROP
  try {
    return await invoke<WindowBackdrop>('window_backdrop_apply', { enabled, dark })
  } catch {
    return NO_DESKTOP_BACKDROP
  }
}

/** The backdrop in force now, with the Windows transparency setting read again. */
export async function windowBackdropState(): Promise<WindowBackdrop> {
  if (!inDesktop) return NO_DESKTOP_BACKDROP
  try {
    return await invoke<WindowBackdrop>('window_backdrop_state')
  } catch {
    return NO_DESKTOP_BACKDROP
  }
}

/** What this desktop can actually do, so a screen can stay honest. */
export type PlatformCapabilities = {
  os: string
  /** `win32`, `x11`, `wayland`, or `unknown` for a headless start. */
  sessionType: 'win32' | 'x11' | 'wayland' | 'unknown'
  /** The native frosted backdrop (Windows only). */
  glass: boolean
  alwaysOnTop: boolean
  globalShortcuts: boolean
  /** Absolute window placement (the companion and the dictation bubble use it). */
  positionWindows: boolean
  /** The daemon's own terminal: one shell implementation for the window and a web tab, never the phone. */
  terminal: boolean
}

/** Nothing is claimed when the page is not in the desktop shell. */
const NO_PLATFORM_CAPABILITIES: PlatformCapabilities = {
  os: 'web', sessionType: 'unknown', glass: false, alwaysOnTop: false, globalShortcuts: false, positionWindows: false, terminal: false,
}

/**
 * The platform's real window abilities.
 *
 * Wayland has no absolute window placement and no global key grabs, so a screen
 * that positions the companion or registers a shortcut asks first. Never throws:
 * a shell too old to answer reports nothing available.
 */
export async function platformCapabilities(): Promise<PlatformCapabilities> {
  if (!inDesktop) return NO_PLATFORM_CAPABILITIES
  try {
    // The terminal is the daemon's, so the shell's own report does not name it.
    return { ...(await invoke<PlatformCapabilities>('platform_capabilities')), terminal: true }
  } catch {
    return NO_PLATFORM_CAPABILITIES
  }
}
