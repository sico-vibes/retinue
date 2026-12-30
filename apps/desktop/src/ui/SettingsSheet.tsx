import { SHOW_THINKING_SETTING } from './thinking'
import { IconRegion } from './icons/IconRegion'
import { currentWorkMode } from './workMode'
import { AboutPage } from './AboutPage'
import { EXPERIMENTS, DEFAULT_EXPERIMENTS, type Experiments, type ExperimentName } from './experiments'
import { KeybindingEditor } from './KeybindingEditor'
import { Keys } from './Keys'
import { normalizeBindings, normalizeSendShortcut, mainOppositeKeys, sendAndNextKeys, SEND_AND_NEXT_LABEL, SEND_SHORTCUTS, type SendShortcut, type ShortcutBindings } from './shortcuts'
import type { ApprovalMode } from '../types'
import { lazy, Suspense, useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type FormEvent, type KeyboardEvent } from 'react'
import { Info, Globe, Bot, Cable, Brain, Check, Download, MessageSquare, RefreshCw, ShieldCheck, SlidersHorizontal, X, Palette, Search, Smartphone, BriefcaseBusiness, Sparkles, LockKeyhole, Keyboard, Mic, Wand2, Monitor, MessagesSquare, Plug, MousePointer2, KeyRound, ArchiveRestore, HeartPulse, Activity } from 'lucide-react'
import { emitNative, invokeNative, listenNative } from '../transport/nativeBridge'
import { SettingsSkeleton } from './SettingsSkeleton'
import { usePlatform } from '../transport/platform'
import type { Agent, Runtime, Snapshot } from '../types'
import { effectiveApprovalMode, parseGlobalMode, type PermissionsPolicy } from '../approvalContract'
import { companionMonitorOptions, currentCompanionMonitor, inDesktop, permissionsPolicyGet, previewMode, rpc, setCloseToTray, setCompanionMonitor, setCompanionVisibility } from '../tauri'
import { useDialogAccessibility } from './dialogFocus'
import { Select } from './Select'
import { MemoryPage } from './MemoryPage'
import { ApprovalRulesPage } from './ApprovalRulesPage'
import { HealthPage } from './HealthPage'
import { ManagerPage } from './ManagerPage'
import { managerOf } from './teamSelectors'
import { BackupPage } from './BackupPage'
import { normalizeEngineChoice, setDictationEnginePrefs, type DictationEngineChoice } from './dictation'
import { UpdatesPanel } from './UpdatesPanel'
import { autostartEnabled, setAutostartEnabled } from '../desktopIntegrations'
import { EMPTY_DISCOVERY_STATUS, type DiscoveryStatus } from './runtimeDiscovery'
import { ConfirmDialog } from './ConfirmDialog'
import { ExperimentalTag, RowCopy, RowSelect, RowSwitch, SettingsGroup, SettingsRow } from './SettingsParts'
import { Button, LoadError, toast } from './parts'
import { CodingAgentsPage } from './CodingAgentsPage'
import { HIDDEN_MODELS_SETTING } from './modelVisibility'
import { OutsideWatchSetting } from './OutsideSessions'
import { RemoteSettings } from './RemoteSettings'
import { MachinesPage } from './MachinesPage'
import { SecretsPage } from './SecretsPage'
import { ConnectorsPage } from './ConnectorsPage'
import { ChannelsPage } from './ChannelsPage'
import { WebPage } from './WebPage'
import { ConnectionsPage } from './ConnectionsPage'
import { TelemetryPage } from './TelemetryPage'
import { ComputerPage } from './ComputerPage'
import { DiagnosticsDialog } from './DiagnosticsDialog'
import { AppearancePage } from './AppearancePage'
import { SETTINGS_INDEX, canonicalSettingsPage, matchedParts, searchSettings, type SettingKey, type SettingsIndexEntry } from './settingsIndex'
import { SoundVolumeSlider } from './SoundVolumeSlider'
import { DEFAULT_SOUND_VOLUME } from '../blob/soundVolume'
import { applySoundPrefs, previewSoundVolume, saveSoundsEnabled, saveSoundVolume as persistSoundVolume, soundPrefsFromSettings, subscribeSoundPrefs } from './soundPrefs'
import { focusModeFromSettings, saveFocusMode, subscribeFocusMode } from './companionPrefs'
import { clearCompanionPosition } from './companionPositions'
import { managerTitle, useEntityNoun } from './vocabulary'
import { useThemeStyle } from '../blob/retinue'
import './retinueUi.css'

import { FOLLOW_UP_SETTING } from './sessionSuggestions'
import { ProfileSettings } from './ProfileSettings'
import { hasSettingsHero, SettingsPageBanner } from './pageBanners'
import { useThemePacks } from './themePacks'
import { scrollMotion } from './reducedMotion'
import { STEP_OUTPUT_SETTING, StepOutputSetting, stepOutputDays } from './StepOutputSetting'

/** The two largest settings screens load when their tab opens; their group keeps its height while it does. */
const VaultPage = lazy(() => import('./VaultPage').then((module) => ({ default: module.VaultPage })))
const SkillsPage = lazy(() => import('./SkillsPage').then((module) => ({ default: module.SkillsPage })))
const settingsPageFallback = <SettingsSkeleton />

export type SettingsPageId = 'General' | 'Appearance' | 'Chat' | 'Speech' | 'Keyboard' | 'Companion' | 'Agents' | 'Accounts' | 'Providers' | 'Manager' | 'Approvals' | 'Memory' | 'Skills' | 'Remote' | 'Machines' | 'Connections' | 'Computer' | 'Secrets' | 'Connectors' | 'Vault' | 'Channels' | 'Web' | 'Updates' | 'Backup' | 'Health' | 'Telemetry' | 'About'

type SettingsTab = { label: string; icon: typeof SlidersHorizontal; experimental?: boolean; page: SettingsPageId }

// Every page has its own row, grouped by what the owner is doing there, as Zephium's settings are (owner, 23 November
// 2026: "rearrange and group them in a nice way that makes sense").
const NAV: Array<{ label: string; tabs: SettingsTab[] }> = [
  { label: 'App', tabs: [
    { label: 'General', icon: SlidersHorizontal, page: 'General' },
    { label: 'Appearance', icon: Palette, page: 'Appearance' },
    { label: 'Companion', icon: Sparkles, page: 'Companion' },
    { label: 'Keyboard', icon: Keyboard, page: 'Keyboard' },
    { label: 'Dictation', icon: Mic, page: 'Speech' },
  ] },
  { label: 'Work', tabs: [
    { label: 'Chat', icon: MessageSquare, page: 'Chat' },
    { get label() { return managerTitle(currentWorkMode()) }, icon: BriefcaseBusiness, page: 'Manager' },
    { label: 'Coding agents', icon: Bot, page: 'Agents' },
    { label: 'Memory', icon: Brain, page: 'Memory' },
    { label: 'Skills', icon: Wand2, page: 'Skills' },
  ] },
  { label: 'Connections', tabs: [
    { label: 'Remote access', icon: Smartphone, page: 'Remote' },
    { label: 'Machines', icon: Monitor, page: 'Machines' },
    { label: 'Retinue Web', icon: Globe, page: 'Web' },
    { label: 'Chat apps', icon: MessagesSquare, page: 'Channels' },
    { label: 'Connectors', icon: Cable, page: 'Connectors' },
    { label: 'Retinue MCP', icon: Plug, page: 'Connections' },
    { label: 'Computer use', icon: MousePointer2, page: 'Computer' },
  ] },
  { label: 'Privacy & security', tabs: [
    { label: 'Approvals', icon: ShieldCheck, page: 'Approvals' },
    { label: 'Vault', icon: LockKeyhole, page: 'Vault' },
    { label: 'Secrets', icon: KeyRound, page: 'Secrets' },
    { label: 'Telemetry', icon: Activity, experimental: true, page: 'Telemetry' },
  ] },
  { label: 'System', tabs: [
    { label: 'Updates', icon: RefreshCw, page: 'Updates' },
    { label: 'Backup', icon: ArchiveRestore, page: 'Backup' },
    { label: 'Health check', icon: HeartPulse, page: 'Health' },
    { label: 'About', icon: Info, page: 'About' },
  ] },
]
const TABS = NAV.flatMap((group) => group.tabs)
const tabOf = (page: SettingsPageId) => TABS.find((tab) => tab.page === page) ?? TABS[0]!
/** Pages whose rows show stored settings: with none to show, they say so instead of showing defaults as if they were the owner's. */
const STORED_PAGES: readonly SettingsPageId[] = ['General', 'Chat', 'Companion', 'Keyboard', 'Speech', 'Agents', 'Approvals', 'Memory']

