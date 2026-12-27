// The floating companion window: one employee's chat, activity and quick settings. Rendered by App when the window is the companion (moved out of App.tsx, audit F8, 29 November 2026).
import { systemName } from './platformCopy'
import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Activity, ArrowUp, ArrowUpRight, ChevronDown, ChevronLeft, ChevronUp, GitCompare, LoaderCircle, MessageCircle, Maximize2, Minimize2, Paperclip, Plus, Settings2, ShieldAlert, Sparkles, Square, Volume2, VolumeX, X } from 'lucide-react'
import { agentLook } from '../blob/look'
import { BlobCanvas } from '../blob/BlobCanvas'
import { useThemeStyle } from '../blob/retinue'
import { playCompanionCue, setCompanionSoundsEnabled, setCompanionSoundVolume, unlockCompanionAudioFromGesture } from '../blob/soundCues'
import { playDictationCue } from './dictationSound'
import { CompanionFsm, type CompanionMode } from '../blob/companionFsm'
import { buildConversationItems, withoutStaleContextNotices } from './conversation'
import { SESSION_PAGE_LIMIT } from './sessionPaging'
import { compactMoodLabel, deriveCompanionStatus } from './companionStatus'
import { ApprovalCard, type PermissionReplyOptions } from './ApprovalCard'
import { SuggestionTextarea } from './SuggestionTextarea'
import { type FollowUpSuggestion } from './sessionSuggestions'
import { labelize, type Agent, type PermissionRequest, type Project, type Runtime, type Session } from '../types'
import { agentColorHex } from './agentColor'
import { OutsideSessionPills, useOutsideSessions } from './OutsideSessions'
import { QuestionCard, SideConversationHeader } from './TeamMessages'
import { CompanionConversationPicker } from './CompanionConversationPicker'
import { ProposalCard } from './ProposalCard'
import { isDraftSession, managerOf } from './teamSelectors'
import { CompanionChatItem, CompanionTeamActivity, CompanionTeammatesSetting, blobState } from './CompanionTeam'
import { shortTime } from './rosterSelectors'
import { NeedsYouBadge, PermissionQueueBar, nextWaitingAgent, waitingAgentsOf } from './CompanionAttention'
import { CompanionActivitySummary, CompanionRemoteRow, useWorkingSince, CompanionSettingCopy } from './CompanionPanels'
import { detectFinished, nextPeek, peekText, PEEK_VISIBLE_MS, type Peek, type PeekSessionState } from './companionPeek'
import { applyFocusMode, focusModeFromSettings, FOCUS_MODE_CHANGED_EVENT, saveFocusMode, subscribeFocusMode, DEFAULT_FOCUS_MODE } from './companionPrefs'
import { advanceDropZone, dropChips, dropZoneActive, DROP_LEAVE_GRACE_MS, type DropPhase } from './companionDrop'
import { clearCompanionPosition } from './companionPositions'
import { earlierWindow, followsBottom } from './chatScroll'
import { SoundVolumeSlider } from './SoundVolumeSlider'
import { DEFAULT_SOUND_VOLUME, normalizeSoundVolume } from '../blob/soundVolume'
import { applySoundPrefs, saveSoundsEnabled, saveSoundVolume, soundPrefsFromSettings, subscribeSoundPrefs, SOUNDS_CHANGED_EVENT, SOUND_VOLUME_CHANGED_EVENT } from './soundPrefs'
import { ActivitySteps } from './ActivityDetails'
import { busyDelivery, type BusySendMode } from './busySend'
import { useCachedRpc } from './catalogCache'
import { openChangesInMainWindow } from './changesChannel'
import { CompanionMachineBots } from './MachineConversation'
import { MachineBadge } from './MachineBots'
import { CompanionFleetChip, SubbotCount } from './SubbotViews'
import { repositoryRefreshKey, useSessionRepository } from './sessionRepository'
import { isSideSession, mainSessionFor, presenceSessionFor, projectOfSession } from './teamSelectors'
import { effectiveApprovalMode } from '../approvalContract'
import { activeAgents, runtimeUsable } from './rosterSelectors'
import { ApprovalPill } from './approvalUi'
import { DictationButton } from './DictationButton'
import { DictationIsland, type IslandPhase } from './DictationIsland'
import { DEFAULT_SPEECH_MODEL_ID } from './dictation'
import { type SettingsPageId } from './SettingsSheet'
import { useClock } from './useClock'
import { currentWindow, currentWebviewWindow, isNative, listenNative } from '../transport/nativeBridge'
import { usePlatform } from '../transport/platform'
import { stampCompanionDragRegions } from './companionDrag'
import { CompanionResizeHandles } from './CompanionResize'
import { composerEnterAction, oppositeKeys, type SendShortcut } from './shortcuts'
import { CompanionFanoutSummary } from './FanoutCompare'
import { StashMenu } from './PromptStash'
import { AnnotationTray, MAX_ANNOTATIONS, ReplyAnnotator, type ReplyAnnotation } from './ReplyAnnotations'
import { limitResetTime, limitWaitingUntil } from './usageLimitSend'
import { ConnectionBanner } from './ConnectionBanner'
import { UsageTip } from './UsageTip'
import { type UsageTip as UsageTipModel } from './usageTips'
import { useHintSeen } from './uiPrefs'
import { SessionExecutionControls } from './SessionExecutionControls'
import { useAutosizeTextarea } from './useAutosize'
import { holdDraft, releaseDraft, restoreDraft, setDraftFocus, useDraft } from './draftStore'
import { ContextWindowIndicator } from './ContextWindowIndicator'
import { OwnerComputerBar, useOwnerGrants } from './OwnerComputer'
import { imagePromptFrom } from './GeneratedImage'
import { SlashCommandChip, SlashMenu } from './SlashMenu'
import { COMPANION_SLASH_ACTIONS, commandMessage, leadingCommand, requestExecutionPicker, slashItems, slashQuery, type SlashCommand, type SlashItem, type SlashSkill } from './slashCommands'
import { setMediaScope } from './mediaScope'
import { setActivityProvider } from './liveOutput'
import { fileReferenceText } from './fileReference'
import { useEntityNoun } from './vocabulary'
import { inDesktop, inspectLocalFile, previewMode, rpc, selectLocalFile, setCompanionMode, setCompanionMonitor, setCompanionSizePreset, setCompanionVisibility, currentCompanionMonitor } from '../tauri'
import { formatBytes, formatCount, messageOf, recordFrom } from './appText'
import { LoadingBlock } from './Skeleton'

/** How long a press on the companion's name area waits before it becomes a drag, and how far it may wander first. */
const COMPACT_HOLD_TO_DRAG_MS = 220
const COMPACT_DRAG_SLOP_PX = 4