type SpeechModelRow = { id: string; label: string; description: string; language: string; streaming: boolean; recommended: boolean; sizeBytes: number }
const PREVIEW_SPEECH_MODELS: SpeechModelRow[] = [
  { id: 'parakeet-tdt-0.6b-v3-int8', label: 'Parakeet TDT v3', description: 'Highest accuracy for 25 European languages. Punctuation, capitalization, and word-level timestamps.', language: 'multilingual', streaming: false, recommended: true, sizeBytes: 671_000_000 },
  { id: 'parakeet-tdt-0.6b-v2-int8', label: 'Parakeet TDT v2', description: 'English only. Faster than v3 with similar accuracy. Punctuation and capitalization.', language: 'en', streaming: false, recommended: false, sizeBytes: 661_000_000 },
  { id: 'zipformer-streaming-en-20m', label: 'Zipformer Streaming EN', description: 'English only. Lightweight 20M-param model with low-latency real-time partials.', language: 'en', streaming: true, recommended: false, sizeBytes: 128_000_000 },
  { id: 'cactus-whistle-v1', label: 'Whistle', description: 'A very small model for English, German, French, Spanish, Italian, Dutch and Polish: 17 MB plus a 1.5 MB engine. Quick to download and light on memory; it is less accurate than Parakeet and may leave out punctuation.', language: 'multilingual', streaming: false, recommended: false, sizeBytes: 18_490_223 },
]
const EMPTY_RUNTIMES: Runtime[] = []

const HOTKEY_TAKEN = 'Ctrl+Alt+B is used by another app. The companion shortcut is off.'
const NOT_SAVED = 'Could not save. Try again.'

const STALE_DISCARD_SETTING = 'queue.staleDiscard.enabled'
const STALE_HOURS_SETTING = 'queue.staleDiscard.afterHours'
const AUTO_DELETE_SETTING = 'settled.autoDelete.enabled'
const AUTO_DELETE_HOURS_SETTING = 'settled.autoDelete.afterHours'
const STALE_CHOICES = [1, 3, 6, 12, 24, 48, 72, 168, 336, 720]
const AUTO_DELETE_CHOICES = [6, 12, 24, 72, 168, 336, 720, 2160, 4320, 8760]
/** A whole number of hours from a setting, inside the daemon's range, else the default. */
export function hoursSetting(value: unknown, fallback: number, max: number): number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 1 && value <= max ? value : fallback
}
/** "6 hours", "1 day", "2 weeks", "1 month", "1 year". */
export function durationLabel(hours: number): string {
  const unit = (count: number, word: string) => `${count} ${word}${count === 1 ? '' : 's'}`
  if (hours % 8760 === 0) return unit(hours / 8760, 'year')
  if (hours % 720 === 0) return unit(hours / 720, 'month')
  if (hours % 168 === 0) return unit(hours / 168, 'week')
  if (hours % 24 === 0) return unit(hours / 24, 'day')
  return unit(hours, 'hour')
}
/** The usual choices, plus the stored one when an agent or an older window chose another. */
function durationOptions(choices: readonly number[], current: number) {
  const all = choices.includes(current) ? choices : [...choices, current].sort((a, b) => a - b)
  return all.map((hours) => ({ value: String(hours), label: durationLabel(hours) }))
}
export function SettingsSheet({ snapshot, scanStatus = EMPTY_DISCOVERY_STATUS, initialPage, initialGroup = null, initialModelRuntime = null, onSaveModelVisibility, onClose, onRefresh, onError, onOpenAgent, onOpenSession, onRunSetup = () => undefined, focusUpdates = false, usageBarEnabled = true, onUsageBarChange, onSendShortcutChange, onShortcutBindingsChange, claudeWorkflowsEnabled = false, onClaudeWorkflowsChange, usageTipsEnabled = false, onUsageTipsChange, activityDetails = false, onActivityDetailsChange, runtimeLogos = false, onRuntimeLogosChange, experiments = DEFAULT_EXPERIMENTS, onExperimentChange, speechEnabled = true, onSpeechEnabledChange, speechModel = '', onSpeechModelChange }: {
  snapshot: Snapshot | null
  scanStatus?: DiscoveryStatus
  initialPage: SettingsPageId
  /** A group on that page to scroll to and flash. */
  initialGroup?: string | null
  initialModelRuntime?: string | null
  onSaveModelVisibility?: (value: string) => Promise<void>
  onClose: () => void
  onRefresh: () => void | Promise<void>
  onError: (error: string | null) => void
  onOpenAgent: (agentId: string) => void
  /** Opens a conversation (the last run of a schedule) and leaves Settings. */
  onOpenSession?: (sessionId: string) => void
  onRunSetup?: () => void
  focusUpdates?: boolean
  /** The plan-usage bar along the bottom of the main window. */
  usageBarEnabled?: boolean
  onUsageBarChange?: (enabled: boolean) => void
  onSendShortcutChange?: (shortcut: SendShortcut) => void
  onShortcutBindingsChange?: (bindings: ShortcutBindings) => void
  claudeWorkflowsEnabled?: boolean
  onClaudeWorkflowsChange?: (enabled: boolean) => void
  /** Surface accurate provider-reported high quota above the active composer. */
  usageTipsEnabled?: boolean
  onUsageTipsChange?: (enabled: boolean) => void
  /** Each turn's commands, tools and edits, expandable under the reply. */
  activityDetails?: boolean
  onActivityDetailsChange?: (enabled: boolean) => void
  experiments?: Experiments
  onExperimentChange?: (name: ExperimentName, enabled: boolean) => void
  runtimeLogos?: boolean
  onRuntimeLogosChange?: (enabled: boolean) => void
  /** Speech: whether dictation is on at all, and the downloaded model it uses. */
  speechEnabled?: boolean
  onSpeechEnabledChange?: (enabled: boolean) => void
  speechModel?: string
  onSpeechModelChange?: (modelId: string) => void
}) {
  const { active: activeThemePackId } = useThemePacks()
  const { ref: dialogRef, close } = useDialogAccessibility(onClose)
  const platform = usePlatform()
  const style = useThemeStyle()
  const noun = useEntityNoun()
  const nouns = useEntityNoun({ plural: true })
  const Nouns = useEntityNoun({ plural: true, capital: true })
  const firstPage = focusUpdates ? 'Updates' : initialPage
  const [page, setPage] = useState<SettingsPageId>(canonicalSettingsPage(firstPage))
  useEffect(() => { setPage(canonicalSettingsPage(firstPage)) }, [firstPage])
  const [busyMode, setBusyMode] = useState<'steer' | 'queue'>('steer')
  // 14 December 2026: stale queued messages are discarded (on, 24 hours); settled chats can be deleted after a while (off).
  const [staleDiscard, setStaleDiscard] = useState(true)
  const [staleHours, setStaleHours] = useState(24)
  const [autoDelete, setAutoDelete] = useState(false)
  const [autoDeleteHours, setAutoDeleteHours] = useState(168)
  const [stepOutput, setStepOutput] = useState(0)
  // Starts true: the sheet unmounts when it closes, so every open fetched
  // everything again. Starting false painted the real page with default values
  // for a frame, then the skeleton, then the real values — a content, skeleton,
  // content flicker. The three reads below are started together rather than one
  // after another, so one open is one wait.
  const [loading, setLoading] = useState(true)
  const [loadFailed, setLoadFailed] = useState(false)
  const [profiles, setProfiles] = useState<Record<string, unknown>[]>([])
  const [profilesFailed, setProfilesFailed] = useState(false)
  const [policy, setPolicy] = useState<PermissionsPolicy | null>(null)
  const [policyError, setPolicyError] = useState<string | null>(null)
  const [companionVisible, setCompanionVisible] = useState(false)
  const companionVisibilityRevision = useRef(0)
  const [companionOpenAtStartup, setCompanionOpenAtStartup] = useState(false)
  const [closeToTray, setCloseToTrayValue] = useState(true)
  const [monitors, setMonitors] = useState<string[]>([])
  const [companionMonitor, setCompanionMonitorValue] = useState<string | null>(null)
  const [soundsEnabled, setSoundsEnabled] = useState(false)
  const [soundVolume, setSoundVolume] = useState(DEFAULT_SOUND_VOLUME)
  const [focusMode, setFocusMode] = useState(false)
  const savedSoundVolume = useRef(DEFAULT_SOUND_VOLUME)
  const [startPosition, setStartPosition] = useState<'launch' | 'last'>('launch')
  const [companionHotkey, setCompanionHotkey] = useState(true)
  const [notificationsEnabled, setNotificationsEnabled] = useState(true)
  const [retryMaxWaitSecs, setRetryMaxWaitSecs] = useState(21600)
  const [profileAbout, setProfileAbout] = useState('')
  const [diagnosticsOpen, setDiagnosticsOpen] = useState(false)
  const [sharedMemoryWrites, setSharedMemoryWrites] = useState(false)
  const [keepAwake, setKeepAwake] = useState(false)
  // FIX39 item 18: the only concurrency limit — "Bots working at once",
  // default 4, range 1–16. There is no per-bot cap any more.
  const [botsAtOnce, setBotsAtOnce] = useState(4)
  const [speechEngine, setSpeechEngine] = useState<DictationEngineChoice>('local')
  const [cloudConsent, setCloudConsent] = useState(false)
  const [consentFor, setConsentFor] = useState<DictationEngineChoice | null>(null)
  const [steerGate, setSteerGate] = useState(false)
  const [startWithWindows, setStartWithWindows] = useState(false)
  const [autostartLoaded, setAutostartLoaded] = useState(false)
  const [editorExecutable, setEditorExecutable] = useState('')
  const [editorArgs, setEditorArgs] = useState('[]')
  /** What went wrong with one row, said beside that row. */
  const [problems, setProblems] = useState<{ autostart?: string; hotkey?: string; editor?: string; mode?: string; engine?: string; speech?: string }>({})
  const problem = useCallback((change: typeof problems) => setProblems((current) => ({ ...current, ...change })), [])
  const [defaultMode, setDefaultMode] = useState<ApprovalMode>('ask')
  const [confirmFullDefault, setConfirmFullDefault] = useState(false)
  const [readSignIns, setReadSignIns] = useState(false)
  // Wave 3 (17 November 2026): the context blocks before the owner's words, off for one release to compare.
  const [followUpSuggestions, setFollowUpSuggestions] = useState(true)
  const [showThinking, setShowThinking] = useState(false)
  const [contextFirst, setContextFirst] = useState(false)
  const [sendShortcut, setSendShortcut] = useState<SendShortcut>('enter')
  const [bindings, setBindings] = useState<ShortcutBindings>({})
  const [speechModels, setSpeechModels] = useState<SpeechModelRow[] | null>(null)
  const [speechLoadError, setSpeechLoadError] = useState<string | null>(null)
  const speechLoadRequest = useRef(0)
  const [speechReady, setSpeechReady] = useState<Record<string, boolean>>({})
  const [speechProgress, setSpeechProgress] = useState<Record<string, number>>({})
  const [speechBusy, setSpeechBusy] = useState<string | null>(null)

  const load = useCallback(async () => {
    if (!inDesktop) { setLoading(false); return }
    setLoading(true)
    // Started together, awaited in the order the values are applied. Before
    // 2026-11-01 these were three waits in a row (settings + profiles, then the
    // native hotkey probe, then the permission policy), so the skeleton stayed up
    // for the sum of three round trips.
    const policyRead = permissionsPolicyGet()
      .then((next) => ({ next, failure: null as string | null }))
      .catch((reason) => ({ next: null, failure: messageOf(reason) }))
    const hotkeyRead = invokeNative<boolean>('companion_hotkey_registered')
      .then((registered) => ({ registered, failure: null as string | null }))
      .catch((reason) => ({ registered: null, failure: messageOf(reason) }))
    try {
      const [settingsResult, profileResult] = await Promise.all([
        rpc<Record<string, unknown>>('settings.get').catch((reason) => ({ loadError: messageOf(reason) })),
        rpc('runtime.profile.list').catch((reason) => ({ loadError: messageOf(reason) })),
      ])
      const preferences = recordFrom(settingsResult)
      const readFailed = 'loadError' in preferences
      setLoadFailed(readFailed)
      const settings = recordFrom(preferences.settings ?? preferences)
      setBusyMode(settings['composer.busySendMode'] === 'queue' ? 'queue' : 'steer')
      setStaleDiscard(settings[STALE_DISCARD_SETTING] !== false)
      setStaleHours(hoursSetting(settings[STALE_HOURS_SETTING], 24, 720))
      setAutoDelete(settings[AUTO_DELETE_SETTING] === true)
      setStepOutput(stepOutputDays(settings[STEP_OUTPUT_SETTING]))
      setAutoDeleteHours(hoursSetting(settings[AUTO_DELETE_HOURS_SETTING], 168, 8760))
      setSendShortcut(normalizeSendShortcut(settings['composer.sendShortcut']))
      setBindings(normalizeBindings(settings['shortcuts.bindings']))
      setReadSignIns(settings['usage.readCliSignIns'] === true)
      setFollowUpSuggestions(settings[FOLLOW_UP_SETTING] !== false)
      setShowThinking(settings[SHOW_THINKING_SETTING] === true)
      setContextFirst(settings['prompts.contextFirst'] === true)
      setDisabledRuntimes(Array.isArray(settings['runtimes.disabled']) ? (settings['runtimes.disabled'] as unknown[]).filter((item): item is string => typeof item === 'string') : [])
      if (typeof settings['companion.openAtStartup'] === 'boolean') setCompanionOpenAtStartup(settings['companion.openAtStartup'])
      if (typeof settings.closeToTray === 'boolean') setCloseToTrayValue(settings.closeToTray)
      const soundPrefs = soundPrefsFromSettings(settings)
      applySoundPrefs(soundPrefs)
      setSoundsEnabled(soundPrefs.soundsEnabled)
      savedSoundVolume.current = soundPrefs.soundVolume
      setSoundVolume(soundPrefs.soundVolume)
      setFocusMode(focusModeFromSettings(settings))
      if (settings['companion.startPosition'] === 'last') setStartPosition('last')
      if (typeof settings['companion.hotkey'] === 'boolean') setCompanionHotkey(settings['companion.hotkey'])
      if (!readFailed && settings['companion.hotkey'] !== false) {
        const hotkey = await hotkeyRead
        if (hotkey.registered !== null) {
          setCompanionHotkey(hotkey.registered)
          if (!hotkey.registered) {
            await rpc('settings.set', { key: 'companion.hotkey', value: false }).catch(() => undefined)
            problem({ hotkey: HOTKEY_TAKEN })
          }
        }
      }
      setNotificationsEnabled(settings['notifications.enabled'] !== false)
      if (typeof settings['retry.maxWaitSecs'] === 'number') setRetryMaxWaitSecs(settings['retry.maxWaitSecs'])
      if (typeof settings['profile.about'] === 'string') setProfileAbout(settings['profile.about'])
      setSharedMemoryWrites(settings['memory.sharedAgentWrites'] === true)
      setKeepAwake(settings['power.keepAwake'] === true)
      if (typeof settings['concurrency.botsAtOnce'] === 'number') setBotsAtOnce(settings['concurrency.botsAtOnce'])
      const loadedEngine = normalizeEngineChoice(settings['speech.engine'])
      setSpeechEngine(loadedEngine)
      setCloudConsent(settings['speech.cloud.consent'] === true)
      setDictationEnginePrefs({ engine: loadedEngine, consent: settings['speech.cloud.consent'] === true })
      setSteerGate(settings['exec_gate.codex.steer'] === true)
      // Claude Code and OpenCode have no stored row until the owner changes it: absent means on.
      setSteerGates({ claude: settings['exec_gate.claude.steer'] !== false, opencode: settings['exec_gate.opencode.steer'] !== false })
      if (typeof settings.editorExecutable === 'string') setEditorExecutable(settings.editorExecutable)
      if (Array.isArray(settings.editorArgs) && settings.editorArgs.every((argument) => typeof argument === 'string')) setEditorArgs(JSON.stringify(settings.editorArgs))
      if (settings['permissions.default_mode'] === 'ask' || settings['permissions.default_mode'] === 'auto') setDefaultMode(settings['permissions.default_mode'])
      const profilesRead = recordFrom(profileResult)
      setProfilesFailed('loadError' in profilesRead)
      setProfiles('loadError' in profilesRead ? [] : listFrom(profileResult))
      const policy = await policyRead
      if (policy.next) {
        setPolicy(policy.next)
        setDefaultMode(policy.next.defaultMode)
        setPolicyError(null)
      } else {
        setPolicy(null)
        setPolicyError(policy.failure)
      }
    } finally { setLoading(false) }
    void Promise.all([companionMonitorOptions(), currentCompanionMonitor()]).then(([available, current]) => {
      setMonitors(available)
      setCompanionMonitorValue(current)
    }).catch(() => { setMonitors([]); setCompanionMonitorValue(null) })
  }, [problem])

  useEffect(() => { void load() }, [load])

  useEffect(() => subscribeSoundPrefs((prefs) => {
    setSoundsEnabled(prefs.soundsEnabled)
    savedSoundVolume.current = prefs.soundVolume
    setSoundVolume(prefs.soundVolume)
  }), [])

  useEffect(() => subscribeFocusMode(setFocusMode), [])

  useEffect(() => {
    let active = true
    let unlisten: (() => void) | undefined
    if (inDesktop) {
      void listenNative<boolean>('retinue-companion-visible-changed', (payload) => {
        companionVisibilityRevision.current += 1
        setCompanionVisible(payload)
      }).then((stop) => {
        if (!active) { stop(); return }
        unlisten = stop
        const revisionAtRead = companionVisibilityRevision.current
        void invokeNative<boolean>('companion_visible').then((visible) => {
          if (active && companionVisibilityRevision.current === revisionAtRead) setCompanionVisible(visible)
        }).catch(() => undefined)
      })
    }
    return () => { active = false; unlisten?.() }
  }, [])

  useEffect(() => {
    if (!inDesktop) return
    void autostartEnabled().then((enabled) => { setStartWithWindows(enabled); setAutostartLoaded(true) }).catch((reason) => { setAutostartLoaded(true); problem({ autostart: messageOf(reason) }) })
  }, [problem])

  const loadSpeech = useCallback(async () => {
    const request = ++speechLoadRequest.current
    setSpeechModels(null)
    setSpeechLoadError(null)
    if (previewMode) {
      const state = new URLSearchParams(location.search).get('speech-catalog')
      if (state === 'loading') return
      if (state === 'error') {
        setSpeechLoadError('The local speech service did not respond.')
        return
      }
      setSpeechModels(state === 'empty' ? [] : PREVIEW_SPEECH_MODELS)
      setSpeechReady(Object.fromEntries(PREVIEW_SPEECH_MODELS.map((model, index) => [model.id, index === 0 || state === 'ready'])))
      if (state === 'downloading') {
        const modelId = PREVIEW_SPEECH_MODELS[1].id
        setSpeechBusy(modelId)
        setSpeechProgress({ [modelId]: .48 })
      }
      return
    }
    if (!inDesktop) {
      setSpeechModels([])
      return
    }
    try {
      const models = await invokeNative<SpeechModelRow[]>('speech_models')
      const entries = await Promise.all(models.map(async (model) => {
        try { return [model.id, (await invokeNative<{ ready: boolean }>('speech_model_status', { modelId: model.id })).ready] as const }
        catch { return [model.id, false] as const }
      }))
      if (request !== speechLoadRequest.current) return
      setSpeechReady(Object.fromEntries(entries))
      setSpeechModels(models)
    } catch (reason) { if (request === speechLoadRequest.current) setSpeechLoadError(messageOf(reason)) }
  }, [])

  useEffect(() => { if (page === 'Speech') void loadSpeech() }, [page, loadSpeech])

  // 12 December 2026: the page a window shows is a product event, when the
  // owner turned telemetry on. The daemon ignores it while off.
  useEffect(() => {
    if (!inDesktop) return
    const timer = window.setTimeout(() => { void rpc('telemetry.screen', { screen: page.toLowerCase() }).catch(() => undefined) }, 500)
    return () => window.clearTimeout(timer)
  }, [page])

  const downloadModel = async (modelId: string) => {
    setSpeechBusy(modelId)
    problem({ speech: undefined })
    setSpeechProgress((current) => ({ ...current, [modelId]: 0 }))
    let unlisten: (() => void) | undefined
    try {
      unlisten = await listenNative<{ modelId: string; completed: number; total: number }>('retinue-speech-download', (payload) => {
        if (payload.modelId !== modelId) return
        setSpeechProgress((current) => ({ ...current, [modelId]: payload.total ? payload.completed / payload.total : 0 }))
      })
      await invokeNative('speech_model_download', { modelId })
      const firstReady = !Object.values(speechReady).some(Boolean)
      setSpeechReady((current) => ({ ...current, [modelId]: true }))
      // The first model you download becomes the one dictation uses.
      if (firstReady) await put('speech.model', modelId, onSpeechModelChange)
      toast('Speech model ready for dictation', { tone: 'success' })
    } catch (reason) { problem({ speech: messageOf(reason) }) }
    finally {
      unlisten?.()
      setSpeechBusy(null)
      setSpeechProgress((current) => ({ ...current, [modelId]: 0 }))
    }
  }

  useEffect(() => {
    if (!focusUpdates || loading || page !== 'Updates') return
    const frame = requestAnimationFrame(() => {
      dialogRef.current?.querySelector<HTMLElement>('[data-settings-section="updates"]')?.scrollIntoView?.({ block: 'nearest' })
    })
    return () => cancelAnimationFrame(frame)
  }, [focusUpdates, loading, page])

  const loadLaunchers = async () => {
    try { setProfiles(listFrom(await rpc('runtime.profile.list'))); setProfilesFailed(false) } catch { setProfilesFailed(true) }
  }
  // Each row saves for itself (22 December 2026): the control shows the choice at once and takes it back with a line beside
  // it when the save fails, so one slow save never locks the page.
  const put = async <T,>(key: string, value: T, apply?: (value: T) => void) => { await rpc('settings.set', { key, value }); apply?.(value) }
  const [disabledRuntimes, setDisabledRuntimes] = useState<string[]>([])
  const [steerGates, setSteerGates] = useState({ claude: true, opencode: true })
  const applySpeechEngine = async (engine: DictationEngineChoice, consent: boolean) => {
    const before = speechEngine
    setSpeechEngine(engine); problem({ engine: undefined })
    try {
      if (consent !== cloudConsent) {
        await put('speech.cloud.consent', consent)
        await put('speech.cloud.consentAt', consent ? new Date().toISOString() : null)
      }
      await put('speech.engine', engine)
      setCloudConsent(consent)
      setDictationEnginePrefs({ engine, consent })
    } catch { setSpeechEngine(before); problem({ engine: NOT_SAVED }) }
  }
  const chooseSpeechEngine = (engine: DictationEngineChoice) => {
    if (engine === 'local' || cloudConsent) { void applySpeechEngine(engine, cloudConsent); return }
    setConsentFor(engine)
  }
  /** The switch waits for the system's answer: another app may hold the keys. */
  const setHotkey = async (enabled: boolean) => {
    problem({ hotkey: undefined })
    try {
      await invokeNative('set_companion_hotkey', { enabled })
      await put('companion.hotkey', enabled, setCompanionHotkey)
    } catch (reason) {
      const failure = messageOf(reason)
      try { setCompanionHotkey(await invokeNative<boolean>('companion_hotkey_registered')) } catch { setCompanionHotkey(false) }
      problem({ hotkey: enabled && failure.includes('already in use') ? HOTKEY_TAKEN : failure })
    }
  }
  const updateAutostart = async (enabled: boolean) => {
    problem({ autostart: undefined })
    await setAutostartEnabled(enabled)
    const now = await autostartEnabled()
    setStartWithWindows(now)
    return now === enabled
  }
  const setNotifications = (enabled: boolean) => put('notifications.enabled', enabled, (next) => {
    setNotificationsEnabled(next)
    void Promise.resolve(emitNative('retinue-notifications-enabled-changed', next)).catch(() => undefined) // The main window refreshes the saved preference on reconnect.
  })
  const resetCompanionPosition = async () => {
    try {
      const monitor = await currentCompanionMonitor()
      await clearCompanionPosition(monitor)
      if (startPosition !== 'last' && monitor) await setCompanionMonitor(monitor)
      toast('Companion position reset')
    } catch (reason) { toast(messageOf(reason), { tone: 'danger' }) }
  }

  // The slider moves the shown value freely; the daemon setting is written once
  // on release, and the companion (which owns the audio) applies it and plays one cue.
  const saveSoundVolume = async (volume: number) => {
    const previous = savedSoundVolume.current
    setSoundVolume(volume)
    try {
      await persistSoundVolume(volume, true)
      savedSoundVolume.current = volume
    } catch (reason) {
      setSoundVolume(previous)
      onError(messageOf(reason))
    }
  }

  /** The Play sample button: same preview path, without saving the volume again. */
  const playSoundSample = async () => {
    await previewSoundVolume(soundVolume)
  }

  const saveDefaultMode = async (value: string, confirmed = false) => {
    const mode = parseGlobalMode(value)
    if (value !== mode) return
    if (mode === 'bypass' && !confirmed) { setConfirmFullDefault(true); return }
    setConfirmFullDefault(false)
    const before = defaultMode
    setDefaultMode(mode); problem({ mode: undefined })
    try { await rpc('settings.set', { key: 'permissions.default_mode', value: mode, ...(mode === 'bypass' ? { confirm: true } : {}) }) }
    catch (reason) { setDefaultMode(before); problem({ mode: messageOf(reason) }) }
  }

  const [editorBusy, setEditorBusy] = useState(false)
  const saveEditor = async (event: FormEvent) => {
    event.preventDefault()
    let args: unknown
    try { args = JSON.parse(editorArgs) } catch { args = null }
    if (!Array.isArray(args) || !args.every((argument) => typeof argument === 'string')) { problem({ editor: 'Editor arguments must be a JSON array of strings.' }); return }
    setEditorBusy(true); problem({ editor: undefined })
    try {
      await put('editorExecutable', editorExecutable.trim())
      await put('editorArgs', args)
      toast('Editor saved')
    } catch (reason) { problem({ editor: messageOf(reason) }) } finally { setEditorBusy(false) }
  }

  const runtimes = snapshot?.runtimes ?? EMPTY_RUNTIMES
  const agents = (snapshot?.agents ?? []).filter((agent) => !agent.archived)
  const modeFor = (agent: Agent) => policy?.perAgent.find((row) => row.agentId === agent.id)?.effectiveMode ?? effectiveApprovalMode(agent) ?? defaultMode
  const content = useRef<HTMLDivElement>(null)
  /** Where the owner was when a link inside a page took them to another one: coming back lands there again. */
  const left = useRef<{ page: SettingsPageId; top: number } | null>(null)
  const switchPage = (next: SettingsPageId, from: 'nav' | 'link' = 'nav') => {
    const target = canonicalSettingsPage(next)
    if (from === 'link' && content.current) left.current = { page, top: content.current.scrollTop }
    setPage(target)
    // The page is what was asked for, so the keyboard goes there; the title before it names it.
    window.setTimeout(() => content.current?.focus({ preventScroll: true }), 0)
  }
  // Before paint, so a new page is never seen part-way down.
  useLayoutEffect(() => {
    if (!content.current) return
    const back = left.current?.page === page ? left.current.top : 0
    if (left.current?.page === page) left.current = null
    content.current.scrollTop = back
  }, [page])

  const [settingsQuery, setSettingsQuery] = useState('')
  const [activeResult, setActiveResult] = useState(0)
  const resultsId = useId()
  const searchResults = useMemo(() => searchSettings(settingsQuery, platform.companion ? undefined : SETTINGS_INDEX.filter((entry) => entry.page !== 'Companion')), [settingsQuery, platform.companion])
  const openSearchResult = (entry: SettingsIndexEntry) => {
    switchPage(entry.page as SettingsPageId)
    setSettingsQuery(''); setActiveResult(0)
    reveal(entry)
  }
  const onSearchKey = (event: KeyboardEvent<HTMLInputElement>) => {
    if (!settingsQuery) return
    const move = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0
    if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); setSettingsQuery(''); setActiveResult(0) }
    else if (move && searchResults.length) { event.preventDefault(); setActiveResult((activeResult + move + searchResults.length) % searchResults.length) }
    else if (event.key === 'Enter' && searchResults[activeResult]) { event.preventDefault(); openSearchResult(searchResults[activeResult]) }
  }

  const revealTimer = useRef(0)
  useEffect(() => () => window.clearTimeout(revealTimer.current), [])
  const flash = (node: Element) => {
    node.scrollIntoView?.({ block: node.matches('.settings-group') ? 'start' : 'center', behavior: scrollMotion() })
    node.classList.add('settings-flash')
    window.setTimeout(() => node.classList.remove('settings-flash'), 1400)
  }
  const groupNamed = (group: string) => [...(content.current?.querySelectorAll('.settings-group-head h3') ?? [])].find((node) => node.textContent === group)?.closest('.settings-group') ?? null
  /** Go to one row: open what it sits in, wait for a page that is still loading, and settle for its group when it is not showing. */
  const reveal = (entry: Pick<SettingsIndexEntry, 'group' | 'key' | 'within'>, tries = 0) => {
    window.clearTimeout(revealTimer.current)
    revealTimer.current = window.setTimeout(() => {
      const root = content.current
      if (!root) return
      const named = (key: string) => root.querySelector<HTMLElement>(`[data-setting="${key}"]`)
      const row = named(entry.key)
      const holder = entry.within ? named(entry.within) : null
      if (!row) {
        const closed = holder?.querySelector<HTMLElement>('.settings-fold-head[aria-expanded="false"], .runtime-entry-head[aria-expanded="false"]')
        closed?.click()
        if (tries < (closed || !root.querySelector('.settings-group') ? 30 : 3)) { reveal(entry, tries + 1); return }
      }
      const target = row ?? holder ?? groupNamed(entry.group)
      if (!target) return
      flash(target)
      if (row) row.querySelector<HTMLElement>('button:not(:disabled):not(.settings-row-more), input:not(:disabled):not([type="file"]), textarea')?.focus({ preventScroll: true })
    }, tries ? 60 : 80)
  }
  useEffect(() => { if (!initialGroup || loading) return; const timer = window.setTimeout(() => { const group = groupNamed(initialGroup); if (group) flash(group) }, 80); return () => window.clearTimeout(timer) }, [initialGroup, loading])
  useEffect(() => {
    if (!initialModelRuntime || loading || page !== 'Agents') return
    const frame = requestAnimationFrame(() => {
      const section = Array.from(dialogRef.current?.querySelectorAll<HTMLElement>('[data-model-settings]') ?? [])
        .find((item) => item.dataset.modelSettings === initialModelRuntime)
      section?.scrollIntoView?.({ block: 'start' })
      section?.querySelector('h4')?.focus({ preventScroll: true })
    })
    return () => cancelAnimationFrame(frame)
  }, [initialModelRuntime, loading, page])
  const tab = tabOf(page)
  const featureRow = (name: ExperimentName) => {
    const feature = EXPERIMENTS.find((item) => item.name === name)!
    return <SettingsRow key={name} settingKey={`experimental.${name}` as SettingKey} label={feature.label} hint={feature.help()}><RowSwitch checked={experiments[name]} onSave={(next) => put(`experimental.${name}`, next, (on) => onExperimentChange?.(name, on))} /></SettingsRow>
  }
  const unread = loadFailed && STORED_PAGES.includes(page)
  const ready = !loading && !unread
  const problemLine = (text: string | undefined) => text ? <span className="settings-row-problem" role="alert">{text}</span> : undefined

  return <div className="sheet-backdrop settings-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) close() }}>
    <section ref={dialogRef} className={`settings-sheet${!loading && hasSettingsHero(page, !!activeThemePackId) ? ' has-hero' : ''}`} role="dialog" aria-modal="true" aria-label="Settings" tabIndex={-1}>
      <IconRegion value="nav"><header className="settings-page-head">
        <h2 id="settings-title"><tab.icon size={20} className="settings-title-icon" aria-hidden="true" />{tab.label}{tab.experimental && <ExperimentalTag />}</h2>
        <button type="button" className="icon-button" data-dialog-initial-focus aria-label="Close settings" onClick={close}><X size={17} aria-hidden="true" /></button>
      </header>
      <nav className="settings-nav" aria-label="Settings pages">
        <div className="settings-nav-title" aria-hidden="true">Settings</div>
        <label className="settings-search"><Search size={14} aria-hidden="true" /><input type="search" role="combobox" aria-expanded={!!settingsQuery.trim()} aria-autocomplete="list" aria-controls={resultsId} aria-activedescendant={settingsQuery.trim() && searchResults[activeResult] ? `${resultsId}-${activeResult}` : undefined} aria-label="Search settings" placeholder="Search settings" value={settingsQuery} onChange={(event) => { setSettingsQuery(event.target.value); setActiveResult(0) }} onKeyDown={onSearchKey} /></label>
        {settingsQuery.trim() ? <>
          <div className="settings-search-results" id={resultsId} role="listbox" aria-label="Settings search results">
            {searchResults.map((entry, index) => <button type="button" role="option" id={`${resultsId}-${index}`} tabIndex={-1} aria-selected={index === activeResult} key={entry.key} onMouseMove={() => setActiveResult(index)} onClick={() => openSearchResult(entry)}><span>{matchedParts(entry.label, settingsQuery).map((part, at) => part.hit ? <b key={at}>{part.text}</b> : part.text)}</span><small>{tabOf(canonicalSettingsPage(entry.page) as SettingsPageId).label} · {entry.group}</small></button>)}
          </div>
          {!searchResults.length && <div className="settings-search-empty" role="status"><p>No setting called “{settingsQuery.trim()}”.</p><Button size="s" onClick={() => setSettingsQuery('')}>Clear search</Button></div>}
        </> : NAV.map((group) => <div className="settings-nav-group" key={group.label}>
          <span className="settings-nav-label">{group.label}</span>
          {group.tabs.filter((item) => platform.companion || item.page !== 'Companion').map((item) => <button type="button" className={tab === item ? 'selected' : ''} key={item.page} aria-current={tab === item ? 'page' : undefined} onClick={() => switchPage(item.page)}><item.icon size={15} aria-hidden="true" />{item.label}{item.experimental && <ExperimentalTag />}</button>)}
        </div>)}
      </nav></IconRegion>
        <div ref={content} className="settings-content" data-settings-page={page} role="region" aria-labelledby="settings-title" tabIndex={-1} onScroll={(event) => event.currentTarget.closest('.settings-sheet')?.toggleAttribute('data-scrolled', event.currentTarget.scrollTop > 2)}>
          {loading && <SettingsSkeleton />}
          {!loading && <SettingsPageBanner page={page} themeActive={!!activeThemePackId} />}

          {!loading && unread && <LoadError title="Your settings did not load" detail="Nothing has changed. Retinue could not read them just now." onRetry={() => void load()} />}

          {ready && page === 'General' && <>
            <ProfileSettings />
            {(platform.autostart || platform.tray) && <SettingsGroup title="Startup">
              {platform.autostart && <SettingsRow settingKey="window.startAtLogin" detail={problemLine(problems.autostart)}><RowSwitch checked={startWithWindows} disabled={!autostartLoaded} onSave={updateAutostart} /></SettingsRow>}
              {platform.tray && <SettingsRow settingKey="closeToTray" hint="Closing the window keeps Retinue running in the tray."><RowSwitch checked={closeToTray} onSave={async (next) => { await setCloseToTray(next); setCloseToTrayValue(next) }} /></SettingsRow>}
            </SettingsGroup>}
            <SettingsGroup title="Notifications">
              <SettingsRow settingKey="notifications.enabled" label={`Notify when an ${noun} finishes or needs approval`}><RowSwitch checked={notificationsEnabled} onSave={setNotifications} /></SettingsRow>
              {featureRow('approvalBadge')}
            </SettingsGroup>
            <SettingsGroup title="Work">
              <SettingsRow settingKey="concurrency.botsAtOnce" label={`${Nouns} working at once`} hint={`Across every ${noun}. Extra work waits its turn and says so.`}><RowSelect ariaLabel={`${nouns} working at once`} value={String(botsAtOnce)} onSave={(value) => put('concurrency.botsAtOnce', Number(value), setBotsAtOnce)} options={Array.from({ length: 16 }, (_, index) => ({ value: String(index + 1), label: String(index + 1) }))} /></SettingsRow>
              <SettingsRow settingKey="power.keepAwake" label={`Keep this computer awake while ${nouns} work`} hint={`Stops ${platform.os === 'windows' ? 'Windows' : 'the computer'} sleeping on its own. Closing the lid or choosing Sleep still works.`}><RowSwitch checked={keepAwake} onSave={(next) => put('power.keepAwake', next, setKeepAwake)} /></SettingsRow>
              {featureRow('resumeAfterUsageLimits')}
              {featureRow('autoRetry')}
              {experiments.autoRetry && <SettingsRow settingKey="retry.maxWaitSecs" hint="Stop retrying a temporary failure when its delay would be longer than this."><RowSelect value={String(retryMaxWaitSecs)} onSave={(value) => put('retry.maxWaitSecs', Number(value), setRetryMaxWaitSecs)} options={[{ value: '0', label: 'Do not wait' }, { value: '3600', label: '1 hour' }, { value: '21600', label: '6 hours' }, { value: '86400', label: '24 hours' }]} /></SettingsRow>}
            </SettingsGroup>
            <SettingsGroup title="Usage">
              <SettingsRow settingKey="experimental.usageBar" hint="Your coding agents' plan limits at the foot of the sidebar."><RowSwitch checked={usageBarEnabled} onSave={(next) => put('experimental.usageBar', next, onUsageBarChange)} /></SettingsRow>
              <SettingsRow settingKey="experimental.usageTips" hint="A notice when a coding agent reports 75%, 90% or 100% of a limit."><RowSwitch checked={usageTipsEnabled} onSave={(next) => put('experimental.usageTips', next, onUsageTipsChange)} /></SettingsRow>
              <SettingsRow settingKey="usage.readCliSignIns" hint="Reads the agents' saved sign-ins to show their limits. They're never stored, logged or copied. Applies to Claude Code and OpenCode, and runs Grok Build's and Antigravity's own usage commands. Codex reports its own, so it needs none."><RowSwitch checked={readSignIns} onSave={(next) => put('usage.readCliSignIns', next, setReadSignIns)} /></SettingsRow>
            </SettingsGroup>
            {platform.editor && <SettingsGroup title="Editor">
              <form className="settings-form" onSubmit={(event) => void saveEditor(event)}>
                <label className="settings-field" data-setting="editorExecutable"><span>Editor executable</span><input className="text-input" aria-label="Editor executable" value={editorExecutable} onChange={(event) => setEditorExecutable(event.target.value)} placeholder="Notepad is used when this is empty" /></label>
                <label className="settings-field" data-setting="editorArgs"><span>Arguments <small>JSON array, {'{file}'} and {'{project}'} are replaced</small></span><input className="text-input mono" aria-label="Editor arguments" value={editorArgs} onChange={(event) => setEditorArgs(event.target.value)} spellCheck={false} /></label>
                {problemLine(problems.editor)}
                <div className="settings-form-actions"><Button type="submit" busy={editorBusy}>Save editor</Button></div>
              </form>
            </SettingsGroup>}
          </>}

          {ready && page === 'Chat' && <>
            <SettingsGroup title="Sending">
              <SettingsRow settingKey="composer.sendShortcut" hint={`${mainOppositeKeys(sendShortcut)} switches between steering and queueing for one message.`}><RowSelect value={sendShortcut} onSave={(value) => put('composer.sendShortcut', normalizeSendShortcut(value), (next) => { setSendShortcut(next); onSendShortcutChange?.(next) })} options={SEND_SHORTCUTS.map((item) => ({ value: item.value, label: item.label }))} /></SettingsRow>
              <SettingsRow settingKey="composer.busySendMode" label={`When you send while an ${noun} is working`} hint="Steer reaches the running turn where the coding agent allows it. Queue waits for it to end."><RowSelect value={busyMode} onSave={(value) => put('composer.busySendMode', value === 'queue' ? 'queue' as const : 'steer' as const, setBusyMode)} options={[{ value: 'steer', label: 'Steer' }, { value: 'queue', label: 'Queue' }]} /></SettingsRow>
              <SettingsRow settingKey={STALE_DISCARD_SETTING} hint={'A message still waiting after this long is removed, and the conversation says so. Messages you scheduled with "Send later" are never discarded.'}><RowSwitch checked={staleDiscard} onSave={(next) => put(STALE_DISCARD_SETTING, next, setStaleDiscard)} /></SettingsRow>
              {staleDiscard && <SettingsRow settingKey={STALE_HOURS_SETTING}><RowSelect ariaLabel="Discard queued messages after" value={String(staleHours)} onSave={(value) => put(STALE_HOURS_SETTING, Number(value), setStaleHours)} options={durationOptions(STALE_CHOICES, staleHours)} /></SettingsRow>}
            </SettingsGroup>
            <SettingsGroup title="Steering">
              <SettingsRow settingKey="exec_gate.codex.steer" hint="If the turn has ended, your message queues instead."><RowSwitch checked={steerGate} onSave={(next) => put('exec_gate.codex.steer', next, setSteerGate)} /></SettingsRow>
              <SettingsRow settingKey="exec_gate.claude.steer" hint="Claude reads the message at its next step."><RowSwitch checked={steerGates.claude} onSave={(next) => put('exec_gate.claude.steer', next, (claude) => setSteerGates((current) => ({ ...current, claude })))} /></SettingsRow>
              <SettingsRow settingKey="exec_gate.opencode.steer" hint="Needs OpenCode 2.2.7 or later. Older versions queue the message."><RowSwitch checked={steerGates.opencode} onSave={(next) => put('exec_gate.opencode.steer', next, (opencode) => setSteerGates((current) => ({ ...current, opencode })))} /></SettingsRow>
            </SettingsGroup>
            <SettingsGroup title="Conversations">
              <SettingsRow settingKey={FOLLOW_UP_SETTING} hint="Suggests a next message after a reply."><RowSwitch checked={followUpSuggestions} onSave={(next) => put(FOLLOW_UP_SETTING, next, setFollowUpSuggestions)} /></SettingsRow>
              <SettingsRow settingKey={SHOW_THINKING_SETTING} hint="One quiet line under the work while a reply is written. It stays on this computer; paired devices never get it."><RowSwitch checked={showThinking} onSave={(next) => put(SHOW_THINKING_SETTING, next, setShowThinking)} /></SettingsRow>
              <SettingsRow settingKey="experimental.activityDetails" hint="What the coding agent did during a reply, as one line you can open."><RowSwitch checked={activityDetails} onSave={(next) => put('experimental.activityDetails', next, onActivityDetailsChange)} /></SettingsRow>
              {featureRow('messageActions')}
              {featureRow('changeReview')}
              {featureRow('autoTitles')}
              {featureRow('search')}
              {featureRow('undo')}
            </SettingsGroup>
            <SettingsGroup title="Settled chats">
              <SettingsRow settingKey={AUTO_DELETE_SETTING} hint="Deletes a chat for good once it has been settled this long. Its messages, its notes and its place in the list go. Working chats, chats waiting for you and your chat apps' conversation are never deleted. Off by default."><RowSwitch checked={autoDelete} onSave={(next) => put(AUTO_DELETE_SETTING, next, setAutoDelete)} /></SettingsRow>
              {autoDelete && <SettingsRow settingKey={AUTO_DELETE_HOURS_SETTING}><RowSelect ariaLabel="Delete settled chats after" value={String(autoDeleteHours)} onSave={(value) => put(AUTO_DELETE_HOURS_SETTING, Number(value), setAutoDeleteHours)} options={durationOptions(AUTO_DELETE_CHOICES, autoDeleteHours)} /></SettingsRow>}
            </SettingsGroup>
            <SettingsGroup title="Storage">
              <StepOutputSetting days={stepOutput} onSave={(days) => put(STEP_OUTPUT_SETTING, days, setStepOutput)} />
            </SettingsGroup>
            <SettingsGroup title={`What an ${noun} reads first`}>
              {featureRow('sessionAwareness')}
              <SettingsRow settingKey="prompts.contextFirst" hint={`Puts the conversation's context and the ${noun}'s notes before your message, so your words come last. Off uses the order Retinue has always used. It's off by default for one release while the two orders are compared.`}><RowSwitch checked={contextFirst} onSave={(next) => put('prompts.contextFirst', next, setContextFirst)} /></SettingsRow>
            </SettingsGroup>
          </>}

          {ready && page === 'Companion' && platform.companion && <>
            <SettingsGroup title="Window">
              <SettingsRow settingKey="companion.visible"><RowSwitch checked={companionVisible} onSave={async (next) => { await setCompanionVisibility(next); setCompanionVisible(next) }} /></SettingsRow>
              <SettingsRow settingKey="companion.openAtStartup"><RowSwitch checked={companionOpenAtStartup} onSave={(next) => put('companion.openAtStartup', next, setCompanionOpenAtStartup)} /></SettingsRow>
              <SettingsRow settingKey="companion.hotkey" detail={problemLine(problems.hotkey)}><RowSwitch checked={companionHotkey} onSave={() => undefined} ask={(next) => { void setHotkey(next); return true }} /></SettingsRow>
            </SettingsGroup>
            <SettingsGroup title="Position">
              <SettingsRow settingKey="companion.monitor"><RowSelect ariaLabel="Companion monitor" value={companionMonitor ?? ''} disabled={monitors.length === 0} placeholder="No displays reported" onSave={async (value) => { await setCompanionMonitor(value); setCompanionMonitorValue(value) }} options={monitors.map((monitor) => ({ value: monitor, label: monitorLabel(monitor) }))} /></SettingsRow>
              <SettingsRow settingKey="companion.startPosition"><RowSelect ariaLabel="Companion start position" value={startPosition} onSave={(value) => put('companion.startPosition', value === 'last' ? 'last' as const : 'launch' as const, setStartPosition)} options={[{ value: 'launch', label: 'Centre, near the bottom' }, { value: 'last', label: 'Where I left it' }]} /></SettingsRow>
              <SettingsRow settingKey="companion.resetPosition"><Button size="s" onClick={() => void resetCompanionPosition()}>Reset</Button></SettingsRow>
            </SettingsGroup>
            <SettingsGroup title="Attention">
              <SettingsRow settingKey="companion.soundsEnabled" hint={`Short cues when an ${noun} finishes, fails or needs approval.`}><RowSwitch label="Companion sounds" checked={soundsEnabled} onSave={async (next) => { try { await saveSoundsEnabled(next); setSoundsEnabled(next) } catch (reason) { onError(messageOf(reason)); throw reason } }} /></SettingsRow>
              {soundsEnabled && <SettingsRow settingKey="companion.soundVolume">
                <SoundVolumeSlider value={soundVolume} onChange={setSoundVolume} onCommit={(volume) => void saveSoundVolume(volume)} onPlaySample={() => void playSoundSample()} label="Companion sound volume" />
              </SettingsRow>}
              <SettingsRow settingKey="companion.focusMode" hint="No completion peeks or cues. Approvals and questions still show."><RowSwitch checked={focusMode} onSave={async (next) => { try { await saveFocusMode(next); setFocusMode(next) } catch (reason) { onError(messageOf(reason)); throw reason } }} /></SettingsRow>
              <OutsideWatchSetting connected={inDesktop && !!snapshot} />
            </SettingsGroup>
          </>}

          {!loading && page === 'Appearance' && <AppearancePage>
            {style !== 'haze' && <SettingsGroup title="Employee list">
              <SettingsRow settingKey="experimental.runtimeLogos" hint={`The logo of the coding agent each ${noun} runs on, beside its name.`}><RowSwitch checked={runtimeLogos} onSave={(next) => put('experimental.runtimeLogos', next, onRuntimeLogosChange)} /></SettingsRow>
              {featureRow('sidebarModel')}
            </SettingsGroup>}
          </AppearancePage>}

          {ready && page === 'Keyboard' && <>
            <SettingsGroup title="Composer"><SettingsRow settingKey="shortcuts.sendAndNext" label={SEND_AND_NEXT_LABEL}><Keys keys={sendAndNextKeys(sendShortcut).split(' / ')[0]!} /></SettingsRow></SettingsGroup>
            <KeybindingEditor first={featureRow('shortcuts')} bindings={bindings} onSave={async (next) => {
              try { await put('shortcuts.bindings', next, (saved) => { setBindings(saved); onShortcutBindingsChange?.(saved) }); return null } catch { return 'That shortcut could not be saved. Try again.' }
            }} />
          </>}
          {!loading && page === 'Remote' && <RemoteSettings onOpenPower={() => switchPage('General', 'link')} />}
          {!loading && page === 'Machines' && <MachinesPage />}
          {!loading && page === 'Secrets' && <SecretsPage />}
          {!loading && page === 'Connectors' && <ConnectorsPage />}
          {!loading && page === 'Vault' && <Suspense fallback={settingsPageFallback}><VaultPage /></Suspense>}
          {!loading && page === 'Channels' && <ChannelsPage />}
          {!loading && page === 'Web' && <WebPage />}
          {!loading && page === 'Connections' && <ConnectionsPage connected={inDesktop && !!snapshot} />}
          {!loading && page === 'Telemetry' && <TelemetryPage connected={inDesktop && !!snapshot} />}
          {!loading && page === 'Computer' && <ComputerPage connected={inDesktop && !!snapshot} />}

          {ready && page === 'Agents' && <CodingAgentsPage runtimes={runtimes} agents={agents} scanStatus={scanStatus} modeFor={modeFor} onRefresh={onRefresh} onOpenAgent={onOpenAgent}
            disabled={disabledRuntimes} onDisabledChange={(next) => put('runtimes.disabled', next, setDisabledRuntimes)}
            onSaveModels={(value) => onSaveModelVisibility ? onSaveModelVisibility(value) : put(HIDDEN_MODELS_SETTING, value)}
            openRuntime={initialModelRuntime} openAll={initialPage === 'Accounts' || initialPage === 'Providers'}
            workflows={claudeWorkflowsEnabled} onWorkflowsChange={(next) => put('claude.enableWorkflows', next, onClaudeWorkflowsChange)}
            launchers={profiles} launchersFailed={profilesFailed} onLaunchersChanged={loadLaunchers} />}

          {!loading && page === 'Manager' && <ManagerPage manager={managerOf(snapshot?.agents ?? [])} connected={!!snapshot} onOpenManager={onOpenAgent} agents={snapshot?.agents ?? []} onOpenSession={onOpenSession} />}

          {ready && page === 'Approvals' && <>
            <SettingsGroup title="Defaults">
              <SettingsRow settingKey="permissions.default_mode" hint={`For ${nouns} without their own setting. Scheduled work never has Full access.`} detail={problemLine(problems.mode)}>
                {policyError
                  ? <span className="settings-unavailable"><span className="settings-value">Unavailable</span><Select ariaLabel="Default approval mode" variant="muted" value="ask" disabled onChange={() => undefined} options={[{ value: 'ask', label: 'Ask' }]} /></span>
                  : <Select ariaLabel="Default approval mode" variant="muted" value={defaultMode} onChange={(value) => void saveDefaultMode(value)} options={[{ value: 'ask', label: 'Ask' }, { value: 'accept_edits', label: 'Auto-accept edits' }, { value: 'auto', label: 'Auto-approve' }, { value: 'bypass', label: 'Full access' }]} />}
              </SettingsRow>
              {featureRow('botLock')}
            </SettingsGroup>
            <ApprovalRulesPage agents={snapshot?.agents ?? []} projects={snapshot?.projects ?? []} />
          </>}
          {!loading && page === 'About' && <AboutPage canUpdate={platform.updater} onOpenPage={(next) => switchPage(next, 'link')} />}
          {!loading && page === 'Health' && <>
            <HealthPage />
            <SettingsGroup title="Support">
              <SettingsRow settingKey="health.setup"><Button size="s" onClick={onRunSetup}>Run setup</Button></SettingsRow>
              <SettingsRow settingKey="health.diagnostics" hint="A zip of recent logs, versions and settings, with message text and secrets removed. Nothing is uploaded."><Button size="s" onClick={() => setDiagnosticsOpen(true)}>Export…</Button></SettingsRow>
            </SettingsGroup>
          </>}
          {ready && page === 'Memory' && <MemoryPage
            agents={snapshot?.agents ?? []}
            projects={snapshot?.projects ?? []}
            enabled={experiments.memory}
            sharedWrites={sharedMemoryWrites}
            onSharedWritesChange={async (next) => { await rpc('settings.set', { key: 'memory.sharedAgentWrites', value: next }); setSharedMemoryWrites(next) }}
            about={profileAbout}
            connected={inDesktop}
            onEnabledChange={async (next) => { await rpc('settings.set', { key: 'experimental.memory', value: next }); onExperimentChange?.('memory', next) }}
            onAboutSave={async (text) => { await rpc('settings.set', { key: 'profile.about', value: text }); setProfileAbout(text) }} />}

          {ready && page === 'Speech' && <>
            <SettingsGroup title="Microphone">
              <SettingsRow settingKey="speech.enabled" hint="The microphone in the message box and the companion, and Ctrl+E."><RowSwitch checked={speechEnabled} onSave={(next) => put('speech.enabled', next, onSpeechEnabledChange)} /></SettingsRow>
              <SettingsRow settingKey="speech.shortcut" hint={speechEnabled ? 'Starts or stops dictation from any window.' : 'Free for other apps while dictation is off.'}><Keys keys="Ctrl+E" /></SettingsRow>
              <SettingsRow settingKey="speech.engine" hint={speechEngine === 'local' ? 'Speech becomes text on this computer.' : 'Recordings go to OpenAI, with the on-device model as the fallback.'} detail={problemLine(problems.engine)}>
                <Select ariaLabel="Transcription engine" variant="muted" value={speechEngine === 'local' ? 'local' : 'automatic'} onChange={(value) => chooseSpeechEngine(normalizeEngineChoice(value))} options={[
                  { value: 'local', label: 'On device' },
                  { value: 'automatic', label: 'Cloud' },
                ]} />
              </SettingsRow>
            </SettingsGroup>
            <SettingsGroup title="Speech model">
              {speechLoadError !== null || speechModels?.length === 0 ? <div className="speech-catalog-status">
                <p role={speechLoadError !== null ? 'alert' : 'status'}>{speechLoadError !== null ? `Couldn't load speech models. ${speechLoadError}` : 'No speech models found.'}</p>
                <button type="button" className="secondary-button small" onClick={() => void loadSpeech()}>Check again</button>
              </div> : speechModels === null ? <p className="speech-catalog-status" role="status">Checking for speech models…</p> :
              <div className="speech-models" role="radiogroup" aria-label="Speech model for dictation" data-setting="speech.model">
              {speechModels.map((model) => {
                const ready = speechReady[model.id] === true
                const busy = speechBusy === model.id
                const percent = Math.round((speechProgress[model.id] ?? 0) * 100)
                const inUse = ready && (speechModel ? speechModel === model.id : model.recommended)
                return <div className={`settings-row speech-model-row ${inUse ? 'in-use' : ''}`} key={model.id}>
                  <RowCopy label={<>{model.label}{model.recommended && <span className="speech-model-tag">Recommended</span>}</>} hint={model.description} detail={formatBytes(model.sizeBytes)} />
                  <span className="settings-row-control">
                    {busy
                      ? <span className="speech-model-progress" role="progressbar" aria-label={`Downloading ${model.label}`} aria-valuenow={percent} aria-valuemin={0} aria-valuemax={100}><i style={{ width: `${percent}%` }} /><b>{percent}%</b></span>
                      : ready
                        ? <button type="button" role="radio" aria-checked={inUse} className={`speech-model-use ${inUse ? 'on' : ''}`} disabled={inUse} onClick={() => { problem({ speech: undefined }); void put('speech.model', model.id, onSpeechModelChange).catch(() => problem({ speech: NOT_SAVED })) }}>{inUse ? <><Check size={13} aria-hidden="true" />In use</> : 'Use'}</button>
                        : <button type="button" className="secondary-button small" onClick={() => void downloadModel(model.id)} disabled={speechBusy !== null}><Download size={13} />Download</button>}
                  </span>
                </div>
              })}
              </div>}
              {problemLine(problems.speech)}
            </SettingsGroup>
          </>}

          {consentFor && <ConfirmDialog title="Use cloud dictation?" body="Each recording is sent to OpenAI's ChatGPT transcription service using your signed-in Codex account, which Retinue reads from Codex's own file on this computer. Recordings, text and the sign-in are not stored or logged by Retinue. If the cloud is unavailable, dictation uses the on-device model when it is installed. Choose On device in Settings to stop." confirmLabel="Allow cloud" cancelLabel="Keep on device" onCancel={() => setConsentFor(null)} onConfirm={async () => { const engine = consentFor; setConsentFor(null); await applySpeechEngine(engine, true) }} />}
          {!loading && page === 'Skills' && <Suspense fallback={settingsPageFallback}><SkillsPage connected={inDesktop} /></Suspense>}

          {!loading && page === 'Backup' && <BackupPage connected={inDesktop} />}

          {!loading && page === 'Updates' && <>
            {platform.updater && <UpdatesPanel sessions={snapshot?.sessions ?? []} permissions={snapshot?.permissions ?? []} />}
          </>}

        </div>
      </section>
      {diagnosticsOpen && <DiagnosticsDialog onClose={() => setDiagnosticsOpen(false)} />}
      {confirmFullDefault && <ConfirmDialog title="Make Full access the default?" body={`Every ${noun} without its own setting will run commands and change files without asking you, in every project. Scheduled work still asks before deleting or publishing. You can still set any ${noun} to ask.`} confirmLabel="Make it the default" cancelLabel="Keep the current default" tone="danger" onConfirm={() => void saveDefaultMode('bypass', true)} onCancel={() => setConfirmFullDefault(false)} />}
    </div>
}

function monitorLabel(monitor: string) {
  const match = /DISPLAY(\d+)$/i.exec(monitor)
  return match ? `Display ${match[1]}` : monitor
}

function formatBytes(bytes: number) {
  return bytes < 1024 ? `${bytes} B` : bytes < 1024 * 1024 ? `${(bytes / 1024).toFixed(1)} KB` : `${(bytes / (1024 * 1024)).toFixed(0)} MB`
}

function messageOf(reason: unknown) {
  if (reason instanceof Error) return reason.message
  return typeof reason === 'string' ? reason : "Retinue's background service did not answer."
}

function recordFrom(value: unknown): Record<string, unknown> {
  return value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : {}
}

function listFrom(value: unknown): Record<string, unknown>[] {
  if (Array.isArray(value)) return value.filter((item): item is Record<string, unknown> => !!item && typeof item === 'object')
  const record = recordFrom(value)
  const list = Object.values(record).find((item) => Array.isArray(item))
  return Array.isArray(list) ? list.filter((item): item is Record<string, unknown> => !!item && typeof item === 'object') : []
}