export function Companion({ suggestion, dismissSuggestion, sendShortcut = 'enter', deliveryNotice, busyMode = 'steer', steerAvailable = false, agent, agents, projects = [], sessions = [], quotas = [], onSessionUpdated, onError, pinned = [], activityDetails = false, speechEnabled = true, speechModel = DEFAULT_SPEECH_MODEL_ID, usageTip, onDismissUsageTip, onPinnedChange, runtime, runtimes, session, usage, connected, appError, reconnectAttempts = 0, reconnectFailed = false, onRetryConnection, activityLabel, permission, approvalMode, onReply, onAnswerQuestion, onNewSession, onOpenMain, onOpenSession, onOpenSettings, onSendPrompt, onCancelTurn, onSelectAgent, onSelectConversation, queuedCount = 0, onLoadQueue, permissionQueue = [], onPickPermission, onSnoozePermission, onToggleReaction, slashSkills = [] }: { suggestion: FollowUpSuggestion | null; dismissSuggestion: () => void; sendShortcut?: SendShortcut; deliveryNotice?: string | null; busyMode?: BusySendMode; steerAvailable?: boolean; agent: Agent | null; agents: Agent[]; projects?: Project[]; sessions?: Session[]; quotas?: Record<string, unknown>[]; onSessionUpdated?: (session: Session) => void; onError?: (reason: unknown) => void; pinned?: string[]; activityDetails?: boolean; speechEnabled?: boolean; speechModel?: string; usageTip?: UsageTipModel | null; onDismissUsageTip?: (tip: UsageTipModel) => void; onPinnedChange?: (ids: string[]) => void; runtime: Runtime | null; runtimes: Runtime[]; session: Session | null; usage?: Record<string, unknown>; connected: boolean; appError: string | null; reconnectAttempts?: number; reconnectFailed?: boolean; onRetryConnection?: () => void; activityLabel: string; permission?: PermissionRequest; approvalMode: ReturnType<typeof effectiveApprovalMode>; onReply: (permission: PermissionRequest, choice: string, options?: PermissionReplyOptions) => boolean | void | Promise<boolean | void>; onAnswerQuestion?: (permission: PermissionRequest, answers: Record<string, string[]> | null) => Promise<unknown> | void; onNewSession: (anchor?: HTMLElement | null) => void; onOpenMain: () => void; onOpenSession?: (sessionId: string) => void; onOpenSettings: (page?: SettingsPageId) => void; onSendPrompt: (sessionId: string, text: string, command?: SlashCommand | null, opposite?: boolean, hasContext?: boolean, annotations?: ReplyAnnotation[]) => Promise<unknown>; onCancelTurn: (sessionId: string) => Promise<unknown>; queuedCount?: number; onLoadQueue?: (sessionId: string) => void; onSelectAgent: (agent: Agent) => void; onSelectConversation?: (session: Session) => void; permissionQueue?: PermissionRequest[]; onPickPermission?: (id: string) => void; onSnoozePermission?: (id: string) => void; onToggleReaction?: (sessionId: string, messageId: string, emoji: string) => Promise<unknown> | void; slashSkills?: SlashSkill[] }) {
  const sessionModelLock = session?.modelLock
  const nouns = useEntityNoun({ plural: true })
  const platform = usePlatform()
  /** Haze draws the companion as a small copy of the main window: the bot list and the open conversation. */
  const hazeLook = useThemeStyle() === 'haze'
  const contextModel = sessionModelLock && Object.prototype.hasOwnProperty.call(sessionModelLock, 'model')
    ? sessionModelLock.model ?? null
    : agent?.model ?? null
  const contextQuota = (() => {
    if (!runtime) return null
    const own = quotas.filter((item) => item.provider === runtime.provider)
    const accountId = (agent as { accountId?: string | null } | null)?.accountId ?? ''
    return own.find((item) => (typeof item.accountId === 'string' ? item.accountId : '') === accountId) ?? (!accountId ? own[0] ?? null : null)
  })()
  // The browser preview can open a view directly: /?companion&mode=home&view=chat.
  const previewParams = previewMode ? new URLSearchParams(location.search) : null
  const [view, setView] = useState<'chat' | 'activity' | 'settings'>(() => {
    const requested = previewParams?.get('view')
    return requested === 'activity' || requested === 'settings' ? requested : 'chat'
  })
  // The companion shares the main window's per-conversation drafts (draftStore.ts), so a half-written message follows the bot between windows.
  const draftKey = session?.id ?? null
  const draftKeyRef = useRef(draftKey)
  draftKeyRef.current = draftKey
  const [draft, setDraft] = useDraft(draftKey)
  const [companionNotes, setCompanionNotes] = useState<ReplyAnnotation[]>([])
  useEffect(() => { setCompanionNotes([]) }, [session?.id])
  const draftRef = useRef<HTMLTextAreaElement>(null)
  useAutosizeTextarea(draftRef, draft, 132)
  const [slash, setSlash] = useState<{ start: number; query: string; index: number } | null>(null)
  const [slashCommand, setSlashCommand] = useState<SlashCommand | null>(null)
  const [sending, setSending] = useState(false)
  const [confused, setConfused] = useState(false)
  const [dropPhase, setDropPhase] = useState<DropPhase>('idle')
  const dropActive = dropZoneActive(dropPhase)
  const [dragPath, setDragPath] = useState<string | null>(null)
  const [dragSize, setDragSize] = useState<number | null>(null)
  const [focusMode, setFocusMode] = useState(DEFAULT_FOCUS_MODE)
  const [peek, setPeek] = useState<Peek | null>(null)
  const [chatWindow, setChatWindow] = useState(8)
  const [showNewMessages, setShowNewMessages] = useState(false)
  const [startPosition, setStartPosition] = useState<'launch' | 'last'>('launch')
  const [droppedFile, setDroppedFile] = useState<string | null>(null)
  const [fileInfo, setFileInfo] = useState<{ path: string; fileName: string; sizeBytes: number } | null>(null)
  const [preparingFile, setPreparingFile] = useState(false)
  const [fileError, setFileError] = useState<string | null>(null)
  const [soundsEnabled, setSoundsEnabled] = useState(false)
  const [soundVolume, setSoundVolume] = useState(DEFAULT_SOUND_VOLUME)
  const [soundError, setSoundError] = useState<string | null>(null)
  const [dropError, setDropError] = useState<string | null>(null)
  // The shared error line (appError / fileError / dropError) can be dismissed,
  // and clears itself after 8 seconds while the daemon is reachable.
  const [dismissedError, setDismissedError] = useState<string | null>(null)
  const [dictationSurface, setDictationSurface] = useState<'bubble' | 'companion' | 'none'>('none')
  const [dictationPhase, setDictationPhase] = useState<'idle' | IslandPhase>('idle')
  const [dictationError, setDictationError] = useState('')
  const [dictationLevel, setDictationLevel] = useState(0)
  const [dictationWarming, setDictationWarming] = useState(false)
  const [dictationClock, setDictationClock] = useState<{ since: number | null; stoppedAt: number | null }>({ since: null, stoppedAt: null })
  const dictationHeard = useRef(false)
  const fileRequest = useRef(0)
  const [large, setLarge] = useState(false)
  const viewBeforeConfused = useRef<typeof view>('chat')
  const viewBeforeDrop = useRef<typeof view>('chat')
  const dropLeaveTimer = useRef<number | null>(null)
  const dragPathRef = useRef<string | null>(null)
  const previousPeekStates = useRef<PeekSessionState[]>([])
  const chatAnchor = useRef<{ id: string; delta: number } | null>(null)
  const stickToBottom = useRef(true)
  const lastScrollTop = useRef(0)
  const companionGrants = useOwnerGrants()
  const dropPhaseRef = useRef(dropPhase)
  const viewRef = useRef(view)
  const droppedFileRef = useRef(droppedFile)
  const permissionRef = useRef(permission)
  const sessionRef = useRef(session)
  const dictationSurfaceRef = useRef<'bubble' | 'companion' | 'none'>('none')
  dropPhaseRef.current = dropPhase
  viewRef.current = view
  droppedFileRef.current = droppedFile
  permissionRef.current = permission
  sessionRef.current = session
  dictationSurfaceRef.current = dictationSurface
  const clock = useClock(10_000)
  // Wave 13: Claude Code sessions the owner started outside Retinue, when watching is on.
  const outsideSessions = useOutsideSessions(connected)
  // A delegated task runs in a side conversation, so while it works the employee's own conversation is idle. Read the
  // newest conversation of this employee for the status, or the companion says Sleeping beside running work
  // (30 November 2026). The side pane keeps its own header; this only changes the status line and the blob's mood.
  const presence = agent && session && session.agentId === agent.id && !isSideSession(session) ? presenceSessionFor(sessions, agent.id) : null
  const presenceMoved = !!presence && presence.id !== session?.id
  const statusSession = presenceMoved ? presence : session
  const derived = deriveCompanionStatus({ connected, runtime, session: statusSession, permissionPending: !!permission, composing: !!draft.trim(), now: clock })
  const displayMood = derived.mood
  const activity = derived.mood === 'listening' || presenceMoved ? derived.label : activityLabel
  const fileStage = dropActive ? 'drop' : preparingFile ? 'preparing' : fileError ? 'error' : droppedFile ? (sending ? 'sending' : 'ready') : undefined
  const fsmRef = useRef<CompanionFsm | null>(null)
  const capsuleRef = useRef<HTMLDivElement>(null)
  const chatLogRef = useRef<HTMLDivElement>(null)
  const [mode, setMode] = useState<CompanionMode>('petit')
  const [popIn, setPopIn] = useState(false)
  /** One-time drag hint, shown the first time the companion is expanded. */
  const [dragHintSeen, markDragHintSeen] = useHintSeen('companion.drag')
  if (!fsmRef.current) fsmRef.current = new CompanionFsm()
  // Expanded, the companion is always the split layout (bots left, conversation right), so it always asks for the one window size.
  const presentation = mode === 'home' ? 'home-chat' : mode
  useEffect(() => {
    const fsm = fsmRef.current!
    fsm.onTransition = (_from, to) => setMode(to)
    fsm.forcePetit(true)
    // After the mount effects that settle the island, so the preview's open view stays open.
    const previewHome = previewParams?.get('mode') === 'home' ? window.setTimeout(() => fsm.forceHome(true), 60) : 0
    return () => { window.clearTimeout(previewHome); fsm.dispose(); void setCompanionMode('petit') }
  }, [])
  useEffect(() => {
    let cancelled = false
    let unlisten: (() => void) | undefined
    let timer = 0
    void listenNative<boolean>('retinue-companion-visible-changed', (payload) => {
      if (!payload) return
      setPopIn(true)
      window.clearTimeout(timer)
      timer = window.setTimeout(() => setPopIn(false), 240)
    }).then((stop) => { if (cancelled) stop(); else unlisten = stop })
    return () => { cancelled = true; unlisten?.(); window.clearTimeout(timer) }
  }, [])
  useEffect(() => { void setCompanionMode(presentation) }, [presentation])
  // Sounds for the island's own moments: it peeks in, opens, closes, and pops on a new reply.
  const previousMode = useRef(mode)
  useEffect(() => {
    if (previousMode.current === 'petit' && mode === 'home') playCompanionCue('open')
    else if (previousMode.current === 'home' && mode === 'petit') playCompanionCue('close')
    previousMode.current = mode
  }, [mode])
  useEffect(() => { if (popIn) playCompanionCue('peek') }, [popIn])
  // C7: completion peek. Watch each bot's main conversation for a busy -> idle
  // edge; the focused bot and failed turns are excluded by the pure helper.
  const peekStates: PeekSessionState[] = agents.map((item) => ({ id: item.id, state: mainSessionFor(sessions, item.id)?.state }))
  const peekKey = peekStates.map((item) => `${item.id}:${item.state ?? ''}`).join('|')
  useEffect(() => {
    const finished = detectFinished(previousPeekStates.current, peekStates, agent?.id)
    previousPeekStates.current = peekStates
    if (!finished.length || focusMode || mode !== 'petit') return
    setPeek((current) => nextPeek(current, finished, Date.now()))
  }, [peekKey, focusMode, mode, agent?.id])
  // The peek plays the soft cue once and returns to the status line after 4 s.
  useEffect(() => {
    if (!peek) return
    playCompanionCue('blip')
    const timer = window.setTimeout(() => setPeek((current) => (current === peek ? null : current)), PEEK_VISIBLE_MS)
    return () => window.clearTimeout(timer)
  }, [peek?.ids.join(','), peek?.at])
  // C7: Focus mode is one shared value across the island and the Settings sheet.
  useEffect(() => {
    const unsubscribe = subscribeFocusMode(setFocusMode)
    let cancelled = false
    let unlisten: (() => void) | undefined
    let received = false
    void listenNative<boolean>(FOCUS_MODE_CHANGED_EVENT, (payload) => { received = true; applyFocusMode(payload === true) }).then((stop) => {
      if (cancelled) { stop(); return }
      unlisten = stop
      return rpc<Record<string, unknown>>('settings.get').then((result) => {
        const value = focusModeFromSettings(result)
        applyFocusMode(value)
        if (!cancelled && !received) setFocusMode(value)
      }).catch(() => undefined)
    })
    return () => { cancelled = true; unsubscribe(); unlisten?.() }
  }, [])
  useEffect(() => { if (focusMode) setPeek(null) }, [focusMode])
  const lastMessage = session?.messages?.at(-1)
  const lastMessageKey = lastMessage ? `${session?.id}:${String(lastMessage.id ?? session?.messages?.length)}` : ''
  const previousMessageKey = useRef(lastMessageKey)
  useEffect(() => {
    const previous = previousMessageKey.current
    previousMessageKey.current = lastMessageKey
    if (!previous || !lastMessageKey || previous === lastMessageKey) return
    if (!previous.startsWith(`${session?.id}:`)) return
    if (lastMessage?.role !== 'user' && lastMessage?.role !== 'thinking') playCompanionCue('pop')
  }, [lastMessageKey, lastMessage?.role, session?.id])
  useEffect(() => { fileRequest.current++; setDroppedFile(null); setFileInfo(null); setPreparingFile(false); setFileError(null); setDropError(null) }, [runtime?.id, session?.id])
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) return
      if (view !== 'chat') { setView('chat'); return }
      if (mode === 'home') fsmRef.current?.forcePetit()
    }
    document.addEventListener('keydown', onKeyDown)
    return () => document.removeEventListener('keydown', onKeyDown)
  }, [mode, view])
  // C5: bot-list keyboard access (Ctrl+1 to 9, N for the next waiting bot), live only while this companion window has
  // focus (its own document), and never while the person is typing.
  const waitingCursor = useRef(-1)
  useEffect(() => {
    const peers = () => [...document.querySelectorAll<HTMLButtonElement>('.cs-bots .cs-bot')]
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return
      const target = event.target as HTMLElement | null
      if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable)) return
      if (event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey && /^[1-9]$/.test(event.key)) {
        const peer = peers()[Number(event.key) - 1]
        if (!peer) return
        event.preventDefault()
        peer.focus()
        return
      }
      if (!event.ctrlKey && !event.altKey && !event.metaKey && (event.key === 'n' || event.key === 'N')) {
        const waiting = peers().map((peer, index) => ({ peer, index })).filter(({ peer }) => peer.classList.contains('state-waiting'))
        if (!waiting.length) return
        const next = waiting.find(({ index }) => index > waitingCursor.current) ?? waiting[0]!
        waitingCursor.current = next.index
        event.preventDefault()
        next.peer.focus()
      }
    }
    document.addEventListener('keydown', onKeyDown)
    return () => document.removeEventListener('keydown', onKeyDown)
  }, [])
  useEffect(() => {
    if (!inDesktop) return
    let unlisten: (() => void) | undefined
    let cancelled = false
    const openForDrop = () => { if (!permissionRef.current) { setView('chat'); fsmRef.current?.forceHome() } }
    const collapseForLeave = () => {
      setDropPhase('idle')
      setDragPath(null)
      dragPathRef.current = null
      setDragSize(null)
      if (!droppedFileRef.current && !permissionRef.current) {
        setDropError(null)
        setView(viewBeforeDrop.current)
        fsmRef.current?.forcePetit()
      }
    }
    void currentWindow().onDragDropEvent(({ payload }) => {
      if (payload.type === 'enter') {
        const path = payload.paths?.[0] ?? null
        dragPathRef.current = path
        setDragPath(path)
        setDragSize(null)
        // C12: a drag that dips out and back in within the grace period must not
        // collapse and re-expand, so cancel any pending collapse.
        if (dropLeaveTimer.current) { window.clearTimeout(dropLeaveTimer.current); dropLeaveTimer.current = null }
        setDropError(null)
        setFileError(null)
        const wasIdle = dropPhaseRef.current === 'idle'
        if (wasIdle) viewBeforeDrop.current = viewRef.current
        setDropPhase((phase) => advanceDropZone(phase, 'enter'))
        if (wasIdle) openForDrop()
        if (path) void inspectLocalFile(path).then((info) => { if (dragPathRef.current === path) setDragSize(info.sizeBytes) }).catch(() => undefined)
      } else if (payload.type === 'over') {
        setDropPhase((phase) => advanceDropZone(phase, 'enter'))
      } else if (payload.type === 'leave') {
        setDropPhase((phase) => advanceDropZone(phase, 'leave'))
        if (dropLeaveTimer.current) window.clearTimeout(dropLeaveTimer.current)
        dropLeaveTimer.current = window.setTimeout(() => { dropLeaveTimer.current = null; collapseForLeave() }, DROP_LEAVE_GRACE_MS)
      } else if (payload.type === 'drop') {
        if (dropLeaveTimer.current) { window.clearTimeout(dropLeaveTimer.current); dropLeaveTimer.current = null }
        setDropPhase('idle')
        const path = payload.paths?.[0] ?? dragPathRef.current
        dragPathRef.current = null
        setDragPath(null)
        setDragSize(null)
        if (!path) setFileError(`${systemName(platform.os)} did not report a file path. Choose a local file again.`)
        else if (!sessionRef.current) setDropError('Open or create a session before attaching a local file. The dropped path was not inspected.')
        else if (permissionRef.current) setDropError('Resolve the pending approval before attaching a local file.')
        else {
          setView('chat')
          fsmRef.current?.forceHome()
          void prepareLocalReference(path)
        }
      }
    }).then((stop) => { if (cancelled) stop(); else unlisten = stop }).catch((reason) => setFileError(messageOf(reason)))
    return () => { cancelled = true; if (dropLeaveTimer.current) window.clearTimeout(dropLeaveTimer.current); unlisten?.() }
  }, [])
  useEffect(() => {
    const fsm = fsmRef.current!
    if (permission) fsm.forceHome(true)
    else if (fsm.pinned) fsm.forcePetit(true)
  }, [permission?.id])
  useEffect(() => {
    const fsm = fsmRef.current!
    if (!session) return
    if (session.state === 'waiting_permission') fsm.forceHome(true)
    else if (['working', 'starting', 'completed', 'error'].includes(session.state ?? '')) fsm.reveal()
  }, [session?.id, session?.state])
  // The native window springs open / curves shut (open spring and
  // 340 ms close curve); the island content cross-fades with it.
  useEffect(() => {
    const element = capsuleRef.current
    if (!element) return
    element.dataset.entering = 'true'
    const timer = window.setTimeout(() => { delete element.dataset.entering }, 30)
    return () => window.clearTimeout(timer)
  }, [presentation])
  const chatSessionRef = useRef(session?.id)
  useLayoutEffect(() => {
    const log = chatLogRef.current
    if (!log) return
    if (chatSessionRef.current !== session?.id) {
      chatSessionRef.current = session?.id
      stickToBottom.current = true
      setShowNewMessages(false)
      setChatWindow(8)
    }
    // C10: follow new content only while the person is at the bottom; otherwise
    // keep their place and offer the "New messages" pill.
    if (stickToBottom.current) { log.scrollTop = log.scrollHeight }
    else if (view === 'chat') setShowNewMessages(true)
  }, [view, mode, session?.id, session?.messages?.length, session?.state])
  // C10: revealing earlier messages keeps the first visible one in place.
  useLayoutEffect(() => {
    const log = chatLogRef.current
    const anchor = chatAnchor.current
    if (!log || !anchor) return
    chatAnchor.current = null
    const node = [...log.querySelectorAll<HTMLElement>('[data-companion-message-id]')].find((item) => item.getAttribute('data-companion-message-id') === anchor.id)
    if (node) log.scrollTop = node.offsetTop - anchor.delta
  }, [chatWindow])
  useLayoutEffect(() => {
    const root = capsuleRef.current
    if (root) stampCompanionDragRegions(root)
  })
  const toggleExpanded = () => { if (mode === 'home') fsmRef.current?.forcePetit(); else fsmRef.current?.click() }
  const toggleLarge = () => { playCompanionCue('tick'); void setCompanionSizePreset(large ? 'normal' : 'large').then(setLarge).catch(() => undefined) }
  const resetSize = () => { void setCompanionSizePreset('default').then(setLarge).catch(() => undefined) }
  const openView = (next: typeof view) => { if (next !== view) playCompanionCue('blip'); setView(next); setSideId(null); if (mode !== 'home') fsmRef.current?.forceHome() }
  // The name area is a button (keyboard access, FIX20) that still drags the island:
  // press and move, or press and hold, starts a window drag; a plain click opens home.
  const compactPress = useRef<{ x: number; y: number; timer: number; dragged: boolean } | null>(null)
  const startCompactDrag = () => {
    const press = compactPress.current
    if (!press || press.dragged) return
    press.dragged = true
    window.clearTimeout(press.timer)
    void currentWindow().startDragging().catch(() => undefined)
  }
  const compactDrag = {
    onPointerDown: (event: React.PointerEvent<HTMLButtonElement>) => {
      if (event.button !== 0) return
      if (compactPress.current) window.clearTimeout(compactPress.current.timer)
      compactPress.current = { x: event.clientX, y: event.clientY, timer: window.setTimeout(startCompactDrag, COMPACT_HOLD_TO_DRAG_MS), dragged: false }
    },
    onPointerMove: (event: React.PointerEvent<HTMLButtonElement>) => {
      const press = compactPress.current
      if (press && !press.dragged && (event.buttons & 1) && Math.hypot(event.clientX - press.x, event.clientY - press.y) > COMPACT_DRAG_SLOP_PX) startCompactDrag()
    },
    onPointerUp: () => { if (compactPress.current) window.clearTimeout(compactPress.current.timer) },
    onPointerCancel: () => { if (compactPress.current) window.clearTimeout(compactPress.current.timer); compactPress.current = null },
    /** True (once) when the press that ends in this click was a drag. */
    consumeDrag: () => { const dragged = !!compactPress.current?.dragged; compactPress.current = null; return dragged },
  }
  // A conversation between two bots opens here in the companion, not in the main window.
  const [sideId, setSideId] = useState<string | null>(null)
  const sideSession = sideId ? sessions.find((item) => item.id === sideId) ?? null : null
  useEffect(() => { setSideId(null) }, [agent?.id])
  const openSide = (sessionId: string) => {
    if (view !== 'chat') openView('chat')
    setSideId(sessionId)
    const known = sessions.find((item) => item.id === sessionId)
    if (!known || !Array.isArray(known.messages)) void rpc<Session>('session.get', { sessionId, page: { limit: SESSION_PAGE_LIMIT } }).then((full) => { if (full?.id) onSessionUpdated?.(full) }).catch(() => undefined)
  }
  // Ctrl+E reaches the companion while it is on screen. With the chat open its
  // dictation button handles it; otherwise open the chat and start there.
  const [dictateOnOpen, setDictateOnOpen] = useState(false)
  const chatOpenRef = useRef(false)
  chatOpenRef.current = mode === 'home' && view === 'chat' && !permission
  const openViewRef = useRef(openView)
  openViewRef.current = openView
  useEffect(() => {
    if (!isNative() || !speechEnabled) return
    let unlisten: (() => void) | undefined
    let cancelled = false
    void currentWebviewWindow().listen('retinue-dictation-toggle', () => {
      if (chatOpenRef.current) return
      openViewRef.current('chat')
      setDictateOnOpen(true)
    }).then((stop) => { if (cancelled) stop(); else unlisten = stop }).catch(() => undefined)
    return () => { cancelled = true; unlisten?.() }
  }, [speechEnabled])
  const selectTeamBlob = (item: Agent) => { if (item.id !== agent?.id) playCompanionCue('blip'); onSelectAgent(item) }
  const replyToPermission = (request: PermissionRequest, choice: string, options?: PermissionReplyOptions) => { if (/allow|approve|accept|yes/i.test(choice)) playCompanionCue('approve'); return onReply(request, choice, options) }
  const beginConfused = () => { viewBeforeConfused.current = view; setConfused(true); if (mode !== 'home') fsmRef.current?.forceHome() }
  const recoverFromConfused = () => { setConfused(false); setView(viewBeforeConfused.current) }
  const prepareLocalReference = async (path: string) => {
    const request = ++fileRequest.current
    setPreparingFile(true)
    setFileError(null)
    setDropError(null)
    setFileInfo(null)
    setDroppedFile(null)
    try {
      const info = await inspectLocalFile(path)
      if (request !== fileRequest.current) return
      setFileInfo(info)
      setDroppedFile(info.path)
      playCompanionCue('gulp')
    } catch (reason) {
      if (request === fileRequest.current) setFileError(messageOf(reason))
    } finally {
      if (request === fileRequest.current) setPreparingFile(false)
    }
  }
  const chooseCompanionFile = async () => {
    if (!session) { setDropError('Open or create a session before attaching a local file.'); return }
    try { const path = await selectLocalFile(); if (path) void prepareLocalReference(path) }
    catch (reason) { setFileError(messageOf(reason)) }
  }
  const generatesImages = useCachedRpc<{ generatesImages?: boolean }>('runtime.capabilities', runtime ? { runtimeId: runtime.id } : null).value?.generatesImages === true
  const askForImage = () => {
    const next = imagePromptFrom(draft)
    setDraft(next)
    requestAnimationFrame(() => { const field = draftRef.current; field?.focus(); field?.setSelectionRange(next.length, next.length) })
  }
  const sendCompanionPrompt = async (event: React.FormEvent | React.KeyboardEvent, opposite = false) => {
    event.preventDefault()
    if (!session || sending || !connected || !runtimeUsable(runtime) || session.state === 'waiting_permission') return
    const requested = draft.trim() || (droppedFile ? 'Please inspect this local file.' : '')
    const sentNotes = companionNotes
    if (!requested && sentNotes.length === 0) return
    const sentCommand = slashCommand ?? leadingCommand(requested, { skills: slashSkills, isManager: agent?.systemRole === 'manager' })
    const body = sentCommand && slashCommand ? commandMessage(sentCommand, requested) : requested
    const prompt = droppedFile && fileInfo ? `${body}\n\n${fileReferenceText(fileInfo)}` : body
    // The draft clears at once; the composer stays usable while the daemon confirms.
    const originKey = draftKey
    setSending(true)
    setDropError(null)
    const heldId = holdDraft(originKey, draft.trim())
    setSlash(null)
    setSlashCommand(null)
    playCompanionCue('send')
    try { await onSendPrompt(session.id, prompt, sentCommand, opposite, !!droppedFile, sentNotes); setCompanionNotes([]); releaseDraft(originKey, heldId); setDroppedFile(null); setFileInfo(null); setFileError(null) }
    catch (reason) {
      // Back into the box it came from; the command chip only if that box is still open.
      if (restoreDraft(originKey, heldId) && draftKeyRef.current === originKey) setSlashCommand((current) => current ?? slashCommand)
      if (fileInfo) setFileError(messageOf(reason)); else setDropError(messageOf(reason))
    }
    finally { setSending(false) }
  }
  const companionSlashCandidates = slash ? slashItems(slash.query, { skills: slashSkills, isManager: agent?.systemRole === 'manager', actions: COMPANION_SLASH_ACTIONS }) : []
  const pickCompanionSlash = (item: SlashItem) => {
    const caret = draftRef.current?.selectionStart ?? draft.length
    const token = slash
    const withoutToken = token ? `${draft.slice(0, token.start)}${draft.slice(Math.min(caret, token.start + 1 + token.query.length))}` : draft
    setSlash(null)
    if (item.kind === 'action') {
      setDraft(withoutToken)
      if (item.action === 'new') onNewSession(null)
      else if (item.action === 'model' || item.action === 'effort') requestExecutionPicker(item.action)
      requestAnimationFrame(() => draftRef.current?.focus())
      return
    }
    setSlashCommand({ kind: item.kind, name: item.name })
    setDraft(withoutToken)
    requestAnimationFrame(() => draftRef.current?.focus())
  }
  useEffect(() => { if (session?.id) onLoadQueue?.(session.id) }, [session?.id]) // eslint-disable-line react-hooks/exhaustive-deps
  const cancelCompanionTurn = () => {
    if (!session || sending) return
    setSending(true)
    void onCancelTurn(session.id).catch((reason) => setDropError(messageOf(reason))).finally(() => setSending(false))
  }
  const toggleSounds = () => {
    const enabled = !soundsEnabled
    setSoundsEnabled(enabled)
    setCompanionSoundsEnabled(enabled)
    if (enabled) void unlockCompanionAudioFromGesture().then((unlocked) => { if (unlocked) playCompanionCue('tick') })
    void saveSoundsEnabled(enabled)
      .then(() => { setSoundError(null) })
      .catch((reason) => { setSoundsEnabled(!enabled); setCompanionSoundsEnabled(!enabled); setSoundError(messageOf(reason)) })
  }
  // One short cue at the new level, so the slider is judged by ear. It is only
  // heard when sounds are on and audio is already unlocked by a gesture.
  const previewVolume = () => { void unlockCompanionAudioFromGesture().then((unlocked) => { if (unlocked) playCompanionCue('blip') }) }
  const changeSoundVolume = (volume: number) => { setSoundVolume(volume); setCompanionSoundVolume(volume) }
  const savedSoundVolume = useRef(DEFAULT_SOUND_VOLUME)
  const commitSoundVolume = (volume: number) => {
    changeSoundVolume(volume)
    previewVolume()
    void saveSoundVolume(volume)
      .then(() => { savedSoundVolume.current = volume; setSoundError(null) })
      .catch((reason) => { changeSoundVolume(savedSoundVolume.current); setSoundError(messageOf(reason)) })
  }
  // C7: Focus mode silences the peeks; approvals and questions always show.
  const toggleFocusMode = () => {
    const enabled = !focusMode
    setFocusMode(enabled)
    if (enabled) setPeek(null)
    void saveFocusMode(enabled).catch((reason) => { setFocusMode(!enabled); setSoundError(messageOf(reason)) })
  }
  // C8: Reset position clears the remembered spot for this display and applies
  // the start position the person chose (centre near the bottom, unless they
  // chose "where I left it"). setCompanionMonitor already does that move.
  const resetPosition = () => {
    void (async () => {
      try {
        const monitor = await currentCompanionMonitor()
        await clearCompanionPosition(monitor)
        if (startPosition !== 'last' && monitor) await setCompanionMonitor(monitor)
      } catch (reason) { setSoundError(messageOf(reason)) }
    })()
  }
  // C7: Open on the peek selects the finished bot and expands the island.
  const openPeek = () => {
    const target = agents.find((item) => item.id === peek?.ids[0])
    setPeek(null)
    if (target) onSelectAgent(target)
    if (mode !== 'home') fsmRef.current?.forceHome()
  }
  // C10: follow the bottom only when the person is there; otherwise offer the pill.
  const onChatScroll = () => {
    const log = chatLogRef.current
    if (log) { stickToBottom.current = followsBottom(stickToBottom.current, lastScrollTop.current, log); lastScrollTop.current = log.scrollTop }
    if (stickToBottom.current) setShowNewMessages(false)
  }
  const scrollChatToBottom = () => {
    const log = chatLogRef.current
    if (log) log.scrollTop = log.scrollHeight
    stickToBottom.current = true
    setShowNewMessages(false)
  }
  // C10: reveal eight earlier messages, remembering the first one on screen.
  const loadEarlier = () => {
    const log = chatLogRef.current
    const first = log?.querySelector<HTMLElement>('[data-companion-message-id]')
    chatAnchor.current = log && first ? { id: first.getAttribute('data-companion-message-id') ?? '', delta: first.offsetTop - log.scrollTop } : null
    setChatWindow((current) => current + 8)
  }

  useEffect(() => {
    const unsubscribe = subscribeSoundPrefs((prefs) => {
      setSoundsEnabled(prefs.soundsEnabled)
      setCompanionSoundsEnabled(prefs.soundsEnabled)
      savedSoundVolume.current = prefs.soundVolume
      setSoundVolume(prefs.soundVolume)
      setCompanionSoundVolume(prefs.soundVolume)
    })
    let cancelled = false
    let receivedSoundUpdate = false
    let receivedVolumeUpdate = false
    let unlisten: (() => void) | undefined
    let unlistenVolume: (() => void) | undefined
    void listenNative<{ volume?: unknown; preview?: boolean }>(SOUND_VOLUME_CHANGED_EVENT, (payload) => {
      receivedVolumeUpdate = true
      const volume = normalizeSoundVolume(payload?.volume)
      applySoundPrefs({ soundVolume: volume })
      savedSoundVolume.current = volume
      setSoundVolume(volume)
      setCompanionSoundVolume(volume)
      if (payload?.preview === true) previewVolume()
    }).then((stop) => { if (cancelled) stop(); else unlistenVolume = stop })
    void listenNative<boolean>(SOUNDS_CHANGED_EVENT, (payload) => {
      receivedSoundUpdate = true
      const enabled = payload === true
      applySoundPrefs({ soundsEnabled: enabled })
      setSoundsEnabled(enabled)
      setCompanionSoundsEnabled(enabled)
    }).then((stop) => {
      if (cancelled) { stop(); return }
      unlisten = stop
      return rpc<Record<string, unknown>>('settings.get').then((result) => {
        const settings = recordFrom(result.settings ?? result)
        const prefs = soundPrefsFromSettings(settings)
        applySoundPrefs(prefs)
        if (!cancelled && !receivedSoundUpdate) { setSoundsEnabled(prefs.soundsEnabled); setCompanionSoundsEnabled(prefs.soundsEnabled) }
        if (!cancelled && !receivedVolumeUpdate) { savedSoundVolume.current = prefs.soundVolume; setSoundVolume(prefs.soundVolume); setCompanionSoundVolume(prefs.soundVolume) }
        if (!cancelled) { setStartPosition(settings['companion.startPosition'] === 'last' ? 'last' : 'launch') }
      }).catch(() => undefined)
    })
    return () => { cancelled = true; unsubscribe(); unlisten?.(); unlistenVolume?.() }
  }, [])
  useEffect(() => {
    let disposed = false
    const unsubs: Array<() => void> = []
    const add = (unlisten: () => void) => { if (disposed) unlisten(); else unsubs.push(unlisten) }
    void (async () => {
      add(await listenNative<{ surface: string }>('retinue-dictation-surface', (payload) => {
        const isCompanion = payload.surface === 'companion'
        setDictationSurface(isCompanion ? 'companion' : 'none')
        if (isCompanion) {
          dictationHeard.current = false
          setDictationPhase('listening'); setDictationError(''); setDictationWarming(false)
          setDictationClock({ since: Date.now(), stoppedAt: null })
          playDictationCue('record-start')
        }
      }))
      add(await listenNative<{ type: string; text?: string }>('retinue-dictation', (payload) => {
        if (dictationSurfaceRef.current !== 'companion') return
        const { type, text } = payload
        if (type === 'loading') setDictationWarming(true)
        else if (type === 'loaded') setDictationWarming(false)
        else if (type === 'partial') { if (text) dictationHeard.current = true }
        else if (type === 'final') { if (text) dictationHeard.current = true }
        else if (type === 'processing') { setDictationClock((clock) => ({ ...clock, stoppedAt: Date.now() })); setDictationPhase('processing'); playDictationCue('processing-start') }
        else if (type === 'stopped') {
          setDictationWarming(false)
          setDictationClock((clock) => ({ ...clock, stoppedAt: clock.stoppedAt ?? Date.now() }))
          setDictationPhase(dictationHeard.current ? 'done' : 'silent'); playDictationCue('processing-finish')
          window.setTimeout(() => { setDictationPhase('idle'); setDictationSurface('none') }, 1400)
        }
        else if (type === 'error') {
          setDictationWarming(false)
          setDictationPhase('error'); setDictationError(text || 'Dictation failed.'); playDictationCue('error')
          window.setTimeout(() => { setDictationPhase('idle'); setDictationSurface('none') }, 2400)
        }
      }))
      add(await listenNative<{ level: number }>('retinue-dictation-level', (payload) => setDictationLevel(payload.level)))
    })().catch(() => undefined)
    return () => { disposed = true; unsubs.forEach((unlisten) => unlisten()) }
  }, [])


  const inputTokens = typeof usage?.inputTokens === 'number' ? usage.inputTokens : null
  const outputTokens = typeof usage?.outputTokens === 'number' ? usage.outputTokens : null
  const tokenGlance = inputTokens !== null && outputTokens !== null ? formatCount(inputTokens + outputTokens) : inputTokens !== null ? `${formatCount(inputTokens)} in · out ?` : outputTokens !== null ? `in ? · ${formatCount(outputTokens)} out` : 'Unknown'
  const recentMessages = withoutStaleContextNotices((session?.messages ?? []).filter((message) => message.role !== 'thinking'))
  const sessionMessageIds = new Set(recentMessages.map((message) => message.id).filter((id): id is string => typeof id === 'string'))
  // C10: the chat shows the last eight, plus eight more per "Load earlier".
  const chatWindowInfo = earlierWindow(chatWindow, recentMessages.length)
  const visibleMessages = recentMessages.slice(Math.max(0, recentMessages.length - chatWindowInfo.shown))
  const recentSteps = session ? buildConversationItems(session).filter((item) => item.kind === 'activity' && item.activityKind !== 'turn').slice(-12) : []
  const workingSince = useWorkingSince(agents, sessions, runtimes, connected, clock)
  const peekNames = (peek?.ids ?? []).map((id) => agents.find((item) => item.id === id)?.name).filter((value): value is string => !!value)
  const dragChips = dragPath ? dropChips(dragPath, dragSize) : null
  const color = agent ? agentColorHex(agent.color) : ''
  const name = agent?.name ?? (runtime ? labelize(runtime.provider) : 'Retinue')
  const peers = activeAgents(agents).filter((item) => item.id !== agent?.id).slice(0, 4)
  const waitingAgents = waitingAgentsOf(activeAgents(agents), sessions, runtimes, connected, permissionQueue)
  const openNextWaiting = () => { const next = nextWaitingAgent(waitingAgents, agent?.id); if (next) { playCompanionCue('blip'); onSelectAgent(next); setView('chat') } }
  const peerSummary = `${peers.length} teammate${peers.length === 1 ? '' : 's'}${waitingAgents.length ? ', ' + waitingAgents.length + ' waiting' : ''}`
  const canStart = !!agent && connected && runtimeUsable(runtime)
  // C6: one shared, dismissible error line. It clears itself after 8 seconds
  // while the daemon is reachable; a disconnected daemon stays visible.
  const errorLine = fileError ?? dropError ?? appError
  const visibleError = errorLine && errorLine !== dismissedError ? errorLine : null
  // Dismissing clears the file/drop errors as well, so the same message can show again later.
  const dismissError = () => { setFileError(null); setDropError(null); setDismissedError(errorLine ?? null) }
  useEffect(() => { if (dismissedError && errorLine !== dismissedError) setDismissedError(null) }, [errorLine, dismissedError])
  useEffect(() => {
    if (!visibleError || !connected) return
    const timer = window.setTimeout(dismissError, 8_000)
    return () => window.clearTimeout(timer)
  }, [visibleError, connected]) // eslint-disable-line react-hooks/exhaustive-deps
  // C11: the compact bar keeps to the short mood words for attention states.
  const moodLabel = compactMoodLabel(displayMood)
  const statusLine = confused ? 'A little dizzy… back to normal shortly' : visibleError ?? (preparingFile ? 'Checking local file access…' : moodLabel ?? activity)
  const shimmering = ['working', 'thinking', 'tool_activity', 'file_activity'].includes(displayMood)
  // Phase 1A: a bot works in every project, so the pill names the one it is working in.
  const workingProject = shimmering && session && !visibleError ? projectOfSession(session, projects)?.name ?? null : null
  const sessionBusy = !!session && ['working', 'starting', 'waiting_permission'].includes(session.state ?? '')
  const realSession = inDesktop && session && !isDraftSession(session) ? session : null
  const changes = useSessionRepository(realSession, repositoryRefreshKey(realSession), sessionBusy, !!realSession)
  const changedFiles = changes.data?.files.length ?? 0
  const changesKey = realSession && changes.data ? `${realSession.id}:${changedFiles}:${changes.data.addedLines}:${changes.data.removedLines}` : ''
  const [dismissedChanges, setDismissedChanges] = useState('')
  const changesReady = !!realSession && !sessionBusy && changedFiles > 0 && dismissedChanges !== changesKey
  useEffect(() => { setActivityProvider(session?.provider ?? runtime?.provider ?? null) }, [session?.provider, runtime?.provider])
  // The companion window is its own page, so it sets its own conversation for local file previews.
  useEffect(() => { setMediaScope(session && !isDraftSession(session) ? { sessionId: session.id, projectPath: session.projectPath ?? null } : null) }, [session?.id, session?.projectPath])
  // While a turn is live the one button queues what is typed, or stops the turn when the box is empty.
  const companionDelivery = busyDelivery(busyMode, false, session?.state, steerAvailable, !!(droppedFile || slashCommand || leadingCommand(draft, { skills: slashSkills, isManager: agent?.systemRole === 'manager' })))
  const queuesPrompt = sessionBusy && (!!draft.trim() || !!droppedFile)
  const stopsTurn = sessionBusy && !queuesPrompt
  const focusBlob = (size: number) => <BlobCanvas color={color} size={size} mood={displayMood} fileStage={fileStage} look={agent ? agentLook(agent) : null} soundCues={soundsEnabled} label={name} onDizzy={beginConfused} onDizzyRecovery={recoverFromConfused} />
  const dictating = dictationSurface === 'companion' && dictationPhase !== 'idle'
  const dictationIsland = dictating ? <DictationIsland variant="companion" phase={dictationPhase as IslandPhase} level={dictationLevel} since={dictationClock.since} stoppedAt={dictationClock.stoppedAt} warming={dictationWarming} errorText={dictationError} /> : null
  const chatShown = mode === 'home' && view === 'chat'

  // The pieces each layout arranges: the classic island and the Haze shell show the same conversation, approvals, activity and settings.
  const permissionStack = permission ? <>
              {permission.kind !== 'question' && <PermissionQueueBar
                index={Math.max(0, permissionQueue.findIndex((item) => item.id === permission.id))} total={Math.max(1, permissionQueue.length)}
                onPrev={() => { const at = Math.max(0, permissionQueue.findIndex((item) => item.id === permission.id)); onPickPermission?.(permissionQueue[(at - 1 + permissionQueue.length) % permissionQueue.length]?.id ?? permission.id) }}
                onNext={() => { const at = Math.max(0, permissionQueue.findIndex((item) => item.id === permission.id)); onPickPermission?.(permissionQueue[(at + 1) % permissionQueue.length]?.id ?? permission.id) }}
                onLater={() => { playCompanionCue('tick'); onSnoozePermission?.(permission.id) }} />}
              {permission.kind === 'proposal'
                ? <ProposalCard key={permission.id} request={permission} managerName={managerOf(agents)?.name} projects={projects} runtimes={runtimes} onDecided={(decision) => playCompanionCue(decision === 'approve' ? 'approve' : 'tick')} />
                : permission.kind === 'question'
                ? <QuestionCard key={permission.id} request={permission} onAnswer={(answers) => { playCompanionCue('approve'); return onAnswerQuestion?.(permission, answers) }} onDismiss={() => void onAnswerQuestion?.(permission, null)} />
                : <ApprovalCard permission={permission} variant="companion" asker={agents.find((item) => item.id === sessions.find((entry) => entry.id === permission.sessionId)?.agentId)?.name} folder={sessions.find((entry) => entry.id === permission.sessionId)?.projectPath ?? null} onReply={(choice, options) => replyToPermission(permission, choice, options)} />}
              {session && <button className="btn ghost" onClick={cancelCompanionTurn} disabled={sending}>Cancel turn</button>}
  </> : null
  const conversationPicker = onSelectConversation ? <CompanionConversationPicker agent={agent} sessions={sessions} projects={projects} current={session} onPick={onSelectConversation} /> : null
  const chatPane = <>
            <div className="chat-body">
              <div className="chat-log" ref={chatLogRef} data-companion-no-drag="" onScroll={onChatScroll}>
                {chatWindowInfo.canLoad && <button type="button" className="link-btn companion-load-earlier" onClick={loadEarlier}>Load earlier</button>}
                {!session && <p className="companion-empty companion-no-session">Open or create a session to chat here. <button type="button" disabled={!canStart} onClick={(event) => onNewSession(event.currentTarget)}>New session</button></p>}
                {visibleMessages.map((message, index) => <CompanionChatItem key={String(message.id ?? index)} message={message} agents={agents} currentSessionId={session?.id} availableMessageIds={sessionMessageIds} onOpenSide={(sessionId) => { if (sessionId) openSide(sessionId) }} onOpenAgent={selectTeamBlob} onToggleReaction={session && onToggleReaction ? (messageId, emoji) => onToggleReaction(session.id, messageId, emoji) : undefined} />)}
                {session && visibleMessages.length === 0 && <p className="companion-empty">No messages in this conversation yet.</p>}
                {sessionBusy && session?.state !== 'waiting_permission' && <div className="typing" aria-label={`${name} is working`}><i /><i /><i /></div>}
              </div>
              {showNewMessages && <button type="button" className="companion-new-messages" onClick={scrollChatToBottom}>New messages</button>}
            </div>
            {/* Everything below the messages spans the card's full width, clear of the avatar's gutter. */}
            <div className="companion-composer-zone">
              {droppedFile && fileInfo && <div className="chip settled companion-file-ready"><Paperclip size={11} /><span><strong>{fileInfo.fileName}</strong> · {formatBytes(fileInfo.sizeBytes)} · path only</span><button aria-label="Remove local file reference" onClick={() => { fileRequest.current++; setDroppedFile(null); setFileInfo(null); setPreparingFile(false); setFileError(null) }}><X size={11} /></button></div>}
              {preparingFile && <p className="companion-file-note" role="status">Checking the selected path is a readable file… <button type="button" onClick={() => { fileRequest.current++; setPreparingFile(false); setFileInfo(null); setDroppedFile(null) }}>Cancel</button></p>}
              {visibleError && <p className="companion-drop-error" role="alert" tabIndex={-1} onKeyDown={(event) => { if (event.key === 'Escape') { event.preventDefault(); dismissError() } }}><span>{visibleError}</span><button type="button" className="icon-btn" aria-label="Dismiss error" onClick={dismissError}><X size={10} /></button></p>}
              {dictating && dictationIsland}
              {usageTip && onDismissUsageTip && <UsageTip tip={usageTip} onDismiss={() => onDismissUsageTip(usageTip)} />}
              {agent && <CompanionFleetChip agent={agent} sessionId={realSession?.id ?? null} />}
              {realSession?.link?.movedTo && <div className="chip settled companion-moved" role="status"><MachineBadge name={realSession.link.movedTo.name} /><span>Running there. Read only here.</span></div>}
              {changesReady && realSession && <div className="chip settled companion-changes-ready" role="status"><button type="button" className="companion-changes-open" onClick={() => void openChangesInMainWindow(realSession.id).catch(() => undefined)}><GitCompare size={12} aria-hidden="true" /><span>Changes ready · {changedFiles} {changedFiles === 1 ? 'file' : 'files'}</span></button><button type="button" aria-label="Dismiss" onClick={() => setDismissedChanges(changesKey)}><X size={11} aria-hidden="true" /></button></div>}
              {queuedCount > 0 && <p className="companion-queue-note" role="status">{queuedCount} queued · sends when this turn ends</p>}
              {!sessionBusy && limitWaitingUntil(session, clock) && <p className="companion-queue-note" role="status">{name} is at its usage limit. A message goes out at {limitResetTime(limitWaitingUntil(session, clock) as string)}.</p>}
              <ReplyAnnotator container={chatLogRef} full={companionNotes.length >= MAX_ANNOTATIONS} onAdd={(note) => setCompanionNotes((current) => current.length >= MAX_ANNOTATIONS ? current : [...current, note])} />
              {sessionBusy && <p className="companion-queue-note" role="status">{companionDelivery.mode === 'steer' ? 'Steer now' : 'Queue after this turn'} · {oppositeKeys(sendShortcut)} sends the other way{deliveryNotice ? ` · ${deliveryNotice}` : ''}</p>}
              <form className="chat-bar companion-chat-composer" data-companion-no-drag="" onSubmit={(event) => void sendCompanionPrompt(event)}>
                <AnnotationTray annotations={companionNotes} onRemove={(index) => setCompanionNotes((current) => current.filter((_, position) => position !== index))} />
                {slashCommand && <SlashCommandChip command={slashCommand} onRemove={() => setSlashCommand(null)} />}
                {slash && companionSlashCandidates.length > 0 && <SlashMenu items={companionSlashCandidates} activeIndex={slash.index} onPick={pickCompanionSlash} onHover={(index) => setSlash((current) => current ? { ...current, index } : current)} />}
                <SuggestionTextarea ref={draftRef} className="chat-input" suggestion={suggestion} dismissSuggestion={dismissSuggestion} onAcceptSuggestion={setDraft} aria-label="Message agent" placeholder={!runtimeUsable(runtime) ? 'Coding agent unavailable · Open Settings to recover' : connected ? `Ask ${name}…` : 'Daemon disconnected'} value={draft} onFocus={() => setDraftFocus(draftKey, true)} onBlur={() => setDraftFocus(draftKey, false)} onChange={(event) => { const value = event.target.value; setDraft(value); const caret = event.target.selectionStart ?? value.length; const found = slashQuery(value, caret); setSlash(found ? { ...found, index: 0 } : null) }} onKeyDown={(event) => {
                  if (event.key === 'Backspace' && slashCommand && !draft) { event.preventDefault(); setSlashCommand(null); return }
                  if (slash && companionSlashCandidates.length) {
                    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') { event.preventDefault(); setSlash({ ...slash, index: (slash.index + (event.key === 'ArrowDown' ? 1 : companionSlashCandidates.length - 1)) % companionSlashCandidates.length }); return }
                    if (event.key === 'Enter' || event.key === 'Tab') { event.preventDefault(); pickCompanionSlash(companionSlashCandidates[Math.min(slash.index, companionSlashCandidates.length - 1)]); return }
                    if (event.key === 'Escape') { event.preventDefault(); setSlash(null); return }
                  }
                  const enter = composerEnterAction(event.nativeEvent, sendShortcut)
                  if (enter) { event.preventDefault(); void sendCompanionPrompt(event, enter === 'opposite') }
                }} disabled={!connected || !runtimeUsable(runtime) || !session || session.state === 'waiting_permission'} rows={1} />
                <div className="companion-composer-bar">
                <div className="companion-composer-start">
                  <StashMenu textOnly disabled={!connected} canStash={!!draft.trim()} onStash={async () => { await rpc('stash.add', { text: draft.trim(), agentId: agent?.id ?? null, sessionId: session && !isDraftSession(session) ? session.id : null, projectId: session && !isDraftSession(session) ? projectOfSession(session, projects)?.id ?? null : null }); setDraft(''); return true }} onRestored={(restored) => setDraft((current) => current.trim() ? `${current}\n\n${restored.text}` : restored.text)} onError={(message) => setDropError(message)} />
                  <button type="button" className="companion-attach" aria-label="Choose a local file" title="Choose a local file" onClick={() => void chooseCompanionFile()} disabled={!connected || !runtimeUsable(runtime) || !session || preparingFile}><Paperclip size={13} /></button>
                  {generatesImages && <button type="button" className="companion-attach" aria-label="Generate an image" title="Generate an image with the employee's own image tool" onClick={askForImage} disabled={!connected || !runtimeUsable(runtime) || !session}><Sparkles size={13} /></button>}
                  {agent && session && !isDraftSession(session) && onSessionUpdated && onError && <SessionExecutionControls session={session} agent={agent} provider={runtime?.provider} onSessionUpdated={onSessionUpdated} onError={onError} />}
                </div>
                <div className="companion-composer-end">
                {session && <ContextWindowIndicator used={session.contextUsed} size={session.contextSize} contextModel={session.contextModel} contextEstimated={session.contextEstimated} categories={session.contextCategories} model={contextModel} isNewConversation={(session.messages ?? []).length === 0} quota={contextQuota} />}
                {platform.nativeSpeech && speechEnabled && <DictationButton owner="companion" modelId={speechModel} autoStart={dictateOnOpen} onAutoStarted={() => setDictateOnOpen(false)} onFinal={(text) => setDraft((current) => (current ? `${current} ${text}` : text))} disabled={!connected || !runtimeUsable(runtime) || !session || sending || session.state === 'waiting_permission'} />}
                <button className="send-btn" type={stopsTurn ? 'button' : 'submit'} disabled={!session || sending || !runtimeUsable(runtime) || preparingFile || (!draft.trim() && !droppedFile && !sessionBusy && companionNotes.length === 0)} onClick={stopsTurn ? cancelCompanionTurn : undefined} aria-label={queuesPrompt ? companionDelivery.mode === 'steer' ? 'Steer now' : 'Queue message' : sessionBusy ? 'Cancel turn' : 'Send message'} title={queuesPrompt ? companionDelivery.mode === 'steer' ? 'Steer this turn now' : 'Send after this turn' : undefined}>{sending ? <LoaderCircle size={13} className="spinning" /> : stopsTurn ? <Square size={10} fill="currentColor" /> : <ArrowUp size={14} />}</button>
                </div>
                </div>
              </form>
            </div>
  </>
  const activityPane = <>
            <div className="list-head"><strong>Activity</strong><button className="link-btn" onClick={onOpenMain}>View conversation</button></div>
            {onSelectConversation && <CompanionConversationPicker agent={agent} sessions={sessions} projects={projects} current={session} onPick={onSelectConversation} />}
            <CompanionActivitySummary agents={agents} sessions={sessions} runtimes={runtimes} connected={connected} workingSince={workingSince} now={clock} onOpen={(sessionId) => { if (sessionId) onOpenSession?.(sessionId) }} />
            <CompanionFanoutSummary connected={connected} onOpen={(sessionId) => onOpenSession?.(sessionId)} />
            <CompanionTeamActivity agent={agent} agents={agents} sessions={sessions} onOpen={(sessionId) => onOpenSession?.(sessionId)} />
            <OutsideSessionPills sessions={outsideSessions} />
            <p className="cs-glance" title={`Reported tokens across all ${nouns}. Input ${inputTokens === null ? 'unknown' : inputTokens.toLocaleString()} · Output ${outputTokens === null ? 'unknown' : outputTokens.toLocaleString()}`}>All {nouns}: Tokens <b>{tokenGlance}</b></p>
            {activityDetails && (recentSteps.length ? <ActivitySteps items={recentSteps} /> : <p className="companion-empty">No commands, tools or file changes reported for this conversation.</p>)}
  </>
  const settingsPane = <>
            <div className="cset-body">
              <div className="cset-col" data-companion-no-drag="">
                <section className="cset-section" aria-labelledby="cset-sound">
                  <h3 id="cset-sound">Sound</h3>
                  <div className="cset-row">
                    <CompanionSettingCopy label="Companion sounds" hint="Short cues for replies and approvals." />
                    <button type="button" className={`switch ${soundsEnabled ? 'on' : ''}`} role="switch" aria-checked={soundsEnabled} aria-label="Companion sounds" onClick={toggleSounds} />
                  </div>
                  <div className="cset-row">
                    <CompanionSettingCopy label="Volume" hint="Applies to every companion cue. 0% is silent." />
                    <SoundVolumeSlider value={soundVolume} onChange={changeSoundVolume} onCommit={commitSoundVolume} />
                  </div>
                  <div className="cset-row">
                    <CompanionSettingCopy label="Focus mode" hint="No completion peeks or cues. Approvals and questions still show." />
                    <button type="button" className={`switch ${focusMode ? 'on' : ''}`} role="switch" aria-checked={focusMode} aria-label="Focus mode" onClick={toggleFocusMode} />
                  </div>
                </section>
                <section className="cset-section" aria-labelledby="cset-place">
                  <h3 id="cset-place">Placement</h3>
                  {!platform.windowPlacement && <p className="cset-note" role="note">On Wayland the companion cannot stay on top of other windows or remember where you put it: your desktop decides where it opens.</p>}
                  <div className="cset-row">
                    <CompanionSettingCopy label="Reset position" hint={startPosition === 'last' ? 'Forgets where this display last left the island.' : 'Returns to the bottom centre of this display.'} />
                    <button type="button" className="btn small secondary" aria-label="Reset companion position" onClick={resetPosition}>Reset</button>
                  </div>
                  <div className="cset-row">
                    <CompanionSettingCopy label="Size" hint="Drag an edge or corner of the companion to resize it. The size is remembered." />
                    <button type="button" className="btn small secondary" aria-label="Reset companion size" onClick={resetSize}>Reset</button>
                  </div>
                </section>
              </div>
              <div className="cset-col" data-companion-no-drag="">
                <section className="cset-section" aria-labelledby="cset-team">
                  <h3 id="cset-team">Teammates on the island</h3>
                  <CompanionTeammatesSetting agents={agents} sessions={sessions} runtimes={runtimes} connected={connected} focusedId={agent?.id ?? null} pinned={pinned} onPinnedChange={(ids) => { playCompanionCue('tick'); onPinnedChange?.(ids) }} />
                </section>
                <section className="cset-section" aria-labelledby="cset-remote">
                  <h3 id="cset-remote">Remote</h3>
                  <CompanionRemoteRow onOpenSettings={onOpenSettings} />
                </section>
              </div>
            </div>
            {soundError && <p className="companion-drop-error cset-error" role="alert">{soundError}</p>}
            <div className="cset-footer"><button type="button" className="btn primary" onClick={() => onOpenSettings()}>Open Retinue settings</button><button type="button" className="btn secondary" onClick={() => void setCompanionVisibility(false)}>Hide companion</button></div>
  </>
  // Every bot is listed; the bots chosen under "Teammates on the island" come first, after the CEO.
  const pinRank = (id: string) => { const at = pinned.indexOf(id); return at < 0 ? pinned.length : at }
  const roster = activeAgents(agents).filter((item) => !item.hidden)
    .map((item) => ({ item, state: blobState(item, sessions, runtimes, connected, permissionQueue), session: mainSessionFor(sessions, item.id) }))
    .sort((a, b) => (a.item.systemRole === 'manager' ? -1 : 0) - (b.item.systemRole === 'manager' ? -1 : 0) || pinRank(a.item.id) - pinRank(b.item.id) || (a.item.sortOrder ?? 0) - (b.item.sortOrder ?? 0))
  const confusedPane = <div className="island-card wash pink">
      <span className="card-bot">{focusBlob(62)}</span>
      <div className="card-stack"><div className="title">Too many hits at once.</div><div className="sub">Give me a sec — back to work in three seconds.</div></div>
    </div>
  const dropPane = <div className="island-card drop-card over">
      <span className="card-bot">{focusBlob(58)}</span>
      <div className="card-stack"><div className="title">Drop to hand this file to {name}</div><div className="drop-tags">{dragChips ? <><span>{dragChips.name}</span><span>{dragChips.type}</span><span>{dragChips.size}</span></> : <><span>Name</span><span>Type</span><span>Size</span></>}</div><div className="sub">Retinue checks the path only. It never reads file contents.</div></div>
    </div>
  const sidePane = !sideSession ? null : <div className="island-card chat-card companion-chat-view companion-side-view">
      <div className="companion-side-head" data-companion-no-drag="">
        <button type="button" className="icon-btn" aria-label="Back to the conversation" title="Back" onClick={() => setSideId(null)}><ChevronLeft size={13} /></button>
        <SideConversationHeader peer={agents.find((item) => item.id === sideSession.link?.peerAgentId)} peerName={agents.find((item) => item.id === sideSession.link?.peerAgentId)?.name ?? sideSession.link?.peerName ?? 'Teammate'} target={agents.find((item) => item.id === sideSession.agentId)} targetName={agents.find((item) => item.id === sideSession.agentId)?.name ?? 'Teammate'} topic={sideSession.link?.topic ?? sideSession.title ?? null} />
        <button type="button" className="icon-btn" aria-label="Open in Retinue" title="Open in Retinue" onClick={() => onOpenSession?.(sideSession.id)}><ArrowUpRight size={11} /></button>
      </div>
      <div className="chat-log companion-side-log" data-companion-no-drag="">
        {!Array.isArray(sideSession.messages) && <LoadingBlock label="Loading the conversation…" lines={3} variant="text" />}
        {(sideSession.messages ?? []).map((message, index) => <CompanionChatItem key={String(message.id ?? index)} message={message} agents={agents} currentSessionId={sideSession.id} onOpenSide={(sessionId) => { if (sessionId) openSide(sessionId) }} onOpenAgent={selectTeamBlob} />)}
        {Array.isArray(sideSession.messages) && sideSession.messages.length === 0 && <p className="companion-empty">No messages yet.</p>}
      </div>
    </div>
  const shell = <div className="companion-shell">
    <aside className="cs-roster" aria-label={`All ${nouns}`}>
      <div className="cs-brand" data-tauri-drag-region><span data-tauri-drag-region>Retinue</span><NeedsYouBadge count={waitingAgents.length} compact onOpen={openNextWaiting} /></div>
      {companionGrants.map((grant) => <OwnerComputerBar key={grant.sessionId} compact grant={grant} name={agents.find((item) => item.id === grant.agentId)?.name ?? 'An employee'} />)}
      <div className="cs-bots" data-companion-no-drag="">{roster.map(({ item, state, session: rowSession }, rowIndex) => {
        const focused = item.id === agent?.id
        return <button key={item.id} type="button" className={`cs-bot${focused ? ' on' : ''}${state === 'offline' ? ' offline' : ''}${state === 'waiting' ? ' state-waiting' : ''}`} aria-keyshortcuts={[rowIndex < 9 ? `Control+${rowIndex + 1}` : '', state === 'waiting' && roster.findIndex((entry) => entry.state === 'waiting') === rowIndex ? 'N' : ''].filter(Boolean).join(' ') || undefined} aria-current={focused || undefined} aria-label={`${item.name}${state === 'waiting' ? ', needs you' : state === 'working' ? ', working' : ''}`} onClick={() => { selectTeamBlob(item); openView('chat') }}>
          <BlobCanvas decorative color={agentColorHex(item.color)} size={hazeLook ? 16 : 24} mood={state === 'offline' ? 'offline' : hazeLook ? 'idle' : state === 'waiting' ? 'permission' : state === 'working' ? 'working' : 'idle'} look={agentLook(item)} label={item.name} />
          <span className="cs-bot-name">{item.name}</span>
          <SubbotCount agentId={item.id} />
          {state === 'waiting' ? <span className="cs-bot-meta needs">Needs you</span> : state === 'working' ? <span className="cs-bot-meta working">Working</span> : rowSession?.updatedAt ? <time className="cs-bot-meta">{shortTime(rowSession.updatedAt)}</time> : null}
        </button>
      })}<CompanionMachineBots /></div>
      <nav className="cs-foot" aria-label="Companion views" data-companion-no-drag="">
        <button type="button" className={view === 'chat' ? 'on' : ''} aria-label="Chat" title="Chat" onClick={() => openView('chat')}><MessageCircle size={14} /></button>
        <button type="button" className={view === 'activity' ? 'on' : ''} aria-label="Activity" title="Activity" onClick={() => openView('activity')}><Activity size={14} /></button>
        <button type="button" className={view === 'settings' ? 'on' : ''} aria-label="Settings" title="Settings" onClick={() => openView('settings')}><Settings2 size={14} /></button>
        <button type="button" className={soundsEnabled ? 'on' : ''} aria-label={soundsEnabled ? 'Mute companion sounds' : 'Enable companion sounds'} aria-pressed={soundsEnabled} title={soundsEnabled ? 'Mute sounds' : 'Enable sounds'} onClick={toggleSounds}>{soundsEnabled ? <Volume2 size={14} /> : <VolumeX size={14} />}</button>
      </nav>
    </aside>
    <section className="cs-main companion-content" aria-label={name}>
      <header className="cs-head" data-tauri-drag-region>
        {focusBlob(hazeLook ? 20 : 30)}
        <span className="cs-title" data-tauri-drag-region><b>{name}</b><small>{statusLine}</small></span>
        <ApprovalPill mode={approvalMode} compact />
        <span className="cs-head-actions" data-companion-no-drag="">
          <button type="button" aria-label="New conversation" title="New conversation" disabled={!canStart} onClick={(event) => { openView('chat'); onNewSession(event.currentTarget) }}><Plus size={14} /></button>
          <button type="button" aria-label="Open in Retinue" title="Open in Retinue" onClick={onOpenMain}><ArrowUpRight size={14} /></button>
          <button type="button" className="cs-larger" aria-label={large ? 'Restore size' : 'Make larger'} aria-pressed={large} title={large ? 'Restore size' : 'Make larger'} onClick={toggleLarge}>{large ? <Minimize2 size={14} /> : <Maximize2 size={14} />}</button>
          <button type="button" className="companion-collapse" aria-label="Collapse companion" title="Collapse" disabled={!!permission} onClick={toggleExpanded}><ChevronDown size={14} /></button>
        </span>
      </header>
      <ConnectionBanner state={connected ? 'connected' : 'disconnected'} attempts={reconnectAttempts} failed={reconnectFailed} onRetry={() => onRetryConnection?.()} />
      {!dragHintSeen && <div className="cs-hint" data-companion-no-drag=""><span className="companion-hint-pill" role="note" title="Drag me anywhere. Ctrl+Alt+B shows or hides me."><span>Drag me anywhere</span><button type="button" onClick={markDragHintSeen}>Got it</button></span></div>}
      <div className={`cs-body cs-${view}${permission ? ' has-permission' : ''}`} aria-hidden={mode !== 'home'} inert={mode !== 'home'}>
        {confused ? <div className="cs-state">{confusedPane}</div>
          : dropActive ? <div className="cs-state">{dropPane}</div>
          : view === 'activity' ? <div className="cs-activity">{activityPane}</div>
          : view === 'settings' ? <div className="cs-settings">{settingsPane}</div>
          : view === 'chat' && sideSession ? <div className="cs-side">{sidePane}</div>
          : <div className="cs-chat companion-chat-view">{conversationPicker}{chatPane}</div>}
        {permission && <div className="cs-permission" role="region" aria-label="Waiting for your answer">{permissionStack}</div>}
      </div>
    </section>
  </div>
  return <main className={`companion-root ${popIn ? 'pop-in' : ''}`} data-mode={mode} style={color ? { '--agent-accent': color } as React.CSSProperties : undefined} onMouseEnter={() => fsmRef.current?.mouseEntered()} onMouseLeave={() => fsmRef.current?.mouseLeft()}>
    {dictating && !chatShown && <div className="companion-listening">{dictationIsland}</div>}
    <div ref={capsuleRef} className={`companion-capsule island ${mode}`} data-tauri-drag-region>
      {mode === 'petit' ? <div className="companion-compact" data-tauri-drag-region>
        <button className="compact-bot" aria-label="Open companion home" onClick={() => fsmRef.current?.click()}>{focusBlob(40)}</button>
        {peekNames.length > 0
          ? <button type="button" className="companion-peek" aria-live="polite" aria-label={`${peekText(peekNames, nouns)} Open`} onClick={openPeek}><span className="companion-peek-text">{peekText(peekNames, nouns)}</span><span className="companion-peek-open">Open</span></button>
          : <button type="button" className="compact-copy" aria-label="Open companion home" onPointerDown={compactDrag.onPointerDown} onPointerMove={compactDrag.onPointerMove} onPointerUp={compactDrag.onPointerUp} onPointerCancel={compactDrag.onPointerCancel} onClick={() => { if (compactDrag.consumeDrag()) return; fsmRef.current?.click() }}><span className="compact-name"><strong>{name}</strong>{agent?.role?.trim() && <span className="companion-role">{agent.role.trim()}</span>}<ApprovalPill mode={approvalMode} compact /></span><span role="status" aria-live="polite" className={`compact-status ${shimmering ? 'shimmer' : ''}`}>{workingProject ? `${workingProject} · ${statusLine}` : statusLine}</span></button>}
        <NeedsYouBadge count={waitingAgents.length} compact onOpen={openNextWaiting} />
        {permission && <ShieldAlert className="companion-alert" size={15} aria-label="Approval required" />}
        {peers.length > 0 && <div className="mini-grid" role="img" aria-label={peerSummary} data-tauri-drag-region>{peers.map((item) => { const peerRuntime = runtimes.find((candidate) => candidate.id === item.runtimeId); const offline = !connected || !peerRuntime || ['offline', 'error', 'disconnected'].includes((peerRuntime.status ?? '').toLowerCase()); return <BlobCanvas key={item.id} color={agentColorHex(item.color)} size={15} mini mood={offline ? 'offline' : 'idle'} look={agentLook(item)} label={item.name} /> })}</div>}
        <button className="companion-collapse" aria-label="Expand companion" onClick={() => fsmRef.current?.click()}><ChevronUp size={14} /></button>
      </div> : <>{shell}<CompanionResizeHandles onStart={() => setLarge(false)} /></>}
    </div>
  </main>
}
