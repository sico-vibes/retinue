import { describeRun, isAutoContinue, noticeRuns } from './noticeGroups'
import { SHOW_THINKING_SETTING, lastSentence, thoughtsByTurn, type TurnThought } from './thinking'
import { Fragment, lazy, Suspense, useCallback, useContext, useMemo, useEffect, useLayoutEffect, useRef, useState, type ClipboardEvent as ReactClipboardEvent, type MouseEvent as ReactMouseEvent, type ReactNode } from 'react'
import { ProfessionalTabs } from './ProfessionalTabs'
import { currentWorkMode, localRemoteSidebar, setWorkMode, useWorkMode } from './workMode'
import { IconRegion } from './icons/IconRegion'
import { ICON_COLOR_KEY, ICON_PACK_KEY, ICON_PACK_NAV_KEY } from './icons/iconPackIds'
import { hydrateIconColor, hydrateIconPack } from './icons/iconPackState'
import { agentForProvider } from './ProfessionalSidebar'
import { Pencil, ArrowLeft, Users, LayoutList, ArrowDown, Download, Stethoscope, Cable, Clock, Split, SquareTerminal, ListChecks, ListPlus, ArrowUp, ArrowUpRight, ChevronDown, CircleAlert, ClipboardCopy, Code2, FileDown, FileCode2, FileText, FolderInput, FolderPlus, GitBranch, Hash, Import, Gauge, LoaderCircle, MoreHorizontal, PanelLeft, PanelLeftClose, PanelRight, Paperclip, Plus, RefreshCw, RotateCw, Settings2, Square, SquarePen, Terminal, X, BriefcaseBusiness } from 'lucide-react'
import { outsideSender } from './messageOrigin'
import { agentLook, SHAPE_LABELS, type BlobLook } from '../blob/look'
import { MAX_COMPANION_PEERS } from '../blob/companionLayout'
import { BlobCanvas, type BlobMood } from '../blob/BlobCanvas'
import { setAccentColor, setThemeStyle, themeStyle } from '../blob/retinue'
import { PixelClouds } from './PixelClouds'
import { AppWallpaper } from './AppWallpaper'
import { applyFonts, applyHeadingFont } from './fonts'
import { disposeCompanionAudio, playCompanionCue } from '../blob/soundCues'
import { buildConversationItems, groupConversationActivity, isSubagentItem, latestTurnStop, turnStopCopy, type ConversationItem, type GroupedConversationItem } from './conversation'
import { deriveCompanionStatus } from './companionStatus'
import type { AutomationInput } from './SchedulesView'
import type { DaemonSchedule } from './automationSchedule'
import { previewSchedule } from './schedulePreview'
import { isPendingPermissionLive, nextPermissionDeadline, selectPendingPermission } from './permissionSelection'
import { ApprovalCard, type ApprovalStep, type PermissionReplyOptions } from './ApprovalCard'
import { requestPauseAll } from './trayActions'
import { PAUSE_ALL_SETTINGS, PausedBanner } from './PausedBanner'
import { AutoApproveNotice, markAutoApproveTold } from './AutoApproveNotice'
import { QuitDialog } from './QuitDialog'
import { SuggestionTextarea } from './SuggestionTextarea'
import { FOLLOW_UP_SETTING, useSessionSuggestion } from './sessionSuggestions'
import { applyEvent, formatUnknownSafe, isPermissionReplyAllowed, labelize, isAutomation, normalizeQueueState, type Agent, type AutomationRun, type BackgroundWork, type ImportContinueResult, type QueuedPrompt, type ChatMessage, type ConnectionState, type DaemonEvent, type PermissionRequest, type Project, type Runtime, type Session, type Snapshot } from '../types'
import { agentColorHex } from './agentColor'
import { useEmployeeLight } from './employeeLight'
import type { TeamTab } from './TeamPage'
import { announceMembersChanged } from './projectMembers'
import { proposalSiblings } from './proposalGroups'
import { TeamSidebar, type TeamSidebarActions } from './TeamSidebar'
import { RuntimeProblemMarker } from './RuntimeProblemMarker'
import { AutoRetryNotice, ContextResetDivider, NoticeRunDivider, CreatedBotChip, HandoffDialog, DelegationChip, MentionPicker, MiniBlob, PlanCard, ProjectPicker, QuestionCard, ReplyChip, SideConversationHeader, UpdateChip, UsageLimitNotice, backgroundWorkText, mentionMatches } from './TeamMessages'
import { FailureLine, type FailureWays } from './FailureLine'
import { ProblemLine } from './ProblemLine'
import { WorkspaceNav, type WorkspacePlace } from './kits/workspace/WorkspaceNav'
import { useThemePacks } from './themePacks'
import { setDraft as setStoredDraft } from './draftStore'
import { ProposalCard } from './ProposalCard'
import { HireNoticeChip } from './ProposalNoticeChip'
import { ManagerSetupCard } from './ManagerSetupCard'
import { DRAFT_SESSION_PREFIX, draftSessionFor, isDraftSession, managerOf } from './teamSelectors'
import { PhotoOwnersContext, photoOwners } from './photoOwners'
import { flushSync } from 'react-dom'
import { LOAD_EARLIER_WITHIN, TRANSCRIPT_PAGE, onTranscriptShowAll, transcriptElement, transcriptOldestMessageId, transcriptWindowStart } from './transcriptWindow'
import { SESSION_PAGE_LIMIT, holdsMoreThan, keepLoadedTranscripts, mergeSessionMessages, mergeSessionPage, mergeSessionRows, releaseOldTranscripts } from './sessionPaging'
import { ActivitySummaryLine, ImageMakingCards, activityTitle, detailOf, isMakingImage } from './ActivityDetails'
import { ThoughtDisclosure } from './ThoughtDisclosure'
import { eventSessionId, noteSessionActivity } from './sessionActivity'
import { QUIET_AFTER_MS, quietFor, quietLine, useQuietSince } from './turnQuiet'
import { stopTurn } from './turnStop'
import { applyReplay, readReplay } from './replay'
import { busyDelivery, busySendMode, BUSY_SEND_SETTING, newClientMessageId, sendWithDelivery, steerRuntimeId, useSteerAvailable, type BusySendMode } from './busySend'
import { fetchCached, invalidateCatalog, useCachedRpc } from './catalogCache'
import { HIDDEN_MODELS_SETTING, ModelVisibilityContext, parseHiddenModels, type HiddenModels } from './modelVisibility'
import { ConversationsPanel, type ProjectActions } from './ConversationsPanel'
import { SessionRail } from './SessionRail'
import { PullRequestDialog } from './PullRequestDialog'
import { FailedNotice, failedNoticeParts } from './FailedNotice'
import type { CommandTabsProps } from './CommandSurface'
import { ProjectSearchDialog, useFileMatches, type FileMatch, type SearchTarget } from './ProjectSearch'
import { useOpenChangesRequests } from './changesChannel'
import { useTasks } from './useTasks'
import { FirstTasks, ProjectSuggestions } from './ProjectSuggestions'
import { MachineGroups, useOpenMachineBotRequests } from './MachineBots'
import { useMachines, type Machine, type MachineBot } from './machines'
import { SubbotComposer, SubbotFleet } from './SubbotViews'
import { SecretRequests } from './SecretsPage'
import { DiffBody, DiffModeSwitch, useDiffMode } from './DiffBody'
import { pullRequestPrompt, type RepositoryState } from './sessionRepository'
import { WorkingBotsPanel } from './WorkingBotsPanel'
import { DelegationGroup } from './DelegationGroup'
import { RuntimesContext, providerNameOf, usePeerIdentity } from './peerIdentity'
import { rememberRemoteTab } from './ProfessionalTabs'
import { ProSidebarResize } from './ProSidebarResize'
import { buildDelegationRows, delegationRuns, newestNoticeBySide, useDelegations } from './delegations'
import { ChangeBanner, ContextTip } from './ChangeBanner'
import { conversationPlaceName, conversationsToLoad, hashQuery, HYDRATE_AT_ONCE, isEmptyConversation, isSideSession, isWaitingDelegation, leaveProjectStep, sideTopic, mainSessionFor, mentionQuery, projectMatches, projectNamedInText, projectOfSession, splitMentions, splitReferences } from './teamSelectors'
import { effectiveApprovalMode } from '../approvalContract'
import type { ExecutionSendGate } from '../executionContract'
import { parseExecSnapshot } from '../executionContract'
import { friendlyErrorText, queueErrorText } from './errorCopy'
import { changedFields, createDraft, createParams, daemonCodeOf, draftFromAgent, teamParams, duplicateParams, executionFromAgent, isAgentDirty, messageForDaemonCode, summarizeChanges, updateParams, validateAgentDraft, type AgentDraft } from './agentForm'
import { activeAgents, agentSessions, agentsForRuntime, duplicateAgentName, legacySessions, nextAgentAfterArchive, placeAgentOrder, projectGroups, reorderAgentInProject, runtimeUsable, sessionDisplayTitle, sessionSelectionTarget } from './rosterSelectors'
import { conversationHtml } from './conversationHtml'
import { conversationMarkdown } from './conversationMarkdown'
import { parseSharedBlob, type SharedBlob } from './blobShare'
import { ApprovalPill } from './approvalUi'
import { ConfirmDialog } from './ConfirmDialog'
import { DictationButton } from './DictationButton'
import { configureDictation, DEFAULT_SPEECH_MODEL_ID, normalizeEngineChoice, setDictationEnginePrefs } from './dictation'
import { ArchivedBots } from './ArchivedBots'
import type { SettingsPageId } from './SettingsSheet'
import { ProfileMenu, readProfileName, saveProfileName, syncProfileName } from './ProfileMenu'
import { emptyPins, readPins, toggleFavorite, writePins, type SidebarPins } from './sidebarPins'
import { ProviderLogo, RuntimeMark } from './providerBrand'
import { useClock } from './useClock'
import { useDialogAccessibility, useDialogEntered } from './dialogFocus'
import { initialiseSeen, isUnread, markSeen, unreadNeedsApproval, type SeenSessions } from './sessionSeen'
import { describeAsk, notificationAllowed, notificationForTransition } from './notificationTransitions'
import { MUTED_PROJECTS_SETTING, isProjectMuted, muteUntil, normalizeMutedProjects, withMute, type MuteChoice, type MutedProjects } from './projectMute'
import { presentedSessionState } from './sessionOutcome'
import { flashMainWindow, sendDesktopNotification } from '../desktopIntegrations'
import { invokeNative, listenNative } from '../transport/nativeBridge'
import { usePlatform } from '../transport/platform'
import { DEFAULT_EXPERIMENTS, EXPERIMENTS, filesUnderReply, waitingBlobCount, type ExperimentName } from './experiments'
import { ChangeReview } from './ChangeReview'
import { MessageSearch, ShortcutSheet, UndoToasts, type MessageSearchResult } from './ExperimentalFeatures'
import { openSafeLink } from './openSafeLink'
import { markWhatsNewSeen, readSeenVersion, releaseNotes, shouldShowWhatsNew, WhatsNewDialog } from './WhatsNew'
import { DiagnosticsDialog } from './DiagnosticsDialog'
import { ProjectSettingsDialog } from './ProjectSettingsDialog'
import type { ConversationNavigation } from './sidebarOrder'
import { mainComposerEnterAction, keysFor, normalizeBindings, normalizeSendShortcut, mainOppositeKeys, useShortcutActions, type SendShortcut, type ShortcutBindings } from './shortcuts'
import { NewProjectDialog } from './NewProjectDialog'
import { StaffProjectDialog } from './StaffProjectDialog'
import { StashMenu, type RestoredDraft } from './PromptStash'
import { AnnotationTray, MAX_ANNOTATIONS, MessageAnnotations, ReplyAnnotator, type ReplyAnnotation } from './ReplyAnnotations'
import { limitResetTime, limitWaitingUntil } from './usageLimitSend'
import { appVersion } from '../appRelease'
import { ConnectionBanner } from './ConnectionBanner'
import { ErrorBoundary } from './ErrorBoundary'
import { followsBottom, gapBelow } from './chatScroll'
import { recallPrompt, sentPrompts } from './promptHistory'
import { pastedSecret } from './pastedSecret'
import { FindBar } from './FindBar'
import { PullRequestNotice } from './PullRequestNotice'
import { FoldedText, isLongMessage } from './FoldedText'
import { InterruptedStrip } from './InterruptedStrip'
import { turnActivityFor } from './turnIndicators'
import { removeUndoToast, useUndoToasts, useUndoable } from './undo'
import { messageExcerpt, MessageActions, MessageContextMenu, MessageReactionBadges, originalMessageText, ReplyContextStrip, type ReplyTarget } from './MessageActions'
import { UsageTip } from './UsageTip'
import { appendUsageTipDismissal, parseUsageTipDismissals, selectUsageTip, type UsageTip as UsageTipModel, type UsageTipDismissal } from './usageTips'
import { setApprovalBadge } from '../tauri'
import { QuickSwitcher } from './QuickSwitcher'
import { useQuickSwitcherShortcut } from './useQuickSwitcherShortcut'
import { LaunchBackdrop } from './LaunchBackdrop'
import { LaunchWarnings } from './LaunchWarnings'
import { discoveryResultText, useRuntimeDiscovery, runtimeIsOff } from './runtimeDiscovery'
import { LAUNCH_OVERALL_TIMEOUT_REASON, LAUNCH_TIMEOUTS, launchWarningsFor, openLaunchProblems, runLaunchChecks, runtimeAuthSummary, throwIfLaunchAborted, type LaunchCheck } from './launchChecks'
import { providerBrand } from './providerBrand'
import { applyAppearance, applySurfaceAppearance, normalizeAccent, normalizeThemeStyle, type TextSizeChoice, type ThemeChoice } from './appearance'
import { hydrateDensity, hydrateHints, hydrateTour } from './uiPrefs'
import { recordInstructionVersion } from './instructionHistory'
import { SessionExecutionControls } from './SessionExecutionControls'
import { composerMaxHeight, useAutosizeTextarea } from './useAutosize'
import { getDraft, holdDraft, releaseDraft, restoreDraft, returnToDraft, setDraft as saveDraft, setDraftFocus, useDraft } from './draftStore'
import { ContextWindowIndicator } from './ContextWindowIndicator'
import { planProgress, planSteps } from './planProgress'
import { SidebarUsage } from './SidebarUsage'
import { UpdatePill } from './CliUpdatesNotice'
import type { QuotaAccount } from './quotaModel'
import { countInstallAffectedSessions } from '../updatesContract'
import { RemoteChip } from './RemoteChip'
import { TourHost } from './tour/TourHost'
import { ContextualHints } from './tour/ContextualHints'
import { startTour } from './tour/startTour'
import { ComposerStatus } from './PromptQueue'
import type { LimitLine } from './LimitLine'
import { LanesMenu } from './LanesMenu'
import { AttachMenu, AttachmentTray, MAX_COMPOSER_ATTACHMENTS, MessageAttachments, PermissionModeControl, prepareImageBytes, sessionApprovalMode, type ComposerAttachment } from './ComposerControls'
import { WorkingMark } from './WorkingMark'
import { doingNowFor, workingLine } from './doingNow'
import { workingSince } from './workTimer'
import { ProjectsContext, splitProjectTags } from './projectMentions'
import { ProjectIcon } from './ProjectIcon'
import { ImportedBar } from './ImportedBar'
import { OwnerComputerBar, useOwnerGrants } from './OwnerComputer'
import { LivePlanLine, TurnPlan, liveStepFor, planOf, type LivePlan } from './TurnPlan'
import { BrandLockup } from './BrandLockup'
import { approvalChoices, composerApprovalChoice, isStrayApprovalKey, isWriting } from './approvalKeys'
import { isComposerGap } from './composerGap'
import { GeneratedImage, generatedImageMeta, imagePromptFrom, type GeneratedImageMeta } from './GeneratedImage'
import { ConversationOutline, outlineItemsFromMessages } from './ConversationOutline'
import { SlashCommandChip, SlashMenu } from './SlashMenu'
import { commandMessage, leadingCommand, requestExecutionPicker, slashItems, slashQuery, type SlashCommand, type SlashItem } from './slashCommands'
import { SafeMarkdown, SafeMarkdownInline } from './SafeMarkdown'
import { isPreviewablePath, setMediaScope } from './mediaScope'
import { LazyMediaPreview as MediaPreview } from './LazyMedia'
import { DocumentPane, useDocumentPanelSlot } from './DocumentPane'
import { useOpenDocument } from './documentStore'
import { VaultUseRequests } from './VaultUseRequests'
import { setActivityProvider } from './liveOutput'
import { TerminalDock, type WatchToolRequest } from './TerminalDock'
import type { LiveToolTarget } from './LiveToolView'
import { NeedsYouBell } from './NeedsYou'
import { ChatBackgroundLayer } from './ChatBackground'
import { HazeSkyClock } from './sky/HomeSky'
import { usePicturePalette } from './picturePaletteApply'
import { FileReferenceChip } from './FileReferenceChip'
import { fileReferenceText, splitFileReferences, type LocalFileRef } from './fileReference'
import { parseUnifiedDiff } from './diffParser'
import type { QuickSwitcherItem } from './quickSwitcherModel'
import { entityNoun, useEntityNoun } from './vocabulary'
import { setRuntimeProviders } from '../blob/haze/runtimeRegistry'
import { ensureDaemon, selectBackupExportPath, writeBackupExport, fetchSnapshot, getActiveRuntime, getActiveSession, inDesktop, inspectLocalFile, stagePromptFile, listenForActiveRuntime, listenForActiveSession, listenForDaemonConnection, listenForDaemonEvents, listenForOpenSettings, openInEditor, openProjectFolder, previewMode, quitRetinue, readBlobImport, readClipboardImage, refreshTrayMenu, resolveProjectFile, revealInExplorer, rpc, selectBlobImportPath, selectLocalFile, selectMarkdownExportPath, setActiveRuntime, setActiveSession, setCompanionVisibility, showMainSettings, showMainWindow, stagePromptAttachment, startDaemonEventStream, writeMarkdownExport } from '../tauri'
import { hydrateCorners } from './corners'
import { useAgentNotices } from './agentNotices'
import { DeskSidebar } from './desk/DeskSidebar'
import { toggleDeskFold, useDeskFold } from './desk/deskState'
import { hydrateWindowLayout, useWindowLayout } from './desk/layoutPref'
import { NowBar } from './desk/NowBar'
import { Button, toast, Toasts } from './parts'
import { hydrateActiveThemePack, hydrateThemePacks } from './themePacks'
import { hydrateMotion } from './motionPrefs'
import { hydrateThinkingLoaderPool, hydrateThinkingLoaders } from './thinkingPrefs'
import { formatBytes, messageOf } from './appText'
import { GroupView } from './groups/GroupView'
import { GroupTurnCard } from './groups/GroupTurnCard'
import { CreateGroupDialog, GroupsSection } from './groups/GroupsSection'
import { useGroups } from './groups/useGroups'
import { useFloatingPanel } from './floatingPanel'
import { useSteadyText } from './steadyText'
import { AgentOfflineStrip } from './AgentOfflineStrip'
import { ConversationStatusLine } from './ConversationStatusLine'
import { LoadingBlock, Skeleton } from './Skeleton'
import { scrollMotion, useReducedMotion } from './reducedMotion'

// Screens opened from a menu load on first use, keeping them out of the start-up bundle;
// the app preloads them once it is idle, so the first open does not wait.
const loadSettingsSheet = () => import('./SettingsSheet')
const loadSchedulesView = () => import('./SchedulesView')
const loadAnalyticsView = () => import('./AnalyticsView')
const loadImportDialog = () => import('./ImportDialog')
const loadTeamPage = () => import('./TeamPage')
const loadTasksView = () => import('./TasksView')
const loadFanoutCompare = () => import('./FanoutCompare')
const loadBlobPage = () => import('./BlobPage')
const loadChangesView = () => import('./ChangesView')
const loadMachineConversation = () => import('./MachineConversation')
const loadMachineRemote = () => import('./MachineRemote')
const loadFirstRunOnboarding = () => import('./FirstRunOnboarding')
const loadLaunchIntro = () => import('./LaunchIntro')
const loadCompanion = () => import('./Companion')
const SettingsSheet = lazy(() => loadSettingsSheet().then((module) => ({ default: module.SettingsSheet })))
const SchedulesView = lazy(() => loadSchedulesView().then((module) => ({ default: module.SchedulesView })))
const AnalyticsView = lazy(() => loadAnalyticsView().then((module) => ({ default: module.AnalyticsView })))
const ImportDialog = lazy(() => loadImportDialog().then((module) => ({ default: module.ImportDialog })))
/** One shared empty list, so a page's memo does not see a new one each render. */
const NO_PERMISSIONS: readonly PermissionRequest[] = []
const TeamPage = lazy(() => loadTeamPage().then((module) => ({ default: module.TeamPage })))
const TasksView = lazy(() => loadTasksView().then((module) => ({ default: module.TasksView })))
const CompareView = lazy(() => loadFanoutCompare().then((module) => ({ default: module.CompareView })))
const FanoutDialog = lazy(() => loadFanoutCompare().then((module) => ({ default: module.FanoutDialog })))
const BlobPage = lazy(() => loadBlobPage().then((module) => ({ default: module.BlobPage })))
const ChangesView = lazy(() => loadChangesView().then((module) => ({ default: module.ChangesView })))
const MachineConversation = lazy(() => loadMachineConversation().then((module) => ({ default: module.MachineConversation })))
const MovedBar = lazy(() => loadMachineConversation().then((module) => ({ default: module.MovedBar })))
const ManageMachine = lazy(() => loadMachineRemote().then((module) => ({ default: module.ManageMachine })))
const NewProjectOnMachine = lazy(() => loadMachineRemote().then((module) => ({ default: module.NewProjectOnMachine })))
const FirstRunOnboarding = lazy(() => loadFirstRunOnboarding().then((module) => ({ default: module.FirstRunOnboarding })))
const LaunchIntro = lazy(() => loadLaunchIntro().then((module) => ({ default: module.LaunchIntro })))
const AgentInstallDialog = lazy(() => import('./AgentInstall').then((module) => ({ default: module.AgentInstallDialog })))
const FIRST_CODING_AGENTS = ['claude', 'codex', 'opencode'] as const
const Companion = lazy(() => loadCompanion().then((module) => ({ default: module.Companion })))
/** Holds the conversation pane while a page's chunk arrives, so the columns do not move. */
const pageFallback = <div className="page-loading" aria-busy="true"><Skeleton className="page-loading-head" /><LoadingBlock label="Opening the page" /></div>
/** The smooth scroll after Send; the list is not pinned while it runs. */
const SEND_SCROLL_MS = 260
const PAGE_TITLES: Record<string, string> = { team: 'Team', comparisons: 'Comparisons', tasks: 'Tasks', schedules: 'Schedules', usage: 'Usage' }
function preloadMenuScreens() {
  const load = () => { void Promise.all([loadSettingsSheet(), loadSchedulesView(), loadAnalyticsView(), loadImportDialog(), loadTeamPage(), loadTasksView(), loadFanoutCompare(), loadBlobPage()]).catch(() => undefined) }
  if (typeof window.requestIdleCallback === 'function') window.requestIdleCallback(load, { timeout: 4000 })
  else window.setTimeout(load, 1500)
}

type AppliedModelState = { sessionId: string; model: string | null; hasSnapshot: boolean; loading: boolean }
type MessageMenuTarget = { x: number; y: number; sessionId: string; messageId: string; text: string; latest: boolean; first: boolean; references: NonNullable<ChatMessage['references']>; attachments: Array<{ name: string; path: string }>; replyTo: ReplyTarget | null }

function cachedFont(key: string) { try { return localStorage.getItem(key) ?? '' } catch { return '' } }

/**
 * `try { work } finally { after }`, kept outside the components: React Compiler cannot compile a
 * component that contains a `finally` block, and App must compile so a keystroke or a streamed
 * chunk does not re-render every row (21 November 2026, docs/research/performance-2026-11.md).
 */
async function withFinally<T>(work: () => Promise<T>, after: () => void): Promise<T> {
  try { return await work() } finally { after() }
}

/** "Back to the latest message" shows past 360px from the bottom and hides only under 72px,
 * so scrolling around one threshold never makes it blink (issue #14). */
export function jumpLatestShown(shown: boolean, gap: number): boolean {
  if (gap > 360) return true
  if (gap < 72) return false
  return shown
}

export function App() {
  const companion = new URLSearchParams(location.search).has('companion')
  useEffect(() => { void applyFonts(cachedFont('retinue.font'), cachedFont('retinue.monoFont'), themeStyle()) }, [])
  // Haze wears the chat background picture's colours when the owner asks (owner, 16 November 2026).
  usePicturePalette(!companion)
  // Project files open in a panel beside the chat, not a dialog (owner, 16 November 2026).
  useDocumentPanelSlot(!companion)
  const openDoc = useOpenDocument()
  const [docExpanded, setDocExpanded] = useState(false)
  useEffect(() => { if (!openDoc) setDocExpanded(false) }, [openDoc])
  const noun = useEntityNoun()
  const Noun = useEntityNoun({ capital: true })
  const platform = usePlatform()
  useEffect(() => {
    document.documentElement.classList.toggle('companion-surface', companion)
    return () => document.documentElement.classList.remove('companion-surface')
  }, [companion])
  useEffect(() => () => { if (companion) disposeCompanionAudio() }, [companion])
  useEffect(() => { if (!companion) preloadMenuScreens() }, [companion])
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null)
  /** Off by default: the plan-usage bar along the bottom. */
  // Cached per window so the bar is in place on the first frame instead of
  // arriving with the setting and pushing a border in (8 November 2026).
  const [usageBarEnabled, setUsageBarEnabled] = useState(() => { try { return localStorage.getItem('retinue.usageBar') !== '0' } catch { return true } })
  useEffect(() => { try { localStorage.setItem('retinue.usageBar', usageBarEnabled ? '1' : '0') } catch { /* the cache only avoids a jump */ } }, [usageBarEnabled])
  const [claudeWorkflowsEnabled, setClaudeWorkflowsEnabled] = useState(true)
  /** Separate from the bottom usage bar. */
  const [usageTipsEnabled, setUsageTipsEnabled] = useState(false)
  const [ceoSetupSignal, setCeoSetupSignal] = useState(0)
  const [usageTipDismissals, setUsageTipDismissals] = useState<UsageTipDismissal[]>([])
  const usageTipDismissalsRef = useRef(usageTipDismissals)
  usageTipDismissalsRef.current = usageTipDismissals
  /** Off by default: each turn's commands, tools and edits as one expandable line. */
  const [activityDetails, setActivityDetails] = useState(false)
  // Owner, 14 December 2026: folded runs of status notes the owner opened, by the run's first row.
  const [openNoticeRuns, setOpenNoticeRuns] = useState<ReadonlySet<string>>(() => new Set())
  const [busyMode, setBusyMode] = useState<BusySendMode>('steer')
  const [sendShortcut, setSendShortcut] = useState<SendShortcut>('enter')
  const [shortcutBindings, setShortcutBindings] = useState<ShortcutBindings>({})
  const [projectSettings, setProjectSettings] = useState<Project | null>(null)
  const [steerRevision, setSteerRevision] = useState(0)
  const [queueFeedback, setQueueFeedback] = useState<Record<string, { pending?: boolean; resuming?: boolean; error?: string; waitingIds?: string[]; unchecked?: boolean }>>({})
  const queueActions = useRef(new Set<string>())
  const [deliveryNotice, setDeliveryNotice] = useState<string | null>(null)
  /** Companion preferences: chat height and the teammates kept on the island. */
  const [companionPinned, setCompanionPinned] = useState<string[]>([])
  /** Speech: dictation can be switched off entirely, and uses the chosen downloaded model. */
  const [speechEnabled, setSpeechEnabled] = useState(true)
  const [speechModel, setSpeechModel] = useState(DEFAULT_SPEECH_MODEL_ID)
  const [windowSettingsLoaded, setWindowSettingsLoaded] = useState(false)
  const [hiddenModels, setHiddenModels] = useState<HiddenModels | null>(null)
  const modelVisibilityRevision = useRef(0)
  const lastModelVisibility = useRef<string | null>(null)
  const applyHiddenModels = useCallback((value: unknown) => {
    modelVisibilityRevision.current += 1
    const next = parseHiddenModels(value)
    const serialized = JSON.stringify(next)
    if (lastModelVisibility.current === serialized) return
    if (lastModelVisibility.current !== null) invalidateCatalog(undefined, 'runtime.models')
    lastModelVisibility.current = serialized
    setHiddenModels(next)
  }, [])
  const saveHiddenModels = async (value: string) => {
    const revision = modelVisibilityRevision.current
    await rpc('settings.set', { key: HIDDEN_MODELS_SETTING, value })
    // Older daemons can save the value without publishing settings.changed.
    if (modelVisibilityRevision.current === revision) applyHiddenModels(value)
  }
  /** Off by default: each blob's runtime logo beside its name. */
  const [runtimeLogos, setRuntimeLogos] = useState(false)
  const [experiments, setExperiments] = useState(DEFAULT_EXPERIMENTS)
  const [shortcutsOpen, setShortcutsOpen] = useState(false)
  // What's new opens once by itself when the app has moved to a newer version.
  const [whatsNewOpen, setWhatsNewOpen] = useState(() => !companion && shouldShowWhatsNew(readSeenVersion(), appVersion, releaseNotes()))
  // Read before the line below writes it: without a version, this is a new installation.
  const [ranBefore] = useState(() => !companion && readSeenVersion() !== null)
  useEffect(() => { if (!companion && !ranBefore) markAutoApproveTold() }, [companion, ranBefore])
  useEffect(() => { if (!companion && (!readSeenVersion() || whatsNewOpen)) markWhatsNewSeen() }, [companion, whatsNewOpen])
  // FIX39 P12: the Export diagnostics dialog, from the Help group.
  const [diagnosticsOpen, setDiagnosticsOpen] = useState(false)
  const [messageSearchOpen, setMessageSearchOpen] = useState(false)
  const [messageMenu, setMessageMenu] = useState<MessageMenuTarget | null>(null)
  const messageMenuAnchor = useRef<HTMLElement | null>(null)
  const [searchTarget, setSearchTarget] = useState<MessageSearchResult | null>(null)
  const [findIn, setFindIn] = useState<string | null>(null)
  const [stopTarget, setStopTarget] = useState<{ sessionId: string } | null>(null)
  const [reviewDismissals, setReviewDismissals] = useState<Record<string, string[]>>({})
  const [revertTarget, setRevertTarget] = useState<{ sessionId: string; edits: Record<string, unknown>[]; label: string } | null>(null)
  const undoToasts = useUndoToasts()
  const changeExperiment = useCallback((name: ExperimentName, enabled: boolean) => setExperiments((current) => ({ ...current, [name]: enabled })), [])
  /** True once the daemon has sent `appearance.style`, retiring the legacy retinue switch. */
  const [followUpSuggestions, setFollowUpSuggestions] = useState(true)
  // The thinking line (28 November 2026): off until the owner turns it on.
  const [showThinking, setShowThinking] = useState(false)
  const applyWindowSetting = useCallback((key: string, value: unknown) => {
    if (key === HIDDEN_MODELS_SETTING) { applyHiddenModels(value); return }
    if (key === FOLLOW_UP_SETTING) { setFollowUpSuggestions(value !== false); return }
    if (key === SHOW_THINKING_SETTING) { setShowThinking(value === true); return }
    if (key === 'composer.sendShortcut') { setSendShortcut(normalizeSendShortcut(value)); return }
    if (key === 'shortcuts.bindings') { setShortcutBindings(normalizeBindings(value)); return }
    if (key === BUSY_SEND_SETTING) { setBusyMode(busySendMode(value)); return }
    if (key === 'exec_gate.codex.steer') { setSteerRevision(v => v + 1); return }
    const experiment = EXPERIMENTS.find(({ name }) => key === `experimental.${name}`)
    if (experiment) { changeExperiment(experiment.name, typeof value === 'boolean' ? value : DEFAULT_EXPERIMENTS[experiment.name]); return }
    // The usage bar (the sidebar's usage line) is on unless turned off.
    if (key === 'experimental.usageBar') setUsageBarEnabled(value !== false)
    if (key === 'automations.paused') { setSchedulesPaused(value === true); return }
    if (key === 'task.globalPaused') { setTasksPaused(value === true); return }
    if (key === 'power.keepAwake') { setKeepAwakeEnabled(value === true); return }
    if (key === 'speech.engine') { setDictationEnginePrefs({ engine: normalizeEngineChoice(value) }); return }
    if (key === 'speech.cloud.consent') { setDictationEnginePrefs({ consent: value === true }); return }
    if (key === 'claude.enableWorkflows') setClaudeWorkflowsEnabled(value !== false)
    else if (key === 'experimental.usageTips') setUsageTipsEnabled(value === true)
    else if (key === 'experimental.usageTipDismissals') {
      const parsed = parseUsageTipDismissals(value)
      usageTipDismissalsRef.current = parsed
      setUsageTipDismissals(parsed)
    }
    else if (key === 'experimental.activityDetails') setActivityDetails(value === true)
    else if (key === 'companion.pinnedBlobs') setCompanionPinned(Array.isArray(value) ? value.filter((id): id is string => typeof id === 'string').slice(0, MAX_COMPANION_PEERS) : [])
    else if (key === 'speech.enabled') setSpeechEnabled(value !== false)
    else if (key === 'speech.model') setSpeechModel(typeof value === 'string' && value ? value : DEFAULT_SPEECH_MODEL_ID)
    else if (key === 'experimental.runtimeLogos') setRuntimeLogos(value === true)
    else if (key === 'appearance.style') { if (typeof value === 'string') { const style = normalizeThemeStyle(value); setThemeStyle(style); void applyFonts(cachedFont('retinue.font'), cachedFont('retinue.monoFont'), style) } }
    else if (key === 'appearance.accent') setAccentColor(normalizeAccent(value))
    else if (key === 'appearance.font' || key === 'appearance.monoFont') { try { localStorage.setItem(key === 'appearance.font' ? 'retinue.font' : 'retinue.monoFont', typeof value === 'string' ? value : '') } catch {}; void applyFonts(cachedFont('retinue.font'), cachedFont('retinue.monoFont'), themeStyle()) }
    else if (key === 'appearance.density') hydrateDensity(value)
    else if (key === 'appearance.corners') hydrateCorners(value)
    else if (key === 'appearance.layout') hydrateWindowLayout(value)
    else if (key === 'appearance.themes') hydrateThemePacks(value)
    else if (key === 'appearance.themePack') hydrateActiveThemePack(value)
    else if (key === 'appearance.motion') hydrateMotion(value)
    else if (key === 'appearance.thinkingLoaders') hydrateThinkingLoaders(value)
    else if (key === 'appearance.thinkingLoaderPool') hydrateThinkingLoaderPool(value)
    else if (key === ICON_PACK_KEY || key === ICON_PACK_NAV_KEY) hydrateIconPack(key, value)
    else if (key === ICON_COLOR_KEY) hydrateIconColor(value)
    else if (key === 'appearance.headingFont') { try { localStorage.setItem('retinue.headingFont', typeof value === 'string' ? value : '') } catch {}; void applyHeadingFont(typeof value === 'string' ? value : '') }
    else if (key === 'appearance.theme' || key === 'appearance.textSize') {
      try {
        const saved = JSON.parse(localStorage.getItem('retinue.appearance') || '{}') as { theme?: ThemeChoice; textSize?: TextSizeChoice }
        if (key === 'appearance.theme') saved.theme = value === 'dark' || value === 'light' ? value : 'system'
        else saved.textSize = ['small','default','large','larger'].includes(String(value)) ? value as TextSizeChoice : 'default'
        localStorage.setItem('retinue.appearance', JSON.stringify(saved))
        if (!companion) applyAppearance(document.documentElement, saved.theme ?? 'system', saved.textSize ?? 'default')
        else applySurfaceAppearance(document.documentElement, saved.theme ?? 'system', saved.textSize ?? 'default', true)
      } catch { /* Settings remain persisted by the daemon. */ }
    }
    else if (key === 'hints.seen') hydrateHints(value)
    else if (key === 'onboarding.tour') hydrateTour(value)
  }, [applyHiddenModels])
  const [analyticsOpen, setAnalyticsOpen] = useState(false)
  // 8 November 2026: the Team page (employees and hiring) replaces the Bots tab.
  const [teamPage, setTeamPage] = useState<{ tab: TeamTab; projectId: string | null } | null>(null)
  const [schedulesOpen, setSchedulesOpen] = useState(false)
  const [tasksOpen, setTasksOpen] = useState(false)
  /** The employee the Tasks page opens a new task for ("Give a task" under their portrait). */
  const [taskFor, setTaskFor] = useState<string | null>(null)
  /** The task the bell opened; a new object each time, so the same one can be opened again. */
  const [taskToOpen, setTaskToOpen] = useState<{ id: string } | null>(null)
  useEffect(() => { if (!tasksOpen) { setTaskFor(null); setTaskToOpen(null) } }, [tasksOpen])
  // Groups (14 December 2026): the open group's page replaces the conversation, and the dialog that makes one.
  const [groupOpenId, setGroupOpenId] = useState<string | null>(null)
  const [groupCreating, setGroupCreating] = useState(false)
  // Phase 1B: comparisons (fan-out), the new project dialog, and the notes going with the next message.
  const [compareOpen, setCompareOpen] = useState(false)
  const [compareId, setCompareId] = useState<string | null>(null)
  const [fanoutOpen, setFanoutOpen] = useState(false)
  const [newProjectOpen, setNewProjectOpen] = useState(false)
  const [proOpenNonce, setProOpenNonce] = useState(0)
  const [staffProject, setStaffProject] = useState<Project | null>(null)
  const newProjectResolve = useRef<((project: Project | null) => void) | null>(null)
  const [annotations, setAnnotations] = useState<ReplyAnnotation[]>([])
  const [terminalDockOpen, setTerminalDockOpen] = useState(false)
  const [watchTool, setWatchTool] = useState<WatchToolRequest | null>(null)
  const handleWatchTool = useCallback((target: LiveToolTarget) => {
    setTerminalDockOpen(true)
    setWatchTool((current) => ({ target, nonce: (current?.nonce ?? 0) + 1 }))
  }, [])
  const [handoffOpen, setHandoffOpen] = useState(false)
  const [handoffBusy, setHandoffBusy] = useState(false)
  // The coding agent whose usage limit opened the handoff picker, if one did.
  const [handoffLimited, setHandoffLimited] = useState<string | null>(null)
  const [handoffError, setHandoffError] = useState<string | null>(null)
  const [schedulesAgentId, setSchedulesAgentId] = useState<string | null>(null)
  const [schedulesPaused, setSchedulesPaused] = useState(false)
  const [tasksPaused, setTasksPaused] = useState(false)
  const [pauseAllPrompt, setPauseAllPrompt] = useState(false)
  const [quitPrompt, setQuitPrompt] = useState(false)
  const [keepAwakeEnabled, setKeepAwakeEnabled] = useState(false)
  const [schedulesError, setSchedulesError] = useState<string | null>(null)
  const [launchVisible, setLaunchVisible] = useState(() => inDesktop && !companion && import.meta.env.MODE !== 'test' && !(previewMode && new URLSearchParams(location.search).has('no-intro')))
  const [launchChecks, setLaunchChecks] = useState<LaunchCheck[]>([])
  const [launchServiceDown, setLaunchServiceDown] = useState(false)
  const [launchRunId, setLaunchRunId] = useState(0)
  const launchGeneration = useRef(0)
  const launchAbort = useRef<AbortController | null>(null)
  const [priorAppUse] = useState(() => {
    try { return ['retinue.firstRun.connected', 'retinue.profile.name', 'retinue.profile.skipped', 'retinue.sessions.seen', 'retinue.roster.expanded', 'retinue.sidebar.pins', 'retinue.selectedAgentId'].some((key) => localStorage.getItem(key) !== null) }
    catch { return false }
  })
  const [onboardingVisible, setOnboardingVisible] = useState(false)
  const [onboardingCompleteThisRun, setOnboardingCompleteThisRun] = useState(false)
  const [agentWarningDismissed, setAgentWarningDismissed] = useState(false)
  const [pendingCompanionStartup, setPendingCompanionStartup] = useState(false)
  const reducedLaunchFade = useReducedMotion()
  const [connection, setConnection] = useState<ConnectionState>(inDesktop ? 'connecting' : 'disconnected')
  const groupsState = useGroups(connection === 'connected', groupOpenId)
  // For the bell and the Desk list: a finished task waits for the owner whether or not the Tasks page is open.
  const board = useTasks(!companion, connection === 'connected')
  const [reconnectAttempts, setReconnectAttempts] = useState(0)
  const [activeSessionId, setActiveSessionId] = useState<string | null>(null)
  const [selectedRuntimeId, setSelectedRuntimeId] = useState<string | null>(null)
  const [selectedSessionId, setSelectedSessionId] = useState<string | null>(null)
  /** A side conversation between two blobs, opened from a chip; overrides the main conversation. */
  const [sideSessionId, setSideSessionId] = useState<string | null>(null)
  const [textPrompt, setTextPrompt] = useState<{ title: string; label: string; value: string; confirmLabel: string; onSubmit: (value: string) => void | Promise<void> } | null>(null)
  const [projectDelete, setProjectDelete] = useState<Project | null>(null)
  const [mention, setMention] = useState<{ start: number; query: string; index: number } | null>(null)
  /** The `#project` being typed. Owner decision, 1 November 2026: `#` names a
   * project, because that is what a request needs to land somewhere. A side
   * conversation is still referenceable from a message's own menu. */
  const [hashRef, setHashRef] = useState<{ start: number; query: string; index: number; auto?: boolean } | null>(null)
  const [conversationRefs, setConversationRefs] = useState<Array<{ id: string; title: string }>>([])
  /** Where "Close chat" returns: the blob and conversation a side conversation was opened from. */
  const sideReturn = useRef<{ agentId: string | null; sessionId: string | null } | null>(null)
  const ensuringConversation = useRef(new Set<string>())
  const [mainAttention, setMainAttention] = useState(() => !companion && document.visibilityState === 'visible' && document.hasFocus())
  const [surfaceFocused, setSurfaceFocused] = useState(() => document.visibilityState === 'visible' && document.hasFocus())
  const [seenSessions, setSeenSessions] = useState<SeenSessions>({})
  const seenLoaded = useRef(false)
  const [notificationsEnabled, setNotificationsEnabled] = useState(true)
  const [notificationSettingLoaded, setNotificationSettingLoaded] = useState(false)
  const [mutedProjects, setMutedProjects] = useState<MutedProjects>({})
  const notificationStates = useRef<Map<string, string>>(new Map())
  const notificationStatesBooted = useRef(false)
  const [selectedAgentId, setSelectedAgentId] = useState<string | null>(null)
  const [blobPage, setBlobPage] = useState<{ mode: 'create' | 'edit'; agentId: string | null } | null>(null)
  const [draft, setDraft] = useState<AgentDraft | null>(null)
  const [baseline, setBaseline] = useState<AgentDraft | null>(null)
  const [formError, setFormError] = useState<string | null>(null)
  const [remoteNotice, setRemoteNotice] = useState<string | null>(null)
  const [archivedBotsOpen, setArchivedBotsOpen] = useState(false)
  const [purgeTarget, setPurgeTarget] = useState<Agent | null>(null)
  const [archiveTarget, setArchiveTarget] = useState<Agent | null>(null)
  const [sessionDeleteTarget, setSessionDeleteTarget] = useState<Session | null>(null)
  const [rosterAnnouncement, setRosterAnnouncement] = useState('')
  const [archiveNotice, setArchiveNotice] = useState<string | null>(null)
  /** The `/command` being typed, the command picked for this message and this bot's skills. */
  const [slash, setSlash] = useState<{ start: number; query: string; index: number } | null>(null)
  const [slashCommand, setSlashCommand] = useState<SlashCommand | null>(null)
  const [slashSkills, setSlashSkills] = useState<Array<{ name: string; description: string }>>([])
  const [replyTarget, setReplyTarget] = useState<ReplyTarget | null>(null)
  const replyTargetRef = useRef<ReplyTarget | null>(null)
  replyTargetRef.current = replyTarget
  const [attachments, setAttachments] = useState<ComposerAttachment[]>([])
  const [localFiles, setLocalFiles] = useState<LocalFileRef[]>([])
  type ComposerExtras = { attachments: ComposerAttachment[]; annotations: ReplyAnnotation[]; replyTarget: ReplyTarget | null; localFiles: LocalFileRef[] }
  /** The attachments, files, quote and marks of the conversations that are not open. */
  const heldExtras = useRef(new Map<string, ComposerExtras>())
  const extrasNow = useRef<ComposerExtras>({ attachments, annotations, replyTarget, localFiles })
  extrasNow.current = { attachments, annotations, replyTarget, localFiles }
  // A document, audio or video file attached by path. Retinue does not read it; the message names it and the agent opens it itself.
  const [localFileError, setLocalFileError] = useState<string | null>(null)
  const attachmentsRef = useRef<ComposerAttachment[]>([])
  attachmentsRef.current = attachments
  const [clipboardReadPending, setClipboardReadPending] = useState(false)
  const clipboardReadGeneration = useRef(0)
  const [composerDropActive, setComposerDropActive] = useState(false)
  const composerTypingRef = useRef(false)
  const [appliedModelState, setAppliedModelState] = useState<AppliedModelState | null>(null)
  const appliedModelRequest = useRef(0)
  // Counted, so the first of two overlapping calls to finish does not clear it for both.
  const [busyCalls, setBusyCalls] = useState(0)
  const busy = busyCalls > 0
  const setBusy = useCallback((on: boolean) => setBusyCalls((count) => Math.max(0, count + (on ? 1 : -1))), [])
  /** Messages sent but not yet confirmed by the daemon: shown at once as "Sending…" so the composer never waits. */
  const [pendingSends, setPendingSends] = useState<PendingSend[]>([])
  /** The composer's queue rows stay folded until the owner asks for them. */
  /** A queued message open in the message box: sending the box saves it back, Cancel puts the earlier draft back. */
  const [queueEdit, setQueueEdit] = useState<{ id: string; key: string | null; previous: string } | null>(null)
  const queueEditRef = useRef(queueEdit)
  queueEditRef.current = queueEdit
  /** Puts words back in a box. While a queued message is being edited there, they join what the box goes back to, never the edit. */
  const giveBack = (key: string | null | undefined, text: string) => {
    if (!queueEditRef.current || queueEditRef.current.key !== key) { returnToDraft(key, text); return }
    setQueueEdit((edit) => edit && { ...edit, previous: edit.previous.trim() ? `${text}\n\n${edit.previous}` : text })
  }
  const [error, setError] = useState<string | null>(null)
  const [settingsSheet, setSettingsSheet] = useState(false)
  const [settingsInitialPage, setSettingsInitialPage] = useState<SettingsPageId>('General')
  const [settingsFocus, setSettingsFocus] = useState<null | 'updates'>(null)
  const [settingsGroup, setSettingsGroup] = useState<string | null>(null)
  const [settingsModelRuntime, setSettingsModelRuntime] = useState<string | null>(null)
  /** The preview shortens the quiet window so the state can be seen without waiting minutes. */
  const quietPreview = useMemo(() => new URLSearchParams(location.search).has('demo-quiet-turn'), [])
  const now = useClock(quietPreview ? 1_000 : 10_000)
  const executionGate = useRef<ExecutionSendGate>({ model: false, thinking: false, serviceTier: false })
  const [diffViewer, setDiffViewer] = useState<{ path: string; content: string } | null>(null)
  /** The repository the owner is about to ask a pull request for; set by the Changes card's Create PR. */
  const [pullRequestFor, setPullRequestFor] = useState<{ sessionId: string; repository: RepositoryState } | null>(null)
  const [changesFor, setChangesFor] = useState<{ sessionId: string; path: string | null; scope?: 'turn' | 'branch'; turnId?: string | null; /** The conversation to go back to when the review closes. */ from?: string | null } | null>(null)
  const [projectSearchOpen, setProjectSearchOpen] = useState(false)
  const [moreOpen, setMoreOpen] = useState(false)
  const [createMenuOpen, setCreateMenuOpen] = useState(false)
  const [plusMenuOpen, setPlusMenuOpen] = useState(false)
  const [pendingBlobImport, setPendingBlobImport] = useState<SharedBlob | null>(null)
  const [quotaRefreshing, setQuotaRefreshing] = useState(false)
  const [usageAccounts, setUsageAccounts] = useState<QuotaAccount[]>([])
  const [refreshing, setRefreshing] = useState(false)
  const { status: discoveryStatus, scan: scanRuntimes } = useRuntimeDiscovery((runtimes) => setSnapshot((current) => current ? { ...current, runtimes } : current))
  const [discoveryConfirmation, setDiscoveryConfirmation] = useState<string | null>(null)
  const discoveryHadFailure = useRef(false)
  useEffect(() => {
    const sync = () => setSurfaceFocused(document.visibilityState === 'visible' && document.hasFocus())
    window.addEventListener('focus', sync)
    window.addEventListener('blur', sync)
    document.addEventListener('visibilitychange', sync)
    return () => { window.removeEventListener('focus', sync); window.removeEventListener('blur', sync); document.removeEventListener('visibilitychange', sync) }
  }, [])
  useEffect(() => {
    if (discoveryStatus.failure) { discoveryHadFailure.current = true; return }
    if (!discoveryStatus.completedAt || !discoveryHadFailure.current) return
    discoveryHadFailure.current = false
    setDiscoveryConfirmation(discoveryResultText(discoveryStatus))
    const timer = window.setTimeout(() => setDiscoveryConfirmation(null), 4_000)
    return () => window.clearTimeout(timer)
  }, [discoveryStatus.completedAt, discoveryStatus.failure])
  const agentEventSeq = useRef(new Map<string, number>())
  const hydrateAgentChanges = useCallback((events: DaemonEvent[]) => {
    for (const event of events) {
      if (event.type !== 'agent.changed' || typeof event.payload?.agentId !== 'string') continue
      const prior = snapshotRef.current
      if (prior && typeof event.sequence === 'number' && typeof prior.sequence === 'number' && event.sequence <= prior.sequence) continue
      const agentId = event.payload.agentId
      const eventSequence = typeof event.sequence === 'number' ? event.sequence : Number.POSITIVE_INFINITY
      const seen = agentEventSeq.current.get(agentId)
      if (seen !== undefined && eventSequence <= seen) continue
      agentEventSeq.current.set(agentId, eventSequence)
      if (event.payload.action === 'deleted') continue
      void rpc<{ agent?: Agent }>('agent.get', { agentId }).then(({ agent }) => {
        if (!agent?.id) return
        const latest = agentEventSeq.current.get(agent.id)
        if (latest !== undefined && eventSequence < latest) return
        setSnapshot((current) => {
          if (!current) return current
          const agents = [...(current.agents ?? []).filter((item) => item.id !== agent.id), agent]
            .sort((a, b) => a.runtimeId.localeCompare(b.runtimeId) || a.sortOrder - b.sortOrder || a.createdAt.localeCompare(b.createdAt) || a.id.localeCompare(b.id))
          return { ...current, agents }
        })
        const page = blobPageRef.current
        if (page?.mode === 'edit' && page.agentId === agent.id && !agent.archived) {
          if (draftDirtyRef.current) setRemoteNotice(`This ${entityNoun(themeStyle())} changed elsewhere. Save will overwrite those fields, or cancel to load the latest.`)
          else {
            const next = draftFromAgent(agent)
            setDraft(next)
            setBaseline(next)
            setRemoteNotice(null)
          }
        }
      }).catch(() => undefined)
    }
  }, [])
  const [permissionClock, setPermissionClock] = useState(() => Date.now())
  const [inspectorOpen, setInspectorOpen] = useState(() => storageFlag('retinue.inspector.open'))
  /** The per-bot conversations column; open unless it was closed before. */
  const [convosOpen, setConvosOpen] = useState(() => { try { return localStorage.getItem('retinue.conversations.open') !== '0' } catch { return true } })
  const setConvosVisible = (open: boolean) => { setConvosOpen(open); try { localStorage.setItem('retinue.conversations.open', open ? '1' : '0') } catch { /* preference only */ } }
  const [quickSwitcherOpen, setQuickSwitcherOpen] = useState(false)
  const [commandQuery, setCommandQuery] = useState('')
  const openQuickSwitcher = useCallback(() => setQuickSwitcherOpen(true), [])
  const themePackState = useThemePacks()
  const themeKit = themePackState.installed.find((pack) => pack.id === themePackState.active)?.kit
  const workspaceKit = themeKit === 'workspace'
  const portraitKit = themeKit === 'portrait'
  const [pins, setPins] = useState<SidebarPins>(() => companion ? emptyPins() : readPins())
  const updatePins = (change: (current: SidebarPins) => SidebarPins) => setPins((current) => { const next = change(current); writePins(next); return next })
  const composerRef = useRef<HTMLTextAreaElement>(null)
  const messageListRef = useRef<HTMLElement>(null)
  // The list mounts after the launch screen, so effects that pin or measure it also key on the mounted node:
  // keyed only on the conversation, they ran once against no list and the first conversation opened at its top.
  const [messageListNode, setMessageListNode] = useState<HTMLElement | null>(null)
  const attachMessageList = useCallback((node: HTMLElement | null) => { messageListRef.current = node; setMessageListNode(node) }, [])
  /** The outline only appears once the conversation is long enough to scroll. */
  const [conversationScrollable, setConversationScrollable] = useState(false)
  const stickToBottom = useRef(true)
  const pinHeldUntil = useRef(0)
  const lastScrollTop = useRef(0)
  /** 21 November 2026: how many of the newest transcript rows are mounted, per conversation (transcriptWindow.ts). */
  const [transcriptPage, setTranscriptPage] = useState<{ id: string | null; shown: number }>({ id: null, shown: TRANSCRIPT_PAGE })
  const transcriptSessionId = useRef<string | null>(null)
  const transcriptAnchor = useRef<number | null>(null)
  /** A page of earlier history arriving above the viewport keeps the rows being read where they were. */
  const transcriptLoadAnchor = useRef<number | null>(null)
  /** One older page per conversation at a time (December 2026, the bounded conversation read). */
  const olderPageLoads = useRef(new Set<string>())
  /** Owner, 14 November 2026: scrolled well up, a button above the composer goes back down. */
  const [farFromBottom, setFarFromBottom] = useState(false)
  /** Importing conversations from other coding agents (14 November 2026). */
  const [importOpen, setImportOpen] = useState(false)
  /** Employees controlling this computer right now (owner amendment, 14 November 2026). */
  const ownerGrants = useOwnerGrants()
  const queuedEvents = useRef<DaemonEvent[]>([])
  const hydrating = useRef(true)
  const appearanceHydrated = useRef(false)
  const refreshingRef = useRef(false)
  const refreshAgain = useRef(false)
  /** The shell's own word on the event socket. Null until it says anything: a window that reloads misses the first "true". */
  const socketLive = useRef<boolean | null>(null)
  /** The pending reload a `replay.gap` burst shares (0 when none is scheduled). */
  const gapRefresh = useRef(0)
  const snapshotRef = useRef<Snapshot | null>(null)
  const pendingSessionHydrations = useRef(new Set<string>())
  /** Background loads that failed; the conversation loads again when it is opened. */
  const failedSessionHydrations = useRef(new Set<string>())
  /**
   * The conversations on screen, kept for the event path: a `session.changed`
   * only loads a transcript for one of these (2026-11-01).
   */
  const openSessionIdsRef = useRef<Set<string>>(new Set())
  /** The conversation the effect below last opened, so a failed load retries on re-open. */
  const lastHydratedOpen = useRef<string | null>(null)
  const selectedAgentIdRef = useRef<string | null>(null)
  const detailsSessionIdRef = useRef<string | null>(null)
  const selectedRuntimeIdRef = useRef<string | null>(null)
  const activeSessionIdRef = useRef<string | null>(null)
  const blobPageRef = useRef(blobPage)
  const usageLinkRef = useRef<HTMLButtonElement>(null)
  const draftDirtyRef = useRef(false)
  const [leaveAsk, setLeaveAsk] = useState<(() => void) | null>(null)
  const rosterOrderRef = useRef<Agent[]>([])
  const selectionBooted = useRef(false)
  const handledArchiveRef = useRef<string | null>(null)
  /** Every conversation's blob, kept so a removed id can still be traced to its owner. */
  const sessionOwnersRef = useRef(new Map<string, string | null>())
  /**
   * Conversations the UI just created, until a snapshot confirms them. A refresh
   * can arrive before the daemon's new row is in its list; without this the
   * reconcile effect would read the missing id as a removal and move the
   * selection to another bot.
   */
  const pendingSessionIds = useRef(new Set<string>())
  /** The shell sends `active-session` to every window, this one included, so each id told here comes back once. */
  const announcedSessions = useRef<string[]>([])
  const announceSession = (sessionId: string | null) => {
    if (sessionId) announcedSessions.current = [...announcedSessions.current.slice(-19), sessionId]
    void setActiveSession(sessionId)
  }
  snapshotRef.current = snapshot
  selectedAgentIdRef.current = selectedAgentId
  selectedRuntimeIdRef.current = selectedRuntimeId
  activeSessionIdRef.current = activeSessionId
  blobPageRef.current = blobPage
  draftDirtyRef.current = !!(draft && baseline && isAgentDirty(draft, baseline))

  const refreshAppliedModel = useCallback((sessionId: string) => {
    const requestId = ++appliedModelRequest.current
    setAppliedModelState((current) => current?.sessionId === sessionId
      ? { ...current, loading: true }
      : { sessionId, model: null, hasSnapshot: false, loading: true })
    void rpc('exec.snapshot.latest', { sessionId }).then((result) => {
      if (requestId !== appliedModelRequest.current) return
      const parsed = parseExecSnapshot(result)
      setAppliedModelState((current) => {
        if (requestId !== appliedModelRequest.current) return current
        const previous = current?.sessionId === sessionId ? current : null
        return parsed
          ? { sessionId, model: parsed.appliedModelId, hasSnapshot: true, loading: false }
          : { sessionId, model: previous?.model ?? null, hasSnapshot: previous?.hasSnapshot ?? false, loading: false }
      })
    }).catch(() => {
      if (requestId !== appliedModelRequest.current) return
      setAppliedModelState((current) => current?.sessionId === sessionId
        ? { ...current, loading: false }
        : { sessionId, model: null, hasSnapshot: false, loading: false })
    })
  }, [])
  const refreshAppliedModelFromEvent = useCallback((event: DaemonEvent) => {
    if (event.type !== 'exec.options.changed') return
    const sessionId = typeof event.payload?.sessionId === 'string' ? event.payload.sessionId : null
    if (sessionId && sessionId === detailsSessionIdRef.current) refreshAppliedModel(sessionId)
  }, [refreshAppliedModel])

  useEffect(() => {
    const syncAttention = () => setMainAttention(!companion && document.visibilityState === 'visible' && document.hasFocus())
    window.addEventListener('focus', syncAttention)
    window.addEventListener('blur', syncAttention)
    document.addEventListener('visibilitychange', syncAttention)
    syncAttention()
    return () => {
      window.removeEventListener('focus', syncAttention)
      window.removeEventListener('blur', syncAttention)
      document.removeEventListener('visibilitychange', syncAttention)
    }
  }, [companion])

  useQuickSwitcherShortcut(!companion && !blobPage && !analyticsOpen, openQuickSwitcher, keysFor('app.quickSwitcher', shortcutBindings))

  useEffect(() => {
    if (connection !== 'connected') return
    let active = true
    const visibilityRevision = modelVisibilityRevision.current
    void rpc<Record<string, unknown>>('settings.get').then((result) => {
      const values = result.settings && typeof result.settings === 'object' ? result.settings as Record<string, unknown> : result
      if (!active) return
      for (const key of [SHOW_THINKING_SETTING, 'appearance.style', 'appearance.accent', 'appearance.density', 'appearance.corners', 'appearance.layout', 'appearance.themes', 'appearance.themePack', 'appearance.motion', 'appearance.thinkingLoaders', 'appearance.thinkingLoaderPool', ICON_PACK_KEY, ICON_PACK_NAV_KEY, ICON_COLOR_KEY, 'appearance.headingFont', 'appearance.font', 'appearance.monoFont', 'appearance.theme', 'appearance.textSize', 'hints.seen', 'onboarding.tour', 'claude.enableWorkflows', 'automations.paused', 'task.globalPaused', 'power.keepAwake', 'speech.engine', 'speech.cloud.consent', 'composer.sendShortcut', 'shortcuts.bindings', 'experimental.retinue', 'experimental.usageBar', 'experimental.usageTips', 'experimental.usageTipDismissals', 'experimental.activityDetails', 'experimental.runtimeLogos', ...EXPERIMENTS.map(({ name }) => `experimental.${name}`), 'companion.pinnedBlobs', 'speech.enabled', 'speech.model', FOLLOW_UP_SETTING, BUSY_SEND_SETTING, 'exec_gate.codex.steer']) applyWindowSetting(key, values[key])
      if (modelVisibilityRevision.current === visibilityRevision) applyHiddenModels(values[HIDDEN_MODELS_SETTING])
      setWindowSettingsLoaded(true)
    }).catch(() => undefined)
    return () => { active = false }
  }, [connection, applyHiddenModels, applyWindowSetting])
  // The main window owns dictation's shortcut and warm-up; the companion only follows.
  // Coming back to the window re-warms it, because the on-device model is let go
  // after ten idle minutes (warming an already warm engine does nothing).
  useEffect(() => {
    if (companion || !windowSettingsLoaded) return
    void configureDictation(speechEnabled, speechModel)
    const rewarm = () => { void configureDictation(speechEnabled, speechModel) }
    window.addEventListener('focus', rewarm)
    return () => window.removeEventListener('focus', rewarm)
  }, [companion, windowSettingsLoaded, speechEnabled, speechModel])

  useEffect(() => {
    if (companion || !inDesktop) return
    let active = true
    void rpc<Record<string, unknown>>('settings.get').then((result) => {
      if (!active) return
      const values = result.settings && typeof result.settings === 'object' ? result.settings as Record<string, unknown> : result
      setNotificationsEnabled(values['notifications.enabled'] !== false)
      setMutedProjects(normalizeMutedProjects(values[MUTED_PROJECTS_SETTING]))
      setNotificationSettingLoaded(true)
    }).catch(() => { if (active) setNotificationSettingLoaded(true) })
    let unlisten: (() => void) | undefined
    void listenNative<boolean>('retinue-notifications-enabled-changed', (payload) => setNotificationsEnabled(payload)).then((stop) => { unlisten = stop })
    return () => { active = false; unlisten?.() }
  }, [companion])

  const runtimes = snapshot?.runtimes ?? []
  // Haze draws each bot's runtime logo; tell the marks which runtime is which before paint.
  useLayoutEffect(() => { setRuntimeProviders(snapshot?.runtimes ?? []) }, [snapshot?.runtimes])
  const sessions = snapshot?.sessions ?? []
  const agents = snapshot?.agents ?? []
  const photoOwnerMap = useMemo(() => photoOwners(agents), [agents])
  // Every screen that offers bots as a choice uses this; a sub-bot belongs to its parent.
  const bots = agents.filter((agent) => !agent.parentAgentId)
  const projects = snapshot?.projects ?? []
  // A conversation loads when it is opened, not every partial one in the
  // background: a whole conversation still carries every tool payload (about
  // 100 ms for a tool-heavy one), and loading all of them held up saves
  // (2026-11-01). The open conversation goes first; the newest couple of the
  // selected bot follow only once nothing is waiting, so the list stays warm
  // without anything blocking on it.
  useEffect(() => {
    if (!snapshot || !inDesktop) return
    const open = [selectedSessionId, sideSessionId].filter((id): id is string => !!id)
    openSessionIdsRef.current = new Set(open)
    // A conversation that failed to load tries again when it is opened afresh.
    if (lastHydratedOpen.current !== selectedSessionId) {
      lastHydratedOpen.current = selectedSessionId
      if (selectedSessionId) failedSessionHydrations.current.delete(selectedSessionId)
    }
    const wanted = (session: Session) => !session.archived && (session.partial === true || (!Array.isArray(session.messages) && !Array.isArray(session.turns)))
    const ready = (session: Session) => !pendingSessionHydrations.current.has(session.id) && !failedSessionHydrations.current.has(session.id)
    // Opened conversations, then (in the main window only) a bounded prefetch of
    // the selected bot's newest ones. Neither grows: a conversation that has
    // loaded drops out of `wanted`, and the prefetch set is fixed by recency.
    const planned = conversationsToLoad(sessions, selectedAgentId, open, { companion })
    const opened = planned.open.filter(wanted).filter(ready)
    const ahead = planned.ahead.filter(wanted).filter(ready)
    const queue = opened.length > 0 ? opened : ahead
    // A prefetch waits until nothing is loading, so opening a conversation is
    // never behind one.
    const budget = opened.length > 0 ? HYDRATE_AT_ONCE : (pendingSessionHydrations.current.size === 0 ? 1 : 0)
    for (const session of queue.slice(0, Math.max(0, budget))) {
      pendingSessionHydrations.current.add(session.id)
      void rpc<Session>('session.get', { sessionId: session.id, page: { limit: SESSION_PAGE_LIMIT } }).then((fullSession) => {
        setSnapshot((current) => current ? mergeHydratedSession(current, session.id, fullSession) : current)
      }).catch(() => {
        failedSessionHydrations.current.add(session.id)
        // Nothing changed in the snapshot, so nudge it to start the next load.
        setSnapshot((current) => current ? { ...current } : current)
      }).finally(() => pendingSessionHydrations.current.delete(session.id))
    }
  }, [snapshot, sessions, companion, selectedAgentId, selectedSessionId, sideSessionId])
  const recentlyOpen = useRef<string[]>([])
  useEffect(() => {
    if (!inDesktop) return
    const open = [selectedSessionId, sideSessionId].filter((id): id is string => !!id)
    recentlyOpen.current = [...new Set([...open, ...recentlyOpen.current])]
    setSnapshot((current) => {
      if (!current) return current
      const planned = conversationsToLoad(current.sessions ?? [], selectedAgentId, open, { companion })
      return releaseOldTranscripts(current, recentlyOpen.current, new Set([...planned.open, ...planned.ahead].map((session) => session.id)))
    })
  }, [companion, selectedAgentId, selectedSessionId, sideSessionId])
  const selectedAgent = agents.find((agent) => agent.id === selectedAgentId) ?? null
  const activeSelectedAgent = selectedAgent && !selectedAgent.archived ? selectedAgent : null
  const selectedRuntime = activeSelectedAgent
    ? runtimes.find((runtime) => runtime.id === activeSelectedAgent.runtimeId) ?? null
    : runtimes.find((runtime) => runtime.id === selectedRuntimeId) ?? runtimes[0] ?? null
  const sideSession = sideSessionId ? sessions.find((session) => session.id === sideSessionId && isSideSession(session)) ?? null : null
  const hasActiveBlobs = activeAgents(bots).length > 0
  // A bot with no conversation opens into a local draft: nothing is stored until
  // the first message, so no daemon session and no row exist before then.
  const draftEligible = !!activeSelectedAgent && connection === 'connected' && runtimeUsable(selectedRuntime)
  const selectedSession = sideSession ?? (activeSelectedAgent
    ? sessions.find((session) => session.id === selectedSessionId && (session.agentId === activeSelectedAgent.id || (session.link?.kind === 'troubleshoot' && session.link.ceoAgentId === activeSelectedAgent.id)) && !isSideSession(session) && !session.archived) ?? mainSessionFor(sessions, activeSelectedAgent.id) ?? (draftEligible ? draftSessionFor(activeSelectedAgent) : null)
    : !hasActiveBlobs && !companion ? null
    : sessions.find((session) => session.id === selectedSessionId && (!selectedRuntime || session.runtimeId === selectedRuntime.id))
      ?? sessions.find((session) => session.id === activeSessionId && (!selectedRuntime || session.runtimeId === selectedRuntime.id))
      ?? sessions.filter((session) => session.runtimeId === selectedRuntime?.id && !isSideSession(session)).sort((a, b) => (b.updatedAt ?? '').localeCompare(a.updatedAt ?? ''))[0]
      ?? null)
  const conversationNavigation = useRef<() => ConversationNavigation[]>(null)
  const sendAndNextPending = useRef(false)
  const selectedSessionIdRef = useRef<string | null>(selectedSession?.id ?? null)
  selectedSessionIdRef.current = selectedSession?.id ?? null
  // The unsent text belongs to the conversation (or to a bot's new-chat draft) it was typed in, and survives navigation, restarts and the companion (draftStore.ts).
  const composerKey = sideSession ? null : selectedSession?.id ?? null
  const composerKeyRef = useRef(composerKey)
  composerKeyRef.current = composerKey
  const [composer, setComposer] = useDraft(composerKey)
  useAutosizeTextarea(composerRef, composer, composerMaxHeight)
  // A button or form in an OpenUI reply puts its answer in the composer; the owner sends it (ui/openui/OpenUiBlock.tsx).
  useEffect(() => {
    const onReply = (event: Event) => {
      const text = (event as CustomEvent<{ text?: string }>).detail?.text?.trim()
      if (!text) return
      setComposer(text)
      requestAnimationFrame(() => { const box = composerRef.current; if (box) { box.focus(); box.setSelectionRange(box.value.length, box.value.length) } })
    }
    window.addEventListener('retinue:openui-reply', onReply)
    return () => window.removeEventListener('retinue:openui-reply', onReply)
  }, [setComposer])
  detailsSessionIdRef.current = selectedSession?.id ?? null
  // Remember every conversation's blob, so a removed id can still be traced to its owner.
  for (const session of sessions) sessionOwnersRef.current.set(session.id, session.agentId ?? null)
  const sessionMessages = selectedSession?.messages ?? selectedSession?.turns?.flatMap((turn) => Array.isArray(turn.messages) ? turn.messages : []) ?? selectedSession?.events ?? []
  const lastUserMessageId = (() => { for (let index = sessionMessages.length - 1; index >= 0; index -= 1) { const item = sessionMessages[index] as Record<string, unknown>; if (item?.role === 'user' && (item.meta as Record<string, unknown> | undefined)?.kind !== 'empty_turn_continuation' && !isAutoContinue((item.meta as Record<string, unknown> | undefined)?.kind)) return typeof item.id === 'string' ? item.id : null } return null })()
  /**
   * The page before the oldest message the window holds, when the daemon said
   * there is one (December 2026, after T3 Code numbers 48472 and 48506). One
   * request per conversation at a time; `anchor` is the scroll offset to keep
   * when the rows land above the viewport.
   */
  const loadOlderPage = useCallback(async (sessionId: string | null | undefined, anchor: number | null) => {
    if (!sessionId || olderPageLoads.current.has(sessionId)) return null
    const current = snapshotRef.current?.sessions?.find((item) => item.id === sessionId)
    if (current?.messagesTruncated !== true) return null
    const cursor = transcriptOldestMessageId(current.messages)
    if (!cursor) return null
    olderPageLoads.current.add(sessionId)
    try {
      const page = await rpc<Session>('session.get', { sessionId, beforeMessageId: cursor, page: { limit: SESSION_PAGE_LIMIT } })
      // Another conversation may be open by now: its scroll is not this page's to move.
      if (transcriptSessionId.current === sessionId) transcriptLoadAnchor.current = anchor
      setSnapshot((snapshot) => snapshot ? mergeSessionPage(snapshot, sessionId, page, 'older') : snapshot)
      return page
    } catch { return null } finally { olderPageLoads.current.delete(sessionId) }
  }, [])
  // The scroll-outline probe. It lives here, after `sessionMessages`, because it
  // re-attaches only when a different conversation opens or another message
  // arrives: until 2026-11-01 it had no dependency list, so it rebuilt its
  // ResizeObserver and re-observed every message on every render.
  useEffect(() => {
    const list = messageListRef.current
    if (!list) { setConversationScrollable(false); return }
    // Without layout (clientHeight 0) the size is unknown; keep the outline available.
    const measure = () => setConversationScrollable(list.clientHeight === 0 || list.scrollHeight - list.clientHeight > 24)
    measure()
    if (typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(measure)
    observer.observe(list)
    for (const child of Array.from(list.children)) observer.observe(child)
    return () => observer.disconnect()
  }, [selectedSession?.id, sessionMessages.length, messageListNode])
  // While the line above the message box shows the usage limit, the transcript does not say it again.
  const limitShown = !!selectedSession && !['working', 'starting', 'waiting_permission'].includes(String(selectedSession.state ?? '')) && (selectedSession.state === 'limited' || !!limitWaitingUntil(selectedSession, now))
  const conversationItems = selectedSession ? buildConversationItems(selectedSession, { limitShown }) : []
  useEffect(() => {
    if (!stopTarget || selectedSession?.id !== stopTarget.sessionId || selectedSession.partial) return
    const stop = latestTurnStop(selectedSession)
    const frame = requestAnimationFrame(() => {
      const card = stop && transcriptElement(`conversation-message-${encodeURIComponent(stop.id)}`)
      if (card) {
        stickToBottom.current = false
        card.scrollIntoView?.({ block: 'center' })
        card.focus({ preventScroll: true })
      }
      setStopTarget(null)
    })
    return () => cancelAnimationFrame(frame)
  }, [stopTarget, selectedSession])
  // The app's rebindable shortcuts (Settings › Chat › Keyboard). Ctrl+` for the terminal is the same key as in editors.
  const shortcutHandlers = useRef<Parameters<typeof useShortcutActions>[2]>({})
  const stableShortcutHandlers = useMemo(() => ({
    'app.terminal': () => setTerminalDockOpen((open) => !open),
    'app.shortcutSheet': () => shortcutHandlers.current['app.shortcutSheet']?.(),
    'app.settings': () => setSettingsSheet(true),
    'app.askSeveral': () => setFanoutOpen(true),
    'conversation.new': () => shortcutHandlers.current['conversation.new']?.(),
    'conversation.togglePanel': () => shortcutHandlers.current['conversation.togglePanel']?.(),
    'app.searchProject': () => shortcutHandlers.current['app.searchProject']?.(),
    'conversation.nextNeedsYou': () => {
      const rows = conversationNavigation.current?.() ?? []
      const at = rows.findIndex(({ id }) => id === selectedSessionIdRef.current)
      ;[...rows.slice(at + 1), ...rows.slice(0, Math.max(at, 0))].find((row) => row.needsYou)?.open()
    },
  }), [])
  useShortcutActions(!companion, shortcutBindings, stableShortcutHandlers)
  // Ctrl+F searches the open conversation. The engine's own find sees only the rows on screen.
  useEffect(() => {
    if (companion) return
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || !(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey || event.key.toLowerCase() !== 'f') return
      if (!selectedSessionIdRef.current || document.querySelector('[role="dialog"]') || (event.target as Element | null)?.closest?.('.xterm')) return
      event.preventDefault()
      setFindIn(selectedSessionIdRef.current)
    }
    document.addEventListener('keydown', onKeyDown)
    return () => document.removeEventListener('keydown', onKeyDown)
  }, [companion])
  useEffect(() => { setActivityProvider(selectedSession?.provider ?? selectedRuntime?.provider ?? null) }, [selectedSession?.provider, selectedRuntime?.provider])
  // Local files that messages mention are previewed from this conversation's folder only.
  useEffect(() => { setMediaScope(selectedSession && !isDraftSession(selectedSession) ? { sessionId: selectedSession.id, projectPath: selectedSession.projectPath ?? null } : null) }, [selectedSession?.id, selectedSession?.projectPath])
  const waitingCount = waitingBlobCount(snapshot, permissionClock)
  useEffect(() => {
    if (companion || !inDesktop) return
    void setApprovalBadge(experiments.approvalBadge ? waitingCount : 0).catch(() => undefined)
  }, [experiments.approvalBadge, waitingCount, companion])
  useEffect(() => {
    if (!searchTarget || selectedSession?.id !== searchTarget.sessionId) return
    const anchor = `conversation-message-${encodeURIComponent('message:' + searchTarget.messageId)}`
    const frame = requestAnimationFrame(() => {
      const element = transcriptElement(anchor)
      if (element) {
        element.scrollIntoView?.({ block: 'center' })
        element.setAttribute('tabindex', '-1')
        element.focus({ preventScroll: true })
        stickToBottom.current = false
        setSearchTarget(null)
        return
      }
      // The row is older than the pages the window holds: fetch back to it. Each
      // page changes `messages`, which re-runs this effect until the row is here.
      void loadOlderPage(searchTarget.sessionId, null)
    })
    return () => cancelAnimationFrame(frame)
  }, [searchTarget, selectedSession?.id, selectedSession?.messages, loadOlderPage])
  const dismissReviewFile = (sessionId: string, id: string | string[]) => setReviewDismissals((current) => ({ ...current, [sessionId]: [...(current[sessionId] ?? []), ...(Array.isArray(id) ? id : [id])] }))
  useEffect(() => {
    if (seenLoaded.current || !snapshot || companion) return
    let stored: SeenSessions | null = null
    try {
      const raw = localStorage.getItem('retinue.sessions.seen')
      if (raw) {
        const parsed: unknown = JSON.parse(raw)
        if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
          stored = Object.fromEntries(Object.entries(parsed).filter((entry): entry is [string, string] => typeof entry[1] === 'string'))
        }
      }
    } catch { stored = null }
    const next = initialiseSeen(sessions, stored)
    seenLoaded.current = true
    setSeenSessions(next)
    if (sessions.length > 0 || priorAppUse) {
      try { localStorage.setItem('retinue.sessions.seen', JSON.stringify(next)) } catch { /* Local persistence is best effort. */ }
    }
  }, [sessions, companion])

  useEffect(() => {
    if (!seenLoaded.current) return
    // Keep the read marker when a conversation merely leaves the list (archived, or
    // deleted while Undo is pending): dropping it made a restored conversation pop
    // an unread dot the person never earned. Only permanent deletions are forgotten.
    const deleted = snapshot?.deletedSessionIds ?? []
    if (!deleted.length) return
    setSeenSessions((current) => {
      const next = Object.fromEntries(Object.entries(current).filter(([id]) => !deleted.includes(id)))
      if (Object.keys(next).length !== Object.keys(current).length) return next
      return current
    })
  }, [snapshot?.deletedSessionIds])

  // A conversation that comes back (Undo, or an archive reverted elsewhere) was already
  // read: restoring it must not pop an unread dot for a timestamp it only gained while away.
  // On the first pass every conversation is new to this window, not back in it: only their ids are noted, so what
  // finished while the window was closed keeps its dot (24 December 2026).
  const knownSessionIds = useRef<Set<string> | null>(null)
  useEffect(() => {
    if (!seenLoaded.current) return
    const previousIds = knownSessionIds.current
    knownSessionIds.current = new Set(sessions.map((session) => session.id))
    const appeared = previousIds ? sessions.filter((session) => !previousIds.has(session.id)) : []
    if (!appeared.length) return
    setSeenSessions((current) => {
      let next = current
      for (const session of appeared) {
        if (current[session.id] === undefined) continue
        next = markSeen(next, session.id, session.updatedAt ?? new Date().toISOString())
      }
      return next
    })
  }, [sessions])

  useEffect(() => {
    if (!seenLoaded.current || !mainAttention || !selectedSession?.updatedAt) return
    setSeenSessions((current) => markSeen(current, selectedSession.id, selectedSession.updatedAt!))
  }, [mainAttention, selectedSession?.id, selectedSession?.updatedAt])

  useEffect(() => {
    if (!seenLoaded.current) return
    if (!sessions.length && !priorAppUse) return
    try { localStorage.setItem('retinue.sessions.seen', JSON.stringify(seenSessions)) } catch { /* Local persistence is best effort. */ }
  }, [seenSessions, sessions.length, priorAppUse])

  useEffect(() => {
    if (!snapshot || companion) return
    if (!notificationStatesBooted.current) {
      notificationStates.current = new Map(sessions.map((session) => [session.id, presentedSessionState(session) ?? 'idle']))
      notificationStatesBooted.current = true
      return
    }
    if (!notificationSettingLoaded) return
    for (const session of sessions) {
      const previous = notificationStates.current.get(session.id)
      const next = presentedSessionState(session) ?? 'idle'
      notificationStates.current.set(session.id, next)
      if (!previous || previous === next) continue
      const notification = notificationForTransition(previous, next)
      if (!notification || mainAttention) continue
      // A teammate's result goes to whoever asked for it, so only its approvals and questions reach the owner.
      if (isSideSession(session) && notification.state !== 'approval') continue
      const agent = agents.find((item) => item.id === session.agentId)
      if (!notificationAllowed(agent?.notificationLevel, notification.state)) continue
      if (isProjectMuted(mutedProjects, typeof session.projectId === 'string' ? session.projectId : null)) continue
      const name = agent?.name ?? labelize(session.provider, entityNoun(themeStyle(), { capital: true }))
      const title = formatUnknownSafe(session.title, 'Conversation')
      const ask = notification.state === 'approval' ? describeAsk((snapshot?.permissions ?? []).find((permission) => permission.sessionId === session.id)) : undefined
      if (notificationsEnabled) void sendDesktopNotification(name, notification.body(title, ask), session.id).catch(() => undefined)
      if (notification.state === 'approval') void flashMainWindow().catch(() => undefined)
    }
  }, [snapshot, sessions, agents, companion, notificationSettingLoaded, notificationsEnabled, mainAttention, mutedProjects])
  const muteProject = (projectId: string, choice: MuteChoice | null) => {
    const next = withMute(mutedProjects, projectId, choice ? muteUntil(choice) : null)
    const previous = mutedProjects
    setMutedProjects(next)
    void rpc('settings.set', { key: MUTED_PROJECTS_SETTING, value: next }).catch((reason) => { setMutedProjects(previous); setError(`Could not change this project's notifications. ${messageOf(reason)}`) })
  }
  const unreadSessionIds = new Set(sessions.filter((session) => isUnread(session, seenSessions) && !(mainAttention && session.id === selectedSession?.id)).map((session) => session.id))
  const approvalSessionIds = useMemo(() => new Set([
    ...sessions.filter((session) => unreadNeedsApproval(session, seenSessions)).map((session) => session.id),
    ...(snapshot?.permissions ?? []).filter((permission) => typeof permission.sessionId === 'string' && isPendingPermissionLive(permission, permissionClock)).map((permission) => permission.sessionId!),
  ].filter((id) => !(mainAttention && id === selectedSession?.id))), [sessions, seenSessions, snapshot?.permissions, permissionClock, mainAttention, selectedSession?.id])
  // Without the Agent activity setting only failed turns and sub-agents stay visible; the working indicator shows progress.
  // Only a running turn can have a running step: one that ended mid-step must not read "Working" for ever.
  const shownSession = sideSession ?? selectedSession
  const liveTurn = ['working', 'starting', 'waiting_permission', 'cancelling'].includes(String(shownSession?.state ?? '')) ? (typeof shownSession?.turns?.at(-1)?.id === 'string' ? shownSession.turns.at(-1)!.id as string : true) : false
  // The newest turn's task list (14 November 2026): `session.plan` keeps it on the turn row.
  // The conversation whose working line is open, so it stays open as the line moves from one group of steps to the next.
  const [livePlanOpen, setLivePlanOpen] = useState<string | null>(null)
  const latestPlan = useMemo(() => {
    const session = sideSession ?? selectedSession
    const turns = Array.isArray(session?.turns) ? session!.turns : []
    const last = turns[turns.length - 1]
    const plan = last ? planOf(last.plan) : null
    if (plan) return { plan, live: !['completed', 'error', 'failed', 'cancelled', 'interrupted'].includes(String(last?.state ?? '')), earlier: false }
    // The conversation keeps its plan across turns (wave 2): an older one with steps left is shown, marked as earlier.
    const kept = planOf(session?.plan)
    if (kept && session?.plan?.turnId !== last?.id && kept.items.some((item) => item.status !== 'completed')) return { plan: kept, live: false, earlier: true }
    return null
  }, [sideSession, selectedSession])
  const groupedConversationItems = groupConversationActivity(activityDetails || sideSession ? conversationItems : conversationItems.filter((item) => item.kind === 'message' || item.activityKind === 'turn' || isSubagentItem(item) || isMakingImage(item)), liveTurn)
  // One working line (owner, 3 December 2026): while the turn runs and its newest row is a running
  // activity group that the transcript shows, that group's summary line is also the working line, and
  // the separate "is working" row below the transcript stays away.
  // 6 December 2026 (owner's screenshot): between steps no row is running, yet the turn still
  // is, so its newest summary stays the working line instead of a second "is working" row under it.
  const liveGroupItem = (() => {
    const last = groupedConversationItems[groupedConversationItems.length - 1]
    if (!last || last.kind !== 'activity-group') return null
    const ofLiveTurn = !!last.runningTitle || (liveTurn !== false && (typeof liveTurn !== 'string' || last.turnId === null || last.turnId === liveTurn))
    return ofLiveTurn && (activityDetails || sideSession || !last.items.every((entry) => isMakingImage(entry))) ? last : null
  })()
  // Messages this conversation's bot sent to teammates read as one assignment card per turn, with the daemon's recorded status.
  const delegationLedger = useDelegations(selectedSession && !isDraftSession(selectedSession) ? selectedSession.id : null, connection === 'connected')
  const { runs: delegationRunMap, folded: delegationFolded } = delegationRuns(groupedConversationItems)
  const transcriptShown = transcriptPage.id === (selectedSession?.id ?? null) ? transcriptPage.shown : TRANSCRIPT_PAGE
  const transcriptImageOf = (entry: (typeof groupedConversationItems)[number] | undefined) => entry?.kind === 'message' && String(entry.value?.role ?? '') === 'notice' ? generatedImageMeta(entry.value?.meta) : null
  const transcriptStart = transcriptWindowStart(groupedConversationItems.length, transcriptShown, (index) => !!transcriptImageOf(groupedConversationItems[index]) && !!transcriptImageOf(groupedConversationItems[index - 1]))
  const loadEarlierRows = () => {
    const node = messageListRef.current
    const anchor = node ? node.scrollHeight - node.scrollTop : null
    if (node) transcriptAnchor.current = anchor
    setTranscriptPage({ id: selectedSession?.id ?? null, shown: transcriptShown + TRANSCRIPT_PAGE })
    if (selectedSession?.messagesTruncated === true) void loadOlderPage(selectedSession.id, anchor)
  }
  const delegationQuestions = new Set((snapshot?.permissions ?? []).filter((permission) => permission.kind === 'question' && typeof permission.sessionId === 'string' && isPendingPermissionLive(permission, permissionClock)).map((permission) => permission.sessionId!))
  const delegationApprovals = new Set((snapshot?.permissions ?? []).filter((permission) => typeof permission.sessionId === 'string' && isPendingPermissionLive(permission, permissionClock)).map((permission) => permission.sessionId!))
  const newestLegacyBySide = newestNoticeBySide(delegationRunMap)
  const missingDelegationIds = [...delegationRunMap.values()].flat().flatMap((notice) => notice.delegationId && !delegationLedger.records.has(notice.delegationId) ? [notice.delegationId] : [])
  const missingDelegationKey = delegationLedger.available && delegationLedger.loaded ? missingDelegationIds.join(',') : ''
  useEffect(() => { if (missingDelegationKey) delegationLedger.ensure(missingDelegationKey.split(',')) }, [missingDelegationKey, delegationLedger.ensure])
  // A side conversation only shows its own requests, never the leader's.
  const nextPermission = sideSessionId
    ? selectPendingPermission((snapshot?.permissions ?? []).filter((permission) => permission.sessionId === sideSessionId), sideSessionId, sideSessionId, permissionClock)
    // Questions wait in their own conversation (the sidebar shows "Waiting for you");
    // only approvals pull focus across blobs.
    : selectPendingPermission((snapshot?.permissions ?? []).filter((permission) => permission.kind !== 'question' || permission.sessionId === selectedSession?.id), selectedSession?.id, activeSessionId, permissionClock)
  // Every request waiting in that conversation, in a fixed order; the owner may step to another one before answering.
  const waitingHere = nextPermission ? (snapshot?.permissions ?? []).filter((permission) => permission.sessionId === nextPermission.sessionId && isPendingPermissionLive(permission, permissionClock)).sort((a, b) => String(a.createdAt ?? '').localeCompare(String(b.createdAt ?? '')) || a.id.localeCompare(b.id)) : []
  const [pickedPermission, setPickedPermission] = useState<string | null>(null)
  const activePermission = waitingHere.find((permission) => permission.id === pickedPermission) ?? nextPermission
  const pickWaiting = (step: 1 | -1) => { const at = waitingHere.findIndex((permission) => permission.id === activePermission?.id); setPickedPermission(waitingHere[(at + step + waitingHere.length) % waitingHere.length]?.id ?? null) }
  // The step an approval waits on (owner, 13 December 2026, after chatcn): the newest unfinished tool row of the
  // conversation on screen. The daemon does not link the two, so the card is drawn as a step only when that row is
  // there to draw and the activity is shown; otherwise it stays the plain card.
  const approvalStep = useMemo((): ApprovalStep | null => {
    if (!activePermission || activePermission.kind === 'question' || activePermission.kind === 'proposal' || !activityDetails) return null
    const session = sideSession ?? selectedSession
    if (!session || activePermission.sessionId !== session.id) return null
    const items = buildConversationItems(session)
    for (let index = items.length - 1; index >= 0; index -= 1) {
      const item = items[index]!
      if (item.kind !== 'activity' || item.activityKind === 'turn') continue
      const state = String(item.activity?.state ?? item.activity?.status ?? '').toLowerCase()
      if (!['pending', 'waiting', 'waiting_permission', 'running', 'started', 'in_progress'].includes(state)) return null
      const detail = detailOf(item)
      return { title: activityTitle(item), diff: typeof detail.diff === 'string' ? detail.diff : null }
    }
    return null
  }, [activePermission, activityDetails, sideSession, selectedSession])
  const sideAgent = sideSession ? agents.find((agent) => agent.id === sideSession.agentId) ?? null : null
  const sidePeer = sideSession ? agents.find((agent) => agent.id === sideSession.link?.peerAgentId) ?? null : null
  // FIX39 item 18: a delegated conversation whose delivery is queued behind the
  // global limit says so, instead of looking like the bot's empty first-run screen.
  const waitingDelegation = isWaitingDelegation(sessionMessages)
  const steerAvailable = useSteerAvailable(steerRuntimeId(selectedSession?.state, selectedSession?.runtimeId), connection === 'connected', `${selectedSession?.state}:${steerRevision}`)
  useEffect(() => { setDeliveryNotice(null) }, [selectedSession?.id, selectedSession?.state])
  // The queue rows fold again for another conversation, so the card stays compact.
  // Closing the window mid-edit must not leave the queued text behind as the draft: the store writes drafts on pagehide, after this.
  useEffect(() => {
    if (!queueEdit) return
    const restore = () => saveDraft(queueEdit.key, queueEdit.previous)
    window.addEventListener('beforeunload', restore)
    return () => window.removeEventListener('beforeunload', restore)
  }, [queueEdit])
  // One surface speaks (11 November 2026): the daemon holds back the phone push for the conversation the owner is looking at.
  // The main window says which one that is when it changes, on focus and blur, and every 30 seconds; a report lapses after 90.
  const attentionSessionId = companion ? null : sideSessionId ?? (selectedSession && !isDraftSession(selectedSession) ? selectedSession.id : null)
  useEffect(() => {
    if (companion || !inDesktop || connection !== 'connected') return
    const report = () => { void rpc('attention.focus', { sessionId: attentionSessionId, visible: document.visibilityState === 'visible' && document.hasFocus() }).catch(() => undefined) }
    report()
    const timer = window.setInterval(report, 30_000)
    window.addEventListener('focus', report)
    window.addEventListener('blur', report)
    document.addEventListener('visibilitychange', report)
    return () => { window.clearInterval(timer); window.removeEventListener('focus', report); window.removeEventListener('blur', report); document.removeEventListener('visibilitychange', report) }
  }, [attentionSessionId, companion, connection])
  // Leaving the conversation ends the edit and gives that box its earlier draft back.
  useEffect(() => { setQueueEdit((edit) => { if (edit && edit.key !== composerKey) { saveDraft(edit.key, edit.previous); return null } return edit }) }, [composerKey])
  // Professional mode names a teammate by its provider, never by the employee (owner, 25 and 29 November 2026).
  const peerProfessional = useWorkMode() === 'professional'
  const peerName = (agent: Agent | null | undefined, fallback: string) => peerProfessional ? providerNameOf(agent, runtimes, fallback) : agent?.name ?? fallback
  const peerArt = (agent: Agent | null | undefined) => !agent ? null : peerProfessional
    ? <span className="peer-logo" style={{ width: 20, height: 20 }} aria-hidden="true"><RuntimeMark provider={runtimes.find((runtime) => runtime.id === agent.runtimeId)?.provider} size={16} /></span>
    : <BlobCanvas decorative color={agentColorHex(agent.color)} size={20} mood="idle" look={agentLook(agent)} label={agent.name} />
  const agentName = sideSession ? peerName(sideAgent, 'Teammate') : activeSelectedAgent?.name ?? (selectedRuntime ? labelize(selectedRuntime.provider) : 'No runtime selected')
  const outlineItems = outlineItemsFromMessages(
    groupedConversationItems.filter((item): item is ConversationItem & { kind: 'message' } => item.kind === 'message'),
    agentName,
  )
  const accent = sideAgent ? agentColorHex(sideAgent.color) : activeSelectedAgent ? agentColorHex(activeSelectedAgent.color) : ''
  // The companion's approval queue: every live approval across bots, with the ones the person set aside hidden for a while.
  const [companionPick, setCompanionPick] = useState<string | null>(null)
  const [snoozedPermissions, setSnoozedPermissions] = useState<Record<string, number>>({})
  const [, bumpSnooze] = useState(0)
  useEffect(() => {
    const until = Object.values(snoozedPermissions).filter((value) => value > Date.now())
    if (!until.length) return
    const timer = window.setTimeout(() => bumpSnooze((value) => value + 1), Math.max(250, Math.min(...until) - Date.now() + 50))
    return () => window.clearTimeout(timer)
  }, [snoozedPermissions])
  const isSnoozed = (id: string) => (snoozedPermissions[id] ?? 0) > Date.now()
  const companionQueue = (snapshot?.permissions ?? []).filter((item) => item.kind !== 'question' && isPendingPermissionLive(item, permissionClock) && !isSnoozed(item.id))
  const snoozeCompanionPermission = (id: string) => {
    setSnoozedPermissions((current) => ({ ...current, [id]: Date.now() + 5 * 60_000 }))
    setCompanionPick((current) => (current === id ? null : current))
  }
  const companionPermission = companionQueue.find((item) => item.id === companionPick)
    ?? (activePermission && !isSnoozed(activePermission.id) ? activePermission : companionQueue[0] ?? undefined)
  const companionSessionRecord = sessions.find((session) => session.id === companionPermission?.sessionId)
    ?? selectedSession
  const companionSession = companionSessionRecord
  // A bot with no conversation opens into a local draft here too (FIX38 H2); the draft's id is never sent to the daemon or the main window.
  const companionRealSessionId = companionSession && !isDraftSession(companionSession) ? companionSession.id : undefined
  const suggestionEvent = useRef<((event: DaemonEvent) => void) | null>(null)
  const suggestionSessionId = companion ? companionRealSessionId : !isDraftSession(selectedSession) ? selectedSession?.id : undefined
  const { suggestion, dismiss: dismissSuggestion } = useSessionSuggestion(suggestionSessionId, followUpSuggestions && connection === 'connected', suggestionEvent)
  const companionAgent = agents.find((agent) => agent.id === companionSession?.agentId && !agent.archived) ?? activeSelectedAgent
  const companionRuntime = runtimes.find((runtime) => runtime.id === companionAgent?.runtimeId) ?? runtimes.find((runtime) => runtime.id === companionSession?.runtimeId) ?? selectedRuntime
  const companionSteerAvailable = useSteerAvailable(companion ? steerRuntimeId(companionSession?.state, companionSession?.runtimeId) : undefined, companion && connection === 'connected', `${companionSession?.state}:${steerRevision}`)
  const companionStatus = deriveCompanionStatus({ connected: connection === 'connected', runtime: companionRuntime, session: companionSession, permissionPending: !!companionPermission, now })
  const previousCueMood = useRef<string | null>(null)
  // The skills the composer offers: the pool's switch-on set for whoever the
  // composer is talking to (the selected bot, or the companion's bot).
  useEffect(() => {
    const agentId = companion ? companionAgent?.id : activeSelectedAgent?.id
    if (!agentId || connection !== 'connected') { setSlashSkills([]); return }
    let active = true
    void rpc<{ skills?: Array<{ name: string; description: string }> }>('skills.forAgent', { agentId })
      .then((result) => { if (active) setSlashSkills(result.skills ?? []) })
      .catch(() => { if (active) setSlashSkills([]) })
    return () => { active = false }
  }, [companion, companionAgent?.id, activeSelectedAgent?.id, connection])
  const previousPermissionCue = useRef<string | null>(null)
  // The bot's project name; a folder name only for a real project folder, never Retinue's own per-bot workspace.
  const currentProjectName = conversationPlaceName(selectedSession, agents, projects)
  const headerAgent = selectedSession
    ? (selectedSession.agentId ? agents.find((agent) => agent.id === selectedSession.agentId) ?? null : null)
    : activeSelectedAgent
  const headerMode = selectedSession ? sessionApprovalMode(selectedSession, headerAgent).mode : effectiveApprovalMode(headerAgent)
  const companionMode = effectiveApprovalMode(companionAgent)

  useEffect(() => {
    const sessionId = isDraftSession(selectedSession) ? null : selectedSession?.id
    if (!sessionId) {
      appliedModelRequest.current += 1
      setAppliedModelState(null)
      return
    }
    refreshAppliedModel(sessionId)
  }, [selectedSession?.id, refreshAppliedModel])

  useEffect(() => {
    if (!companion) return
    const previous = previousCueMood.current
    const mood = companionStatus.mood
    const busy = (value: string | null) => value === 'working' || value === 'thinking' || value === 'tool_activity' || value === 'file_activity'
    if (previous && previous !== mood) {
      if (mood === 'success') playCompanionCue('finish')
      else if (mood === 'error' || mood === 'rate_limited') playCompanionCue('error')
      else if (busy(mood) && !busy(previous)) playCompanionCue('work')
      else if (mood === 'sleeping') playCompanionCue('sleep')
    }
    previousCueMood.current = companionStatus.mood
  }, [companion, companionStatus.mood])

  useEffect(() => {
    if (!companion) return
    if (companionPermission?.id && companionPermission.id !== previousPermissionCue.current) playCompanionCue(companionPermission.kind === 'question' ? 'question' : 'approval')
    previousPermissionCue.current = companionPermission?.id ?? null
  }, [companion, companionPermission?.id])

  const hydrateSessionChange = useCallback((event: DaemonEvent) => {
    if (event.type !== 'session.changed') return
    const payload = event.payload && typeof event.payload === 'object' ? event.payload : {}
    const session = (payload.session && typeof payload.session === 'object' ? payload.session : payload) as Session
    if (typeof session.id !== 'string' || session.archived === true) return
    const current = snapshotRef.current
    if (current?.deletedSessionIds?.includes(session.id) || current?.sessions?.some((item) => item.id === session.id && item.partial !== true && (Array.isArray(item.messages) || Array.isArray(item.turns)))) return
    // `applyEvent` has already merged the row this event carried. Only the
    // conversation on screen needs its transcript fetched: loading every changed
    // one is what made a background save feel heavy (2026-11-01).
    if (!openSessionIdsRef.current.has(session.id)) return
    if (pendingSessionHydrations.current.has(session.id)) return
    pendingSessionHydrations.current.add(session.id)
    void rpc<Session>('session.get', { sessionId: session.id, page: { limit: SESSION_PAGE_LIMIT } }).then((fullSession) => {
      setSnapshot((snapshot) => snapshot ? mergeHydratedSession(snapshot, session.id, fullSession) : snapshot)
    }).catch(() => undefined).finally(() => pendingSessionHydrations.current.delete(session.id))
  }, [])

  /**
   * "Connected" is the socket's word, never an RPC's (reliability audit, item 14).
   * A successful snapshot only proves the daemon answers HTTP; the event stream
   * may still be down. While the shell says the socket is dead the window keeps
   * the disconnected state and its retry poll, and only the shell's own "true"
   * clears it. A window that reloads misses that "true", so "nothing heard yet"
   * still counts as connected.
   */
  const settleConnection = useCallback((reachable: boolean) => {
    if (!reachable || new URLSearchParams(location.search).has('disconnected')) { setConnection('disconnected'); return }
    setConnection(socketLive.current === false ? 'disconnected' : 'connected')
  }, [])

  const refresh = useCallback(async () => {
    if (!inDesktop) return
    if (refreshingRef.current) { refreshAgain.current = true; return }
    refreshingRef.current = true
    hydrating.current = true
    setRefreshing(true)
    await withFinally(async () => { try {
      await ensureDaemon()
      const deletedSessionIds = snapshotRef.current?.deletedSessionIds ?? []
      let next = preserveDeletedSessions(await fetchSnapshot(), deletedSessionIds)
      // The replay is read a page at a time and applied in chunks between paints,
      // so a long absence cannot freeze the window. A trimmed cursor asks for a
      // fresh snapshot instead of a replay.
      const plan = await readReplay((afterSequence) => rpc<{ events?: DaemonEvent[]; replayAvailable?: boolean }>('events.replay', { afterSequence }), next.sequence ?? 0)
      if (plan.freshSnapshot) next = preserveDeletedSessions(await fetchSnapshot(), deletedSessionIds)
      await startDaemonEventStream()
      // Before the replay, so the events land on the whole conversation and not on its last three messages.
      next = keepLoadedTranscripts(next, snapshotRef.current)
      const queued = [...plan.events, ...queuedEvents.current]
        .filter((event) => (event.sequence ?? 0) > (next.sequence ?? 0))
        .sort((a, b) => (a.sequence ?? 0) - (b.sequence ?? 0))
      queuedEvents.current = []
      if (queued.length) await applyReplay(next, queued, (state) => setSnapshot((current) => carryQueues(state, current)))
      else setSnapshot((current) => carryQueues(next, current))
      hydrating.current = false
      queued.forEach(hydrateSessionChange)
      queued.forEach(refreshAppliedModelFromEvent)
      hydrateAgentChanges(queued)
      // Anything that arrived while the replay was being applied is applied now.
      const late = queuedEvents.current
      queuedEvents.current = []
      if (late.length) {
        setSnapshot((current) => late.reduce((state, event) => state ? applyEvent(state, event) : state, current))
        late.forEach(hydrateSessionChange)
        late.forEach(refreshAppliedModelFromEvent)
        hydrateAgentChanges(late)
      }
      settleConnection(true)
      setError(null)
    } catch (reason) {
      hydrating.current = false
      settleConnection(false)
      setError(messageOf(reason))
    } }, () => {
      refreshingRef.current = false
      setRefreshing(false)
      if (refreshAgain.current) {
        refreshAgain.current = false
        window.setTimeout(() => void refresh(), 0)
      }
    })
  }, [hydrateAgentChanges, hydrateSessionChange, refreshAppliedModelFromEvent, settleConnection])

  useEffect(() => {
    if (!inDesktop || companion || !launchVisible) return
    launchAbort.current?.abort()
    const generation = ++launchGeneration.current
    const controller = new AbortController()
    launchAbort.current = controller
    const { signal } = controller
    const timer = window.setTimeout(() => controller.abort(LAUNCH_OVERALL_TIMEOUT_REASON), LAUNCH_TIMEOUTS.overall)
    const publish = (next: LaunchCheck[]) => {
      if ((signal.aborted && signal.reason !== LAUNCH_OVERALL_TIMEOUT_REASON) || generation !== launchGeneration.current) return
      setLaunchChecks(next)
    }
    let checks: LaunchCheck[] = []
    const runSteps = async (steps: Parameters<typeof runLaunchChecks>[0]) => {
      checks = await runLaunchChecks(steps, publish, signal, checks)
      return checks
    }
    const run = async () => {
      setLaunchServiceDown(false)
      setLaunchChecks([])
      await runSteps([{ id: 'service', label: 'Connecting to the Retinue service', timeoutMs: LAUNCH_TIMEOUTS.service, run: async (stageSignal) => {
        await ensureDaemon()
        throwIfLaunchAborted(stageSignal)
        const next = await fetchSnapshot()
        throwIfLaunchAborted(stageSignal)
        setSnapshot((current) => carryQueues(next, current))
        setConnection('connected')
        return 'Connected and loaded the latest state'
      } }])
      if (checks.find((check) => check.id === 'service')?.state === 'failed') { setLaunchServiceDown(true); return }
      if (signal.aborted || generation !== launchGeneration.current) return
      let found: Runtime[] = []
      await runSteps([{ id: 'discovery', label: 'Finding coding agents', timeoutMs: LAUNCH_TIMEOUTS.discovery, run: async (stageSignal) => {
        found = await scanRuntimes()
        throwIfLaunchAborted(stageSignal)
        return found.length ? found.length + (found.length === 1 ? ' coding agent found' : ' coding agents found') : 'No coding agents found'
      } }])
      if (signal.aborted || generation !== launchGeneration.current) return
      const discoveryFailed = checks.find((check) => check.id === 'discovery')?.state === 'failed'
      // A coding agent the owner switched off is not checked at startup (owner, 15 November 2026: Cursor and Grok were).
      const usable = found.filter((runtime) => !runtimeIsOff(runtime))
      const authSteps = discoveryFailed ? [] : usable.map((runtime) => ({
        id: 'auth:' + runtime.id, label: 'Checking ' + providerBrand(runtime.provider).name + ' sign-in', timeoutMs: LAUNCH_TIMEOUTS.agent,
        run: async (stageSignal: AbortSignal) => {
          throwIfLaunchAborted(stageSignal)
          const summary = runtimeAuthSummary(runtime)
          return summary.state === 'authenticated' ? summary.label : summary.state === 'unauthenticated'
            ? 'Warning: ' + providerBrand(runtime.provider).name + ': sign-in required' + (runtime.provider === 'opencode' ? ` (${summary.label})` : '')
            : 'Warning: ' + providerBrand(runtime.provider).name + ': sign-in could not be confirmed' + (runtime.provider === 'opencode' && summary.label !== 'Sign-in status unknown' ? ` (${summary.label})` : '')
        },
      }))
      if (authSteps.length) await runSteps(authSteps)
      if (signal.aborted || generation !== launchGeneration.current) return
      const modelSteps = discoveryFailed ? [] : usable.map((runtime) => ({ id: 'models:' + runtime.id, label: 'Loading ' + providerBrand(runtime.provider).name + ' models', timeoutMs: LAUNCH_TIMEOUTS.models, run: async (stageSignal: AbortSignal) => {
        // Through the shared catalog cache, so the composer and editor pickers open from it.
        const result = await fetchCached<Record<string, unknown>>('runtime.models', { runtimeId: runtime.id })
        void fetchCached('runtime.capabilities', { runtimeId: runtime.id }).catch(() => undefined)
        throwIfLaunchAborted(stageSignal)
        const models = Array.isArray(result.models) ? result.models : Array.isArray(result.items) ? result.items : []
        if (!models.length) return 'Warning: ' + providerBrand(runtime.provider).name + ': models could not be loaded'
        return 'Loaded ' + models.length + ' models'
      } }))
      if (modelSteps.length) await runSteps(modelSteps)
      if (signal.aborted || generation !== launchGeneration.current) return
      await runSteps([{ id: 'usage', label: 'Loading usage and limits', timeoutMs: LAUNCH_TIMEOUTS.usage, run: async (stageSignal) => {
        const now = new Date()
        const from = new Date(now.getFullYear(), now.getMonth(), 1)
        await rpc<Record<string, unknown>>('usage.summary', { from: from.toISOString(), to: now.toISOString() })
        throwIfLaunchAborted(stageSignal)
        return 'Usage and limits are ready'
      } }])
    }
    void run().catch((reason) => {
      if (signal.aborted || generation !== launchGeneration.current) return
      publish([...checks, { id: 'unexpected', label: 'Finishing startup checks', state: 'failed', detail: messageOf(reason) }])
    }).finally(() => window.clearTimeout(timer))
    return () => {
      controller.abort()
      window.clearTimeout(timer)
      if (launchAbort.current === controller) launchAbort.current = null
    }
  }, [companion, launchVisible, launchRunId])

  useEffect(() => {
    if (companion || launchVisible || onboardingVisible || onboardingCompleteThisRun || connection !== 'connected') return
    if (previewMode && new URLSearchParams(location.search).has('demo-first-run')) { setOnboardingVisible(true); return }
    const completeKey = 'retinue.firstRun.complete'
    const hasBlobs = (snapshot?.agents ?? []).length > 0
    const hasSessions = (snapshot?.sessions ?? []).length > 0
    try {
      if (hasBlobs || hasSessions || priorAppUse) {
        localStorage.setItem(completeKey, '1')
        localStorage.setItem('retinue.firstRun.connected', '1')
      }
      else if (localStorage.getItem(completeKey) !== '1') setOnboardingVisible(true)
    } catch { if (!hasBlobs && !hasSessions && !priorAppUse) setOnboardingVisible(true) }
  }, [companion, connection, launchVisible, onboardingVisible, onboardingCompleteThisRun, priorAppUse, snapshot?.agents, snapshot?.sessions])

  useEffect(() => {
    if (companion || launchVisible || onboardingVisible || !pendingCompanionStartup) return
    const hasBlobs = (snapshot?.agents ?? []).length > 0
    let firstRunComplete = false
    try { firstRunComplete = localStorage.getItem('retinue.firstRun.complete') === '1' } catch { /* A blocked store defers companion startup until this run completes onboarding. */ }
    if (!hasBlobs && !firstRunComplete && !onboardingCompleteThisRun) return
    void setCompanionVisibility(true).catch((reason) => setError(messageOf(reason))).finally(() => setPendingCompanionStartup(false))
  }, [companion, launchVisible, onboardingVisible, onboardingCompleteThisRun, pendingCompanionStartup, snapshot?.agents])

  // A new approval pulls focus to its conversation once. After that the user may
  // look at other bots while it waits; the sidebar and tray still flag it.
  // Never mid-sentence (24 December 2026): a request that arrives while the message box has the keyboard and words in it
  // does not move the owner, or the rest of the sentence, and Ctrl+Enter, would go to the other employee. It is drawn
  // here with the name of who asks. The switch is given up, not put off until the box loses the keyboard: that is the
  // first half of every click, so Send or Attach would land in the other conversation. The companion shows every request
  // where it is and leaves the move to the main window: its own move was announced to that window and went round this.
  const focusedPermissions = useRef(new Set<string>())
  /** The request that opened its own conversation: its keys in the message box wait longer (approvalKeys.ts). */
  const movedFor = useRef<string | null>(null)
  useEffect(() => {
    if (companion || !activePermission?.sessionId) return
    // Each request pulls the window to it once, however many are waiting: with one remembered, a third conversation could not be opened.
    if (focusedPermissions.current.has(activePermission.id)) return
    const target = sessions.find((item) => item.id === activePermission.sessionId)
    if (!target || target.archived) return
    const ownerAgent = target.agentId ? (snapshot?.agents ?? []).find((agent) => agent.id === target.agentId) : undefined
    // An archived blob's conversation never pulls focus; its approval stays in the sidebar.
    if (target.agentId && ownerAgent?.archived) return
    const owner = ownerAgent && !ownerAgent.archived ? ownerAgent : undefined
    // Focus has arrived once the approval's conversation is the one on screen.
    if (target.id === selectedSessionId && target.id === activeSessionId && (!owner || owner.id === selectedAgentId)) { focusedPermissions.current.add(activePermission.id); return }
    const box = composerRef.current
    if (box && document.activeElement === box && box.value.trim()) { focusedPermissions.current.add(activePermission.id); return }
    if (target.id !== selectedSessionId) movedFor.current = activePermission.id
    if (owner && owner.id !== selectedAgentId) setSelectedAgentId(owner.id)
    if (target.runtimeId !== selectedRuntimeId) setSelectedRuntimeId(target.runtimeId)
    if (target.id !== selectedSessionId) setSelectedSessionId(target.id)
    if (target.id !== activeSessionId) {
      setActiveSessionId(target.id)
      announceSession(target.id)
      void setActiveRuntime(target.runtimeId)
    }
  }, [activePermission?.id, activePermission?.sessionId, sessions, selectedRuntimeId, selectedSessionId, activeSessionId, selectedAgentId, snapshot?.agents])

  useEffect(() => {
    const deadline = nextPermissionDeadline(snapshot?.permissions ?? [], permissionClock)
    if (deadline === null) return
    const timer = window.setTimeout(() => setPermissionClock(Date.now()), Math.min(Math.max(1, deadline - permissionClock + 1), 2_147_000_000))
    return () => window.clearTimeout(timer)
  }, [snapshot?.permissions, permissionClock])

  const lastOwnerSendRef = useRef<{ sessionId: string | null; hadMessages: boolean; ownerUserCount: number; pendingIds: Set<string>; scrolledPendingCount: number }>({
    sessionId: null,
    hadMessages: false,
    ownerUserCount: 0,
    pendingIds: new Set(),
    scrolledPendingCount: 0
  })

  useLayoutEffect(() => {
    const element = messageListRef.current
    const sessionId = selectedSession?.id ?? null
    const hadMessages = Array.isArray(selectedSession?.messages)
    const ownerUserCount = sessionMessages.filter((message) => {
      if (!isUserMessage(message)) return false
      const kind = String((message.meta as Record<string, unknown> | undefined)?.kind ?? '')
      return !['blob_reply', 'blob_update', 'blob_message', 'delegation', 'auto_retry', 'watchdog_continuation', 'empty_turn_continuation'].includes(kind)
    }).length
    const sessionPendingIds = sessionId && !sideSession ? pendingSends.filter((item) => item.sessionId === sessionId).map((item) => item.id) : []
    const prev = lastOwnerSendRef.current
    let ownerJustSent = false
    if (prev.sessionId !== sessionId) {
      // A conversation opens at its latest message (issue #13): the scroll state of the one
      // left behind never carries over, unless this one was opened to jump to a row.
      const jumping = searchTarget?.sessionId === sessionId || stopTarget?.sessionId === sessionId
      if (!jumping) {
        stickToBottom.current = true
        transcriptAnchor.current = null
        setFarFromBottom(false)
      }
    }
    if (prev.sessionId !== sessionId || (!prev.hadMessages && hadMessages && sessionPendingIds.length === 0)) {
      lastOwnerSendRef.current = { sessionId, hadMessages, ownerUserCount, pendingIds: new Set(sessionPendingIds), scrolledPendingCount: 0 }
    } else {
      const newPendingCount = sessionPendingIds.filter((id) => !prev.pendingIds.has(id)).length
      const addedOwnerUsers = prev.hadMessages ? Math.max(0, ownerUserCount - prev.ownerUserCount) : 0
      const alreadyScrolled = Math.min(addedOwnerUsers, prev.scrolledPendingCount)
      const unannouncedOwnerUsers = addedOwnerUsers - alreadyScrolled
      ownerJustSent = newPendingCount > 0 || unannouncedOwnerUsers > 0
      lastOwnerSendRef.current = {
        sessionId,
        hadMessages: prev.hadMessages || hadMessages,
        ownerUserCount,
        pendingIds: new Set(sessionPendingIds),
        scrolledPendingCount: prev.scrolledPendingCount - alreadyScrolled + newPendingCount
      }
    }
    if (!element) return
    if (ownerJustSent) {
      stickToBottom.current = true
      setFarFromBottom(false)
      const behavior = scrollMotion()
      // The pin below would cut the smooth scroll short, so it waits for it.
      if (behavior === 'smooth') { pinHeldUntil.current = performance.now() + SEND_SCROLL_MS; window.setTimeout(() => { if (stickToBottom.current && messageListRef.current === element) element.scrollTop = element.scrollHeight }, SEND_SCROLL_MS) }
      if (typeof element.scrollTo === 'function') element.scrollTo({ top: element.scrollHeight, behavior })
      else element.scrollTop = element.scrollHeight
      return
    }
    if (stickToBottom.current && performance.now() >= pinHeldUntil.current) element.scrollTop = element.scrollHeight
  }, [selectedSession?.id, selectedSession?.messages, sessionMessages, selectedSession?.tools, selectedSession?.files, selectedSession?.turns, pendingSends, sideSession, messageListNode])
  useEffect(() => { transcriptSessionId.current = selectedSession?.id ?? null }, [selectedSession?.id])
  // While the list is pinned to the bottom, content that grows after the first layout
  // (markdown, images, tool cards, a later page) keeps it there; the owner scrolling
  // up unpins it (onScroll), and this stops at once (issue #13).
  useEffect(() => {
    const list = messageListRef.current
    if (!list || typeof ResizeObserver === 'undefined') return
    const pin = () => { if (stickToBottom.current && performance.now() >= pinHeldUntil.current) list.scrollTop = list.scrollHeight }
    const observer = new ResizeObserver(pin)
    for (const child of Array.from(list.children)) observer.observe(child)
    return () => observer.disconnect()
  }, [selectedSession?.id, sessionMessages.length, messageListNode])
  // A jump to a row outside the mounted page mounts the whole conversation first, synchronously (transcriptWindow.ts).
  useEffect(() => onTranscriptShowAll(() => flushSync(() => setTranscriptPage({ id: transcriptSessionId.current, shown: Number.POSITIVE_INFINITY }))), [])
  // Loading an earlier page keeps the rows the owner was reading where they were.
  useLayoutEffect(() => {
    const node = messageListRef.current
    if (node && transcriptAnchor.current !== null) node.scrollTop = node.scrollHeight - transcriptAnchor.current
    transcriptAnchor.current = null
  }, [transcriptShown])
  // The same hold when that page's rows themselves arrive, after the click that asked for them.
  useLayoutEffect(() => {
    const node = messageListRef.current
    if (node && transcriptLoadAnchor.current !== null) node.scrollTop = node.scrollHeight - transcriptLoadAnchor.current
    transcriptLoadAnchor.current = null
  }, [sessionMessages.length])

  useEffect(() => {
    if (!inDesktop) return
    let unlistenEvents: (() => void) | undefined
    let unlistenConnection: (() => void) | undefined
    let cancelled = false
    void listenForDaemonEvents((event) => {
      suggestionEvent.current?.(event)
      const heardFrom = eventSessionId(event.payload)
      if (heardFrom) noteSessionActivity(heardFrom)
      if (event.type === 'quota.updated') {
        setQuotaRefreshing(false)
        const quota = (event.payload as { quota?: Record<string, unknown> } | null)?.quota
        if (quota && typeof quota.provider === 'string') {
          setSnapshot((current) => {
            if (!current) return current
            const rest = (current.quotas ?? []).filter((item) => !(item.provider === quota.provider && (item.accountId ?? '') === (quota.accountId ?? '')))
            return { ...current, quotas: [...rest, quota] }
          })
        } else {
          // A bare notification (the preview's refresh) still updates the bars.
          void rpc<{ quotas?: Record<string, unknown>[] }>('quota.list').then((result) => {
            if (Array.isArray(result?.quotas)) setSnapshot((current) => current ? { ...current, quotas: mergeQuotas(current.quotas, result.quotas!) } : current)
          }).catch(() => undefined)
        }
      }
      if (event.type === 'project.members.changed') announceMembersChanged()
      // A runtime's model list changed (or the runtime itself did): refresh the shared catalog cache.
      if ((event.type === 'runtime.models.changed' || event.type === 'runtime.changed') && event.payload && typeof event.payload === 'object') {
        const runtimeId = (event.payload as { runtimeId?: unknown; id?: unknown }).runtimeId ?? (event.payload as { id?: unknown }).id
        if (typeof runtimeId === 'string') {
          invalidateCatalog(runtimeId)
          void fetchCached('runtime.models', { runtimeId }, { force: true }).catch(() => undefined)
        }
      }
      if (event.type === 'settings.changed' && event.payload && typeof event.payload === 'object') {
        const payload = event.payload as Record<string, unknown>
        if (typeof payload.key === 'string' && 'value' in payload) applyWindowSetting(payload.key, payload.value)
      }
      if (event.type === 'replay.gap') {
        // The window recovers by taking a fresh snapshot, and it must: the
        // events it missed are gone. A gap usually arrives in a burst (one per
        // dropped frame), so wait a moment and let the burst become one reload.
        queuedEvents.current = []
        hydrating.current = true
        setConnection('disconnected')
        if (gapRefresh.current === 0) {
          gapRefresh.current = window.setTimeout(() => {
            gapRefresh.current = 0
            if (refreshingRef.current) refreshAgain.current = true
            else void refresh()
          }, GAP_RELOAD_DELAY_MS)
        }
      } else if (hydrating.current) queuedEvents.current.push(event)
      else {
        setSnapshot((current) => current ? applyEvent(current, event) : current)
        refreshAppliedModelFromEvent(event)
        hydrateSessionChange(event)
        hydrateAgentChanges([event])
      }
    }).then((stop) => { if (cancelled) stop(); else unlistenEvents = stop })
    void listenForDaemonConnection((connected) => {
      const was = socketLive.current
      socketLive.current = connected
      // The socket is the authority on "connected" (reliability audit, item 14):
      // an RPC success never clears a dropped stream, and only this clears it.
      if (connected && !hydrating.current) {
        setConnection('connected')
        setError(null)
        // A daemon that came back may have missed events while the socket was down.
        if (was === false) {
          hydrating.current = true
          if (refreshingRef.current) refreshAgain.current = true
          else void refresh()
        }
        return
      }
      if (!connected) setConnection('disconnected')
    }).then((stop) => { if (cancelled) stop(); else unlistenConnection = stop })
    return () => { cancelled = true; unlistenEvents?.(); unlistenConnection?.() }
  }, [hydrateAgentChanges, refreshAppliedModelFromEvent, applyWindowSetting])

  useEffect(() => {
    if (!inDesktop || companion || connection !== 'connected') return
    let current = true
    void rpc<{ quotas?: Record<string, unknown>[] }>('quota.list').then((result) => {
      if (current && Array.isArray(result?.quotas)) setSnapshot((snapshot) => snapshot ? { ...snapshot, quotas: mergeQuotas(snapshot.quotas, result.quotas!) } : snapshot)
    }).catch(() => undefined)
    void rpc<{ tasks?: (BackgroundWork & { sessionId: string })[] }>('session.background.list').then((result) => {
      const background: Record<string, BackgroundWork[]> = {}
      for (const { sessionId, ...work } of result?.tasks ?? []) (background[sessionId] ??= []).push(work)
      if (current) setSnapshot((snapshot) => snapshot ? { ...snapshot, background } : snapshot)
    }).catch(() => undefined)
    return () => { current = false }
  }, [companion, connection])

  // A named account's label beside its provider: the usage surfaces read the
  // same account list Settings shows. Re-read after Settings closes, because
  // that is where an account is renamed or added.
  useEffect(() => {
    if (companion || connection !== 'connected' || settingsSheet) return
    let current = true
    void rpc<{ accounts?: QuotaAccount[] }>('account.list').then((reply) => {
      if (current) setUsageAccounts(reply?.accounts ?? [])
    }).catch(() => undefined)
    return () => { current = false }
  }, [companion, connection, settingsSheet])

  useEffect(() => {
    if (!inDesktop || companion) return
    let cancelled = false
    let unlistenPause: (() => void) | undefined
    let unlistenNotice: (() => void) | undefined
    let unlistenQuit: (() => void) | undefined
    void listenNative('retinue-quit-requested', () => setQuitPrompt(true)).then((stop) => { if (cancelled) stop(); else unlistenQuit = stop })
    void listenNative<string>('retinue-tray-notice', (payload) => setError(payload)).then((stop) => { if (cancelled) stop(); else unlistenNotice = stop })
    void listenNative('retinue-pause-all-requested', () => setPauseAllPrompt(true)).then((stop) => { if (cancelled) stop(); else unlistenPause = stop })
    return () => { cancelled = true; unlistenPause?.(); unlistenNotice?.(); unlistenQuit?.() }
  }, [companion])

  const requestQuit = () => { if (countInstallAffectedSessions(snapshot?.sessions ?? [], snapshot?.permissions ?? [])) setQuitPrompt(true); else void quitRetinue() }

  const pauseAllAgents = useCallback(async () => {
    setPauseAllPrompt(false)
    const result = await requestPauseAll(rpc, messageOf)
    if (result.schedulesPaused) setSchedulesPaused(true)
    if (result.tasksPaused) setTasksPaused(true)
    await refresh().catch(() => undefined)
    void refreshTrayMenu().catch(() => undefined)
    if (result.ok) toast(result.message)
    else setError(result.message)
  }, [refresh])

  useEffect(() => {
    if (connection === 'connected') { setReconnectAttempts((current) => current === 0 ? current : 0); return }
    if (!inDesktop) return
    // The shell reconnects the socket itself; this poll is the fallback for a
    // window whose socket never reports back. While the shell says the socket is
    // dead there is no point asking the daemon every 3 s, so it backs off to 10 s.
    let cancelled = false
    let timer = window.setTimeout(function tick() {
      if (cancelled) return
      setReconnectAttempts((current) => current + 1)
      if (!refreshing) void refresh()
      timer = window.setTimeout(tick, socketLive.current === false ? 10_000 : 3_000)
    }, 3000)
    return () => { cancelled = true; window.clearTimeout(timer) }
  }, [connection, refresh, refreshing])

  useEffect(() => {
    if (!inDesktop || connection !== 'connected' || appearanceHydrated.current) return
    appearanceHydrated.current = true
    void rpc<Record<string, unknown>>('settings.get').then((result) => {
      const root = document.documentElement
      const settings = (result.settings && typeof result.settings === 'object' ? result.settings : result) as Record<string, unknown>
      const theme: ThemeChoice = settings['appearance.theme'] === 'dark' || settings['appearance.theme'] === 'light' ? settings['appearance.theme'] : 'system'
      const size: TextSizeChoice = ['small', 'default', 'large', 'larger'].includes(String(settings['appearance.textSize'])) ? settings['appearance.textSize'] as TextSizeChoice : 'default'
      applySurfaceAppearance(root, theme, size, companion)
      try { localStorage.setItem('retinue.appearance', JSON.stringify({ theme, textSize: size })) } catch { /* Daemon settings remain saved. */ }
    }).catch(() => { appearanceHydrated.current = false })
  }, [connection])

  useEffect(() => {
    const media = window.matchMedia('(prefers-color-scheme: light)')
    const change = () => {
      const root = document.documentElement
      if (root.dataset.themeChoice === 'system') {
        if (companion) root.dataset.surfaceTheme = media.matches ? 'light' : 'dark'
        else applyAppearance(root, 'system', (root.dataset.textSize as TextSizeChoice) || 'default')
      }
    }
    media.addEventListener('change', change)
    return () => media.removeEventListener('change', change)
  }, [])

  useEffect(() => {
    if (!inDesktop) return
    let mounted = true
    const connect = async () => {
      if (refreshingRef.current) {
        window.setTimeout(() => { if (mounted) void connect() }, 40)
        return
      }
      refreshingRef.current = true
      hydrating.current = true
      await withFinally(async () => { try {
        await ensureDaemon()
        const deletedSessionIds = snapshotRef.current?.deletedSessionIds ?? []
        let initial = preserveDeletedSessions(await fetchSnapshot(), deletedSessionIds)
        const plan = await readReplay((afterSequence) => rpc<{ events?: DaemonEvent[]; replayAvailable?: boolean }>('events.replay', { afterSequence }), initial.sequence ?? 0)
        if (plan.freshSnapshot) initial = preserveDeletedSessions(await fetchSnapshot(), deletedSessionIds)
        if (!mounted) return
        const storedActive = await getActiveSession()
        const storedRuntime = await getActiveRuntime()
        setActiveSessionId(storedActive)
        setSelectedRuntimeId(storedRuntime)
        // The open conversation's queue can load before this lands (a remount does it); keep it.
        setSnapshot((current) => carryQueues(initial, current))
        settleConnection(true)
        await startDaemonEventStream()
        const missedWhileSubscribing = [...plan.events, ...queuedEvents.current]
          .filter((event) => (event.sequence ?? 0) > (initial.sequence ?? 0))
          .sort((a, b) => (a.sequence ?? 0) - (b.sequence ?? 0))
        queuedEvents.current = []
        if (missedWhileSubscribing.length) await applyReplay(initial, missedWhileSubscribing, (state) => setSnapshot((current) => carryQueues(state, current)))
        hydrating.current = false
        missedWhileSubscribing.forEach(hydrateSessionChange)
        missedWhileSubscribing.forEach(refreshAppliedModelFromEvent)
        hydrateAgentChanges(missedWhileSubscribing)
        const late = queuedEvents.current
        queuedEvents.current = []
        if (late.length) {
          setSnapshot((current) => late.reduce((state, event) => state ? applyEvent(state, event) : state, current))
          late.forEach(hydrateSessionChange)
          late.forEach(refreshAppliedModelFromEvent)
          hydrateAgentChanges(late)
        }
      } catch (reason) {
        hydrating.current = false
        if (mounted) {
          settleConnection(false)
          setError(messageOf(reason))
        }
      } }, () => {
        refreshingRef.current = false
        if (refreshAgain.current) { refreshAgain.current = false; window.setTimeout(() => void refresh(), 0) }
      })
    }
    void connect()
    return () => { mounted = false }
  }, [])

  useEffect(() => {
    if (!inDesktop) return
    let unlisten: (() => void) | undefined
    let cancelled = false
    void listenForActiveRuntime((runtimeId) => {
      const list = snapshotRef.current?.agents ?? []
      const current = list.find((agent) => agent.id === selectedAgentIdRef.current)
      // Runtime echoes are transport state, not a request to select another bot.
      if (!current) setSelectedRuntimeId(runtimeId)
    }).then((stop) => { if (cancelled) stop(); else unlisten = stop })
    return () => { cancelled = true; unlisten?.() }
  }, [])

  useEffect(() => {
    if (!inDesktop) return
    let unlisten: (() => void) | undefined
    let cancelled = false
    void listenForOpenSettings((page) => { if (page) setSettingsInitialPage(page); setSettingsSheet(true) }).then((stop) => { if (cancelled) stop(); else unlisten = stop })
    return () => { cancelled = true; unlisten?.() }
  }, [])

  useEffect(() => {
    if (selectedRuntime && selectedRuntime.id !== selectedRuntimeId) setSelectedRuntimeId(selectedRuntime.id)
  }, [selectedRuntime, selectedRuntimeId])

  useEffect(() => {
    if (selectedRuntime) void setActiveRuntime(selectedRuntime.id)
  }, [selectedRuntime?.id])

  useEffect(() => {
    if (!inDesktop) return
    let unlisten: (() => void) | undefined
    let cancelled = false
    void listenForActiveSession((sessionId) => {
      if (!sessionId) { setActiveSessionId(null); setSideSessionId(null); setSelectedSessionId(null); return }
      const own = announcedSessions.current.indexOf(sessionId)
      if (own >= 0) announcedSessions.current.splice(own, 1)
      const session = snapshotRef.current?.sessions?.find((item) => item.id === sessionId)
      // A deleted or archived conversation must never be adopted: the id can arrive
      // from the companion or the tray after this window has already moved on, and
      // selecting it starts the two windows bouncing between each other.
      if (!session || session.archived) return
      // Side conversations are a main-window view. The companion ignores them
      // entirely: if it adopted one, it would announce it back as active after
      // the main window closed it, and the side chat would reopen at once.
      if (companion && isSideSession(session)) return
      // Opened from outside this window (the tray, a notification, the companion): it must not open behind a page
      // (24 December 2026). The one already open here counts only while this window is in the background, because a
      // companion that has just started names it too. An employee's page with unsaved changes stays.
      const openedElsewhere = own < 0 && (sessionId !== selectedSessionIdRef.current || !document.hasFocus())
      if (openedElsewhere && !(blobPageRef.current && draftDirtyRef.current)) leavePages()
      // A side conversation opens over the current blob; it never switches the
      // selection to the teammate who owns it, so "Close chat" can return.
      if (isSideSession(session)) {
        setActiveSessionId(sessionId)
        setSideSessionId((current) => {
          if (current !== session.id && !current) sideReturn.current = { agentId: selectedAgentIdRef.current, sessionId: null }
          return session.id
        })
        return
      }
      if (session.agentId) {
        const owner = (snapshotRef.current?.agents ?? []).find((agent) => agent.id === session.agentId && !agent.archived)
        // The blob was archived while its conversation id was in flight: ignore it.
        if (!owner) return
        setActiveSessionId(sessionId)
        // Any other conversation becoming active (from the companion or the tray) closes a side view.
        setSideSessionId(null)
        sideReturn.current = null
        setSelectedAgentId(owner.id)
        setSelectedRuntimeId(owner.runtimeId)
        setSelectedSessionId(session.id)
        return
      }
      setActiveSessionId(sessionId)
      setSideSessionId(null)
      sideReturn.current = null
      setSelectedSessionId(session.id)
      const current = (snapshotRef.current?.agents ?? []).find((agent) => agent.id === selectedAgentIdRef.current)
      if (current && current.runtimeId !== session.runtimeId) {
        const next = agentsForRuntime(snapshotRef.current?.agents ?? [], session.runtimeId)[0]
        if (next) { setSelectedAgentId(next.id); setSelectedRuntimeId(next.runtimeId) }
      }
    }).then((stop) => { if (cancelled) stop(); else unlisten = stop })
    return () => { cancelled = true; unlisten?.() }
  }, [])

  useEffect(() => {
    // A local draft is not a stored conversation: the shared active session is
    // left alone, so opening a bot with no conversation cannot round-trip through
    // the companion and pull the selection elsewhere.
    if (isDraftSession(selectedSession)) return
    if (!activeSelectedAgent && selectedSession && selectedSession.runtimeId !== selectedRuntimeId) setSelectedRuntimeId(selectedSession.runtimeId)
    if (selectedSession && selectedSession.id !== activeSessionId) {
      const owner = selectedSession.agentId ? agents.find((agent) => agent.id === selectedSession.agentId) : undefined
      // Never announce a conversation that no longer exists or whose blob was archived.
      if (selectedSession.archived || (selectedSession.agentId && (!owner || owner.archived))) return
      setActiveSessionId(selectedSession.id)
      announceSession(selectedSession.id)
    } else if (!selectedSession && selectedSessionId === null && activeSessionId !== null) {
      setActiveSessionId(null)
      announceSession(null)
    }
  }, [activeSelectedAgent, selectedSession, selectedRuntimeId, activeSessionId, selectedSessionId, agents])

  // A conversation left without a single message is not kept: leaving it
  // removes it, so the list only holds conversations that happened. One with
  // unsent text, an attachment or a quote waiting in its box is kept.
  const sessionsRef = useRef(sessions)
  sessionsRef.current = sessions
  const pendingSendsRef = useRef(pendingSends)
  pendingSendsRef.current = pendingSends
  const lastOpenId = useRef<string | null>(null)
  useEffect(() => {
    const previous = lastOpenId.current
    lastOpenId.current = selectedSession?.id ?? null
    if (!previous || previous === selectedSession?.id || companion) return
    const left = sessionsRef.current.find((session) => session.id === previous)
    if (!left || !isEmptyConversation(left) || pendingSendsRef.current.some((item) => item.sessionId === previous) || getDraft(previous).trim() || heldExtras.current.has(previous)) return
    if ((snapshot?.queues?.[previous]?.items ?? []).length > 0) return
    void rpc('session.delete.schedule', { sessionId: previous }).then(() => {
      setSnapshot((current) => current ? { ...current, sessions: (current.sessions ?? []).filter((session) => session.id !== previous) } : current)
    }).catch(() => undefined)
  }, [selectedSession?.id, companion])

  // Start the open conversation's coding agent a moment after it is shown, so the
  // first message does not wait for it. The daemon refuses side, archived and
  // busy conversations and keeps at most two warmed, so this is cheap to ask.
  const warmSessionId = !companion && connection === 'connected' && selectedSession && !sideSession && !selectedSession.archived && !isEmptyConversation(selectedSession) ? selectedSession.id : null
  useEffect(() => {
    if (!warmSessionId) return
    const timer = window.setTimeout(() => { void rpc('session.warm', { sessionId: warmSessionId }).catch(() => undefined) }, 400)
    return () => window.clearTimeout(timer)
  }, [warmSessionId])

  // When the selected conversation disappears (deleted, or archived elsewhere),
  // choose the next one exactly once: the same blob's next conversation, else the
  // next visible blob's. Every other effect must leave that choice alone.
  useEffect(() => {
    if (!snapshot || !selectionBooted.current || !selectedSessionId) return
    if (sessions.some((session) => session.id === selectedSessionId)) { pendingSessionIds.current.delete(selectedSessionId); return }
    // A conversation this window just created may not be in a snapshot yet: wait
    // for it rather than reading the missing id as a removal. A delete is final,
    // so it falls through to the reconcile below.
    if (pendingSessionIds.current.has(selectedSessionId) && !(snapshot.deletedSessionIds ?? []).includes(selectedSessionId)) return
    pendingSessionIds.current.delete(selectedSessionId)
    const ownerId = sessionOwnersRef.current.get(selectedSessionId) ?? null
    const next = nextSelectionAfterRemoval(sessions, agents, ownerId)
    if (!next) { setSelectedSessionId(null); return }
    const owner = agents.find((agent) => agent.id === next.agentId)
    if (owner) setSelectedRuntimeId(owner.runtimeId)
    setSelectedAgentId(next.agentId)
    setSelectedSessionId(next.sessionId)
  }, [snapshot, sessions, agents, selectedSessionId])

  useEffect(() => {
    if (!snapshot || selectionBooted.current) return
    selectionBooted.current = true
    const list = snapshot.agents ?? []
    const active = activeAgents(list)
    if (!active.length) return
    const storedId = readStoredAgentId()
    const stored = storedId ? active.find((agent) => agent.id === storedId) : undefined
    const onRuntime = selectedRuntimeIdRef.current ? agentsForRuntime(list, selectedRuntimeIdRef.current)[0] : undefined
    const agent = stored ?? onRuntime ?? active[0]
    if (!agent) return
    setSelectedAgentId(agent.id)
    setSelectedRuntimeId(agent.runtimeId)
    const previewParams = previewMode ? new URLSearchParams(location.search) : null
    const previewSessionId = previewParams?.get('preset') === 'message-links' ? 'session-codex' : previewParams?.has('scene') ? 'session-scene' : previewParams?.get('session')
    const linkPreviewSession = previewSessionId ? (snapshot.sessions ?? []).find((session) => session.id === previewSessionId) : undefined
    const storedSession = (snapshot.sessions ?? []).find((session) => session.id === activeSessionIdRef.current)
    const storedOk = !!storedSession && (storedSession.agentId === agent.id || ((storedSession.agentId == null) && storedSession.runtimeId === agent.runtimeId))
    const nextSession = linkPreviewSession ?? (storedOk ? storedSession : agentSessions(snapshot.sessions ?? [], agent.id)[0])
    setSelectedSessionId(nextSession?.id ?? null)
  }, [snapshot])

  useEffect(() => {
    if (!selectionBooted.current) return
    const active = activeAgents(snapshot?.agents ?? [])
    if (selectedAgentId && active.some((agent) => agent.id === selectedAgentId)) writeStoredAgentId(selectedAgentId)
    else if (!selectedAgentId) writeStoredAgentId(null)
  }, [selectedAgentId, snapshot])

  useEffect(() => {
    let focusTimer = 0
    const list = snapshot?.agents ?? []
    const active = activeAgents(list)
    const editorId = blobPage?.mode === 'edit' ? blobPage.agentId : null
    if (selectedAgentId) {
      const current = list.find((agent) => agent.id === selectedAgentId)
      // Restored: archiving them again is a new event.
      if (current && !current.archived) handledArchiveRef.current = null
      if (!current || current.archived) {
        if (handledArchiveRef.current !== selectedAgentId) {
          handledArchiveRef.current = selectedAgentId
          const prior = rosterOrderRef.current.some((agent) => agent.id === selectedAgentId)
            ? rosterOrderRef.current
            : activeAgents(list.map((agent) => agent.id === selectedAgentId ? { ...agent, archived: false } : agent))
          const name = current?.name || prior.find((agent) => agent.id === selectedAgentId)?.name || entityNoun(themeStyle(), { capital: true })
          const next = nextAgentAfterArchive(prior, selectedAgentId)
          const nextSession = next ? agentSessions(snapshot?.sessions ?? [], next.id)[0] ?? null : null
          setRosterAnnouncement(next ? `Archived ${name}. Now showing ${next.name}.` : `Archived ${name}. No ${entityNoun(themeStyle(), { plural: true })} left.`)
          setSelectedAgentId(next?.id ?? null)
          setSelectedSessionId(nextSession?.id ?? null)
          if (next) setSelectedRuntimeId(next.runtimeId)
          focusTimer = window.setTimeout(() => {
            const node = next
              ? document.querySelector<HTMLElement>(`[data-agent-id="${CSS.escape(next.id)}"]`)
              : document.querySelector<HTMLElement>('[data-testid="create-blob"]')
            node?.focus()
          }, 0)
          if (blobPage && blobPage.agentId === selectedAgentId) {
            setArchiveNotice(`Archived “${name}”. Its conversations stay saved. Restore it from Archived employees in your profile menu.`)
            setBlobPage(null)
          }
        }
      }
    }
    if (editorId && editorId !== selectedAgentId) {
      const editor = list.find((agent) => agent.id === editorId)
      if (editor?.archived) {
        setArchiveNotice(`Archived “${editor.name}”. Its conversations stay saved. Restore it from Archived employees in your profile menu.`)
        setBlobPage(null)
      }
    }
    rosterOrderRef.current = active
    return () => window.clearTimeout(focusTimer)
  }, [snapshot, selectedAgentId, blobPage])

  useEffect(() => {
    if (companion || connection !== 'connected') return
    const name = readProfileName()
    if (name) syncProfileName(name)
  }, [companion, connection])

  const doRpc = useCallback(async <T,>(method: string, params: Record<string, unknown> = {}, mapError?: (reason: unknown) => string) => {
    setBusy(true)
    setError(null)
    return withFinally(() => rpc<T>(method, params).catch((reason: unknown) => {
      setError(mapError ? mapError(reason) : messageOf(reason))
      return Promise.reject(reason)
    }), () => setBusy(false))
  }, [])

  const mergeAgent = (agent: Agent) => {
    setSnapshot((current) => current ? {
      ...current,
      agents: [...(current.agents ?? []).filter((item) => item.id !== agent.id), agent]
        .sort((a, b) => a.runtimeId.localeCompare(b.runtimeId) || a.sortOrder - b.sortOrder || a.createdAt.localeCompare(b.createdAt) || a.id.localeCompare(b.id)),
    } : current)
  }

  const openEdit = (agent: Agent) => {
    const next = draftFromAgent(agent)
    setDraft(next)
    setBaseline(next)
    setFormError(null)
    setRemoteNotice(null)
    setBlobPage({ mode: 'edit', agentId: agent.id })
    if (agent.id !== selectedAgentId) {
      setSelectedAgentId(agent.id)
      setSelectedRuntimeId(agent.runtimeId)
      const owned = agentSessions(sessions, agent.id)
      const current = sessions.find((session) => session.id === selectedSessionId)
      if (!current || current.agentId !== agent.id) setSelectedSessionId(owned[0]?.id ?? null)
    }
  }

  const openCreate = (chosenProjectId?: string | null) => {
    const projectId = chosenProjectId === undefined ? activeSelectedAgent?.projectId ?? null : chosenProjectId
    setCreateMenuOpen(false)
    const next = { ...createDraft(runtimes, activeSelectedAgent?.runtimeId ?? selectedRuntime?.id ?? null), projectId: typeof projectId === 'string' ? projectId : null }
    setDraft(next)
    setBaseline(next)
    setFormError(null)
    setRemoteNotice(null)
    setBlobPage({ mode: 'create', agentId: null })
  }

  const restoreMoreFocus = () => window.requestAnimationFrame(() => document.querySelector<HTMLButtonElement>('[aria-label="More options"]')?.focus())
  const restoreCreateFocus = () => window.requestAnimationFrame(() => document.querySelector<HTMLButtonElement>('[data-testid="create-blob"]')?.focus())

  const exportConversation = async (copy: boolean, format: 'markdown' | 'html' = 'markdown') => {
    if (!selectedSession) return
    const text = format === 'html' ? conversationHtml(selectedSession, agentName) : conversationMarkdown(selectedSession, agentName)
    await withFinally(async () => { try {
      if (copy) await navigator.clipboard.writeText(text)
      else if (!inDesktop) {
        // Retinue Web and the preview have no save dialog: the browser downloads the file instead.
        const url = URL.createObjectURL(new Blob([text], { type: format === 'html' ? 'text/html' : 'text/markdown' }))
        const link = document.createElement('a')
        link.href = url
        link.download = format === 'html' ? 'conversation.html' : 'conversation.md'
        link.click()
        window.setTimeout(() => URL.revokeObjectURL(url), 1000)
      } else {
        const selectionToken = await selectMarkdownExportPath(format)
        if (!selectionToken) return
        await writeMarkdownExport(selectionToken, text)
      }
      setError(null)
    } catch (reason) { setError(messageOf(reason)) } }, restoreMoreFocus)
  }

  // Wave 13: a bot is exported with its approved notes, schedules and usable skills, as a backup of one bot.
  // It imports through Settings › Backup, which shows what it holds before anything changes.
  const exportBlob = async (agent: Agent) => {
    try {
      const selectionToken = await selectBackupExportPath(agent.name)
      if (!selectionToken) return
      await writeBackupExport(selectionToken, { agentIds: [agent.id], settings: false })
      setError(null)
    } catch (reason) { setError(messageOf(reason)) }
  }

  const importBlob = async () => {
    setCreateMenuOpen(false)
    try {
      const selectionToken = await selectBlobImportPath()
      if (!selectionToken) { restoreCreateFocus(); return }
      setPendingBlobImport(parseSharedBlob(await readBlobImport(selectionToken)))
      setError(null)
    } catch (reason) {
      setError(messageOf(reason)); restoreCreateFocus()
      // A full bot file (notes and schedules too) imports in Settings › Backup.
      if (messageOf(reason).includes('Settings › Backup')) { setSettingsInitialPage('Backup'); setSettingsSheet(true) }
    }
  }

  // Browser preview only: /?preview-import opens the import dialog with a sample blob file.
  const previewImportStarted = useRef(false)
  useEffect(() => {
    if (previewMode && !companion && new URLSearchParams(location.search).has('preview-usage')) setAnalyticsOpen(true)
  }, [companion])
  useEffect(() => {
    if (!previewMode || companion || previewImportStarted.current || !snapshot || !new URLSearchParams(location.search).has('preview-import')) return
    previewImportStarted.current = true
    void importBlob()
  })
  // Browser preview only: /?open=<screen> goes straight to one screen, for the inspector.
  const previewOpened = useRef(false)
  useEffect(() => {
    if (!previewMode || companion || previewOpened.current || !snapshot) return
    const params = new URLSearchParams(location.search)
    const [what, detail] = (params.get('open') ?? '').split(':')
    if (!what) return
    const agent = agents.find((item) => item.id === detail) ?? agents.find((item) => item.id === 'agent-codex') ?? agents[0]
    const needsSession = ['changes', 'pull-request', 'handoff', 'delete-conversation'].includes(what)
    const wanted = params.get('session')
    if (needsSession && (!selectedSession || (wanted && selectedSession.id !== wanted))) return
    previewOpened.current = true
    const open: Record<string, () => void> = {
      settings: () => { setSettingsInitialPage((detail || 'General') as SettingsPageId); setSettingsSheet(true) },
      usage: () => setAnalyticsOpen(true),
      schedules: () => setSchedulesOpen(true),
      tasks: () => setTasksOpen(true),
      group: () => setGroupOpenId(detail || 'group-1'),
      'new-group': () => setGroupCreating(true),
      compare: () => setCompareOpen(true),
      archived: () => setArchivedBotsOpen(true),
      'whats-new': () => setWhatsNewOpen(true),
      shortcuts: () => setShortcutsOpen(true),
      diagnostics: () => setDiagnosticsOpen(true),
      'pause-all': () => setPauseAllPrompt(true),
      quit: () => setQuitPrompt(true),
      search: () => setMessageSearchOpen(true),
      'quick-switcher': () => setQuickSwitcherOpen(true),
      'ask-several': () => setFanoutOpen(true),
      'new-project': () => { void openNewProject() },
      import: () => setImportOpen(true),
      'project-search': () => setProjectSearchOpen(true),
      'project-settings': () => setProjectSettings(projects[0] ?? null),
      'delete-project': () => setProjectDelete(projects[0] ?? null),
      terminal: () => setTerminalDockOpen(true),
      side: () => { if (detail) void openSideConversation(detail) },
      handoff: () => setHandoffOpen(true),
      'more-menu': () => setMoreOpen(true),
      'create-menu': () => setCreateMenuOpen(true),
      inspector: () => setInspectorOpen(true),
      'bot-create': () => openCreate(),
      'bot-edit': () => { if (agent) openEdit(agent) },
      'archive-bot': () => setArchiveTarget(agent ?? null),
      'delete-bot': () => setPurgeTarget(agent ?? null),
      'delete-conversation': () => setSessionDeleteTarget(selectedSession ?? null),
      changes: () => setChangesFor({ sessionId: selectedSession!.id, path: null }),
      'pull-request': () => { void rpc<RepositoryState>('session.repository', { sessionId: selectedSession!.id }).then((repository) => setPullRequestFor({ sessionId: selectedSession!.id, repository })) },
    }
    open[what]?.()
  })
  // Browser preview only: /?preview-settings opens Settings on the General page.
  useEffect(() => {
    if (!previewMode || companion || !new URLSearchParams(location.search).has('preview-settings')) return
    setSettingsInitialPage('General')
    setSettingsSheet(true)
  }, [companion])

  const createImportedBlob = (blob: SharedBlob, runtimeId: string) => {
    const next = createDraft(runtimes, runtimeId)
    next.name = blob.name
    next.description = blob.description
    next.color = blob.colour
    next.look = blob.look
    next.instructions = blob.instructions
    next.model = blob.model
    next.thinking = blob.thinking
    next.serviceTier = blob.speed
    next.approvalMode = blob.defaultApprovalMode ?? null
    setDraft(next)
    setBaseline(next)
    setBlobPage({ mode: 'create', agentId: null })
    setPendingBlobImport(null)
    setFormError(null)
  }

  const closeBlobPage = (focusId: string | null) => {
    setBlobPage(null)
    setFormError(null)
    window.setTimeout(() => {
      const row = focusId ? document.querySelector<HTMLButtonElement>(`[data-agent-id="${CSS.escape(focusId)}"]`) : null
      ;(row ?? document.querySelector<HTMLButtonElement>('[data-testid="create-blob"]'))?.focus()
    }, 0)
  }

  const closeAnalytics = () => {
    setAnalyticsOpen(false)
    window.setTimeout(() => usageLinkRef.current?.focus(), 0)
  }

  const saveBlob = async () => {
    if (!draft || !baseline) return
    const others = activeAgents(bots).filter((agent) => agent.id !== (blobPage?.mode === 'edit' ? blobPage.agentId : undefined)).map((agent) => agent.name)
    if (Object.keys(validateAgentDraft(draft, others)).length > 0) return
    if (blobPage?.mode === 'create' && !draft.model) { setFormError('Choose a concrete model available in this coding agent catalog.'); return }
    const editing = blobPage?.mode === 'edit' ? agents.find((agent) => agent.id === blobPage.agentId) ?? null : null
    try {
      if (!editing) {
        const result = await doRpc<{ agent?: Agent }>('agent.create', createParams(draft, executionGate.current), (reason) => messageForDaemonCode(daemonCodeOf(reason), 'agent.create'))
        let agent = result.agent
        if (!agent?.id) return
        const team = teamParams(draft, { ...draft, role: '', projectId: null, leader: false })
        if (Object.keys(team).length) {
          const updated = await doRpc<{ agent?: Agent }>('agent.team.update', { agentId: agent.id, ...team })
          if (updated.agent?.id) agent = updated.agent
          if (team.leader === true) setSnapshot((current) => current ? { ...current, agents: (current.agents ?? []).map((item) => item.id !== agent!.id && item.leader ? { ...item, leader: false } : item) } : current)
        }
        mergeAgent(agent)
        if (draft.instructions !== baseline.instructions) recordInstructionVersion(agent.id, draft.instructions)
        const next = draftFromAgent(agent)
        setDraft(next)
        setBaseline(next)
        setFormError(null)
        setRemoteNotice(null)
        setSelectedAgentId(agent.id)
        setSelectedRuntimeId(agent.runtimeId)
        setBlobPage({ mode: 'edit', agentId: agent.id })
        return
      }
      const params = updateParams(editing.id, draft, baseline, executionGate.current)
      const team = teamParams(draft, baseline)
      if (Object.keys(params).length === 1 && Object.keys(team).length === 0) return
      // The new icon and colour show at once: the roster, the companion and the
      // sidebar all draw the bot, and waiting for the round trip (which can
      // include a model catalog read) made picking an icon feel stuck. If the
      // save fails, the old look goes back below.
      const showsLook = Object.prototype.hasOwnProperty.call(params, 'look') || Object.prototype.hasOwnProperty.call(params, 'color')
      if (showsLook) mergeAgent({ ...editing, ...(Object.prototype.hasOwnProperty.call(params, 'look') ? { look: draft.look } : {}), ...(Object.prototype.hasOwnProperty.call(params, 'color') ? { color: draft.color } : {}) })
      let agent: Agent | undefined = editing
      if (Object.keys(params).length > 1) {
        {
          const result = await doRpc<{ agent?: Agent }>('agent.update', params, (reason) => messageForDaemonCode(daemonCodeOf(reason), 'agent.update', { archived: editing.archived, sentName: Object.prototype.hasOwnProperty.call(params, 'name') }))
            .catch((reason: unknown) => { if (showsLook) mergeAgent(editing); return Promise.reject(reason) })
          agent = result.agent
        }
      }
      if (agent?.id && Object.keys(team).length) {
        const updated = await doRpc<{ agent?: Agent }>('agent.team.update', { agentId: editing.id, ...team })
        if (updated.agent?.id) agent = updated.agent
        if (team.leader === true) setSnapshot((current) => current ? { ...current, agents: (current.agents ?? []).map((item) => item.id !== editing.id && item.leader ? { ...item, leader: false } : item) } : current)
      }
      if (!agent?.id) return
      mergeAgent(agent)
      if (draft.instructions !== baseline.instructions) recordInstructionVersion(agent.id, draft.instructions)
      const next = draftFromAgent(agent)
      setDraft(next)
      setBaseline(next)
      setFormError(null)
      setRemoteNotice(null)
    } catch (reason) {
      const kind = editing ? 'agent.update' : 'agent.create'
      setFormError(messageForDaemonCode(daemonCodeOf(reason), kind, { archived: editing?.archived === true, sentName: editing ? draft.name !== baseline.name : true }))
      setError(null)
    }
  }

  const duplicateAgent = async (agent: Agent) => {
    const name = duplicateAgentName(agent.name, activeAgents(bots).map((item) => item.name))
    try {
      const result = await doRpc<{ agent?: Agent }>('agent.create', duplicateParams(agent, name), (reason) => messageForDaemonCode(daemonCodeOf(reason), 'agent.create'))
      const created = result.agent
      if (!created?.id) return
      mergeAgent(created)
      setSelectedAgentId(created.id)
      setSelectedRuntimeId(created.runtimeId)
      setSelectedSessionId(null)
    } catch (reason) {
      setError(messageForDaemonCode(daemonCodeOf(reason), 'agent.create'))
    }
  }

  const confirmArchive = async () => {
    const agent = archiveTarget
    if (!agent) return
    setArchiveTarget(null)
    try {
      if (experiments.undo) await archiveBlob(agent)
      else await deleteAgent(agent)
    } catch (reason) {
      setError(messageForDaemonCode(daemonCodeOf(reason), 'agent.delete'))
    }
  }

  /** One conversation per blob: "new" opens it, or asks before starting fresh. */
  /**
   * A new conversation with the bot, next to the existing ones (nothing is
   * archived). Its coding agent starts with the first message, and it is
   * removed again if it is left with nothing said. An empty open conversation
   * is reused instead of adding another.
   */
  /** `projectId`: a project to start in, null for no project, or undefined for the bot's default (Phase 1A). */
  const newSession = (agentId?: string, _anchor?: HTMLElement | null, projectId?: string | null) => {
    const agent = agents.find((item) => item.id === (agentId ?? activeSelectedAgent?.id) && !item.archived)
    const runtime = agent ? runtimes.find((item) => item.id === agent.runtimeId) : null
    if (!agent || connection !== 'connected' || !runtimeUsable(runtime)) return
    const current = agent.id === activeSelectedAgent?.id ? selectedSession : mainSessionFor(sessions, agent.id)
    // An empty conversation is reused, unless the owner asked for a different project than the one it is in.
    const sameProject = projectId === undefined || (current ? (projectOfSession(current, projects)?.id ?? null) === projectId : false)
    if (current && sameProject && !isSideSession(current) && (current.messages ?? []).length === 0 && current.agentId === agent.id) { selectAgent(agent); return }
    void createConversation(agent, { projectId })
  }
  const createConversation = async (agent: Agent, options: { quiet?: boolean; projectId?: string | null; onFailure?: (message: string) => void } = {}): Promise<Session | null> => {
    if (ensuringConversation.current.has(agent.id)) return null
    ensuringConversation.current.add(agent.id)
    return withFinally(async () => { try {
      const result = await rpc<{ session?: Session }>('agent.conversation.create', { agentId: agent.id, ...(options.projectId !== undefined ? { projectId: options.projectId } : {}) })
      if (!result.session?.id) return null
      // A new conversation has nothing in it yet; saying so lets the empty rules apply at once.
      upsertSession({ ...result.session, messages: result.session.messages ?? [] })
      pendingSessionIds.current.add(result.session.id)
      setSideSessionId(null)
      setSelectedAgentId(agent.id)
      setSelectedSessionId(result.session.id)
      announceSession(result.session.id)
      if (!options.quiet) setRosterAnnouncement(`Started a new conversation with ${agent.name}.`)
      requestAnimationFrame(() => composerRef.current?.focus())
      return result.session
    } catch (reason) { options.onFailure?.(messageOf(reason)); if (!options.quiet) setError(messageOf(reason)); return null } }, () => { ensuringConversation.current.delete(agent.id) })
  }
  /** "Continue in a new conversation" on a full one: the daemon's own summary waits in the message box, unsent. */
  const continueInNewConversation = async () => {
    const from = selectedSession, agent = activeSelectedAgent
    if (!from || !agent) return
    try {
      const { draft: summary } = await rpc<{ draft?: string }>('session.handoff.draft', { fromSessionId: from.id })
      const created = await createConversation(agent)
      if (created && typeof summary === 'string') saveDraft(created.id, summary)
    } catch (reason) { setError(messageOf(reason)) }
  }
  /** A new conversation holding this one's messages, up to `messageId` when there is one. This one is left as it is. */
  const branchConversation = async (sessionId: string, messageId?: string, text?: string) => {
    const agent = activeSelectedAgent
    if (!agent) return
    try {
      const { session } = await rpc<{ session: Session }>('session.branch', { sessionId, ...(messageId ? { messageId } : {}) })
      upsertSession(session)
      pendingSessionIds.current.add(session.id)
      if (text) saveDraft(session.id, text)
      setSideSessionId(null)
      setSelectedAgentId(agent.id)
      setSelectedSessionId(session.id)
      announceSession(session.id)
      setRosterAnnouncement(`Started a branch of this conversation with ${agent.name}.`)
      requestAnimationFrame(() => composerRef.current?.focus())
    } catch (reason) { setError(messageOf(reason)) }
  }
  const renameConversation = async (session: Session, title: string) => {
    try { await rpc('session.rename', { sessionId: session.id, title }); await refresh() } catch (reason) { setError(messageOf(reason)) }
  }
  /** "Ask the CEO" on a failed turn: the daemon opens a CEO conversation with the facts of the failure (owner, 9 November 2026).
   * The daemon picks a working model for that one conversation when the CEO's own is failing (owner, 16 December 2026);
   * with none ready, the CEO's own conversation opens with the facts in its message box (owner, 14 December 2026). */
  const askCeoToTroubleshoot = async (sessionId: string, turnId: string | null, choice: { fallback?: boolean } = {}) => {
    const ceo = managerOf(agents)
    const openWithFacts = async () => {
      if (!ceo) return
      const failing = sessions.find((item) => item.id === sessionId)
      let facts = ''
      try { if (turnId) facts = (await rpc<{ text?: string }>('turn.errorDetails', { sessionId, turnId }))?.text ?? '' } catch { facts = '' }
      const own = sessions.filter((item) => item.agentId === ceo.id && !item.archived).sort((a, b) => String(b.updatedAt ?? '').localeCompare(String(a.updatedAt ?? '')))[0]
      if (!own) { leavePages(); selectAgent(ceo); return }
      setStoredDraft(own.id, `A turn failed in "${failing?.title ?? 'a conversation'}". What should I do?${facts ? `\n\n\`\`\`\n${facts}\n\`\`\`` : ''}`)
      leavePages(); selectAgent(ceo); selectConversation(own)
    }
    if (choice.fallback) { await openWithFacts(); return }
    try {
      const result = await rpc<{ sessionId?: string; runtimeId?: string }>('manager.troubleshoot', { sessionId, ...(turnId ? { turnId } : {}) })
      // A new conversation is loaded before it is shown, so the CEO's view finds it.
      if (result.sessionId && !sessions.some((item) => item.id === result.sessionId)) await refresh()
      const opened = result.sessionId ? ({ id: result.sessionId, runtimeId: result.runtimeId ?? ceo?.runtimeId ?? '', agentId: ceo?.id ?? null } as Session) : null
      if (ceo && opened) { leavePages(); selectAgent(ceo); selectConversation(opened) }
    } catch (reason) {
      // A daemon that refuses because the CEO cannot read this still lets the owner ask it by hand. The desktop shell
      // passes only `code: message`, so the refusal is recognised by the daemon's own sentence (troubleshoot.rs).
      if (/cannot investigate this turn|refus|unhealthy|no healthy|same provider/i.test(messageOf(reason))) { await openWithFacts(); return }
      setError(messageOf(reason))
    }
  }
  /** Clicking an employee or conversation in the sidebar leaves any page (settings, tasks, usage, an employee's page) for that chat (owner, 9 November 2026). */
  // Professional mode: a new chat on another machine, started there by its own daemon and opened as a tab here.
  const startRemoteChat = async (machine: Machine, bot: MachineBot) => {
    try {
      const reply = await rpc<{ sessionId?: string; session?: { id?: string } }>('machine.start', { machineId: machine.id, agentId: bot.id })
      const id = reply?.sessionId ?? reply?.session?.id ?? null
      if (!id) return
      rememberRemoteTab(machine.id, bot.id, id, { title: 'New chat', provider: bot.provider ?? null, machineName: machine.name })
      setMachineView({ machineId: machine.id, botId: bot.id, sessionId: id })
    } catch (reason) { setDeliveryNotice(reason instanceof Error ? reason.message : `${machine.name} didn't start a chat.`) }
  }
  /** Unsaved edits on an employee's page are asked about before anything takes the page away, as its own Back does (25 December 2026). */
  const afterEdits = (go: () => void) => { if (blobPageRef.current && draftDirtyRef.current) setLeaveAsk(() => go); else go() }
  const leavePages = () => { setGroupOpenId(null); setTeamPage(null); setAnalyticsOpen(false); setSchedulesOpen(false); setTasksOpen(false); setCompareOpen(false); setBlobPage(null); setSettingsSheet(false); setMachineView(null) }
  const selectConversation = (session: Session) => { setGroupOpenId(null);
    setStopTarget(['error', 'failed'].includes(String(session.state)) ? { sessionId: session.id } : null)
    setTeamPage(null)
    setSideSessionId(null)
    setSelectedSessionId(session.id)
    setProOpenNonce((value) => value + 1)
    announceSession(session.id)
  }

  const archiveConversation = async (session: Session) => {
    try {
      const result = await rpc<{ session?: Session }>('session.archive', { sessionId: session.id, archived: true })
      const saved = result.session
      setSnapshot((current) => current ? { ...current, sessions: (current.sessions ?? []).map((item) => item.id === session.id ? { ...item, ...(saved ?? {}), archived: true } : item) } : current)
      // The reconcile effect moves the selection once, from the now-archived id.
    } catch (reason) { setError(messageOf(reason)) }
  }

  // The pill flips at once; the daemon's answer replaces it, and a failure puts it back.
  const setPlanMode = async (enabled: boolean): Promise<boolean> => {
    if (!selectedSession) return false
    const before = selectedSession
    const optimistic: Session = { ...before, modelLock: { ...(before.modelLock ?? {}), planMode: enabled } }
    setSnapshot((current) => current ? mergeHydratedSession(current, before.id, optimistic) : current)
    try {
      const result = await rpc<{ session?: Session }>('session.model.update', { sessionId: before.id, planMode: enabled })
      if (result.session?.id) setSnapshot((current) => current ? mergeHydratedSession(current, result.session!.id, result.session!) : current)
      return true
    } catch (reason) {
      setSnapshot((current) => current ? mergeHydratedSession(current, before.id, before) : current)
      setError(messageOf(reason))
      return false
    }
  }
  const approvePlan = async () => {
    if (!selectedSession) return
    if (!await setPlanMode(false)) return
    // The approval did not arrive: the plan still waits, so plan mode comes back and the error stays on screen.
    try { await doRpc('session.prompt', { sessionId: selectedSession.id, text: 'Approved. Go ahead and implement the plan.' }) } catch { await setPlanMode(true); return }
    await refresh().catch(() => undefined)
  }
  const answerQuestion = async (permission: PermissionRequest, answers: Record<string, string[]> | null) => {
    try {
      await doRpc('permission.reply', { permissionId: permission.id, choice: answers ? 'answer' : 'dismiss', ...(answers ? { answers } : {}) })
      await refresh()
      return true
    } catch (reason) { await refresh(); setError(messageOf(reason)); return false }
  }
  const pickProject = (project: Project) => {
    if (!hashRef) return
    const caret = composerRef.current?.selectionStart ?? composer.length
    setComposer(`${composer.slice(0, hashRef.start)}#${project.name} ${composer.slice(caret)}`)
    // `sendPrompt` reads the project back from these words (`projectNamedInText`),
    // so the daemon needs no model judgement to know where the work belongs.
    setHashRef(null)
    requestAnimationFrame(() => { const node = composerRef.current; if (!node) return; const position = hashRef.start + project.name.length + 2; node.focus(); node.setSelectionRange(position, position) })
  }
  const pickMention = (agent: Agent) => {
    if (!mention) return
    const caret = composerRef.current?.selectionStart ?? composer.length
    // Owner decision, 1 November 2026: naming a bot opens the project step at
    // once, as `#`, so "ask Vex to…" ends with a project rather than the bot's
    // own last-used folder. Typing on filters the list; a word no project fits, a
    // space, Escape or sending takes this `#` back out (`leaveProjectStep`).
    const askProject = projects.length > 0
    const next = `${composer.slice(0, mention.start)}@${agent.name}${askProject ? ' #' : ' '}${composer.slice(caret)}`
    setComposer(next)
    setMention(null)
    if (askProject) setHashRef({ start: mention.start + agent.name.length + 2, query: '', index: 0, auto: true })
    requestAnimationFrame(() => { const node = composerRef.current; if (!node) return; const position = mention.start + agent.name.length + 3; node.focus(); node.setSelectionRange(position, position) })
  }
  const pickFileMention = (file: FileMatch) => {
    if (!mention) return
    const caret = composerRef.current?.selectionStart ?? composer.length
    const next = `${composer.slice(0, mention.start)}@${file.path} ${composer.slice(caret)}`
    setComposer(next)
    setMention(null)
    requestAnimationFrame(() => { const node = composerRef.current; if (!node) return; const position = mention.start + file.path.length + 2; node.focus(); node.setSelectionRange(position, position) })
  }
  /** Adds `@path:line` where the owner is typing, from the project search. */
  const insertReference = (reference: string) => {
    const caret = composerRef.current?.selectionStart ?? composer.length
    const before = composer.slice(0, caret)
    const lead = before && !/\s$/.test(before) ? ' ' : ''
    const inserted = `${lead}@${reference} `
    setComposer(`${before}${inserted}${composer.slice(caret)}`)
    requestAnimationFrame(() => { const node = composerRef.current; if (!node) return; const position = caret + inserted.length; node.focus(); node.setSelectionRange(position, position) })
  }
  /** Runs an action chosen from the `/` menu. These never send a message. */
  const runSlashAction = (action: SlashItem['action']) => {
    if (!action) return
    if (action === 'plan') void setPlanMode(!planOn)
    else if (action === 'new') newSession()
    else if (action === 'model' || action === 'effort') requestExecutionPicker(action)
    else if (action === 'rename' && selectedSession) setTextPrompt({ title: 'Rename conversation', label: 'Conversation name', value: selectedSession.title?.trim() ?? '', confirmLabel: 'Rename', onSubmit: (title: string) => renameConversation(selectedSession, title) })
    else if (action === 'export' && selectedSession) void exportConversation(false)
  }
  /** Picks a `/` menu row: actions run at once; a skill or Manager command attaches to the message. */
  const pickSlash = (item: SlashItem) => {
    const caret = composerRef.current?.selectionStart ?? composer.length
    const token = slash
    const withoutToken = token ? `${composer.slice(0, token.start)}${composer.slice(Math.min(caret, token.start + 1 + token.query.length))}` : composer
    setSlash(null)
    if (item.kind === 'action') {
      setComposer(withoutToken)
      // `/help` keeps the menu open as a list of every command.
      if (item.action === 'help') { setSlash({ start: withoutToken.length, query: '', index: 0 }); return }
      runSlashAction(item.action)
      requestAnimationFrame(() => composerRef.current?.focus())
      return
    }
    setSlashCommand({ kind: item.kind, name: item.name })
    setComposer(withoutToken)
    requestAnimationFrame(() => composerRef.current?.focus())
  }
  // One message that cannot be drawn shows as plain text, and the rest of the conversation stays.
  const renderText = (text: string) => <ErrorBoundary fallback={<p className="message-plain">{text}</p>}><SafeMessageText text={text} /></ErrorBoundary>
  /** Team messages render as chips and cards instead of chat bubbles. */
  const teamItem = (message: Record<string, unknown>, key: string) => {
    const meta = (message.meta && typeof message.meta === 'object' ? message.meta : null) as { kind?: string; direction?: string; peerAgentId?: string; peerName?: string; fromAgentId?: string; fromName?: string; sideSessionId?: string; topic?: string; proposalKind?: string } | null
    const role = String(message.role ?? '')
    const text = typeof message.content === 'string' ? message.content : ''
    if (role === 'notice' && meta?.kind === 'delegation') {
      const peerId = meta.peerAgentId
      return <DelegationChip key={key} peer={agents.find((agent) => agent.id === peerId)} name={meta.peerName ?? 'Teammate'} topic={typeof meta.topic === 'string' ? meta.topic : undefined} failed={meta.direction === 'failed'} detail={meta.direction === 'failed' ? text : undefined} text={text} onOpenConversation={meta.sideSessionId ? () => openSideConversation(meta.sideSessionId) : peerId ? () => openBlobConversation(peerId) : undefined} />
    }
    if (role === 'user' && meta?.kind === 'blob_update') {
      const update = meta as { fromAgentId?: string; fromName?: string; sideSessionId?: string; requestKind?: string; title?: string }
      return <UpdateChip key={key} from={agents.find((agent) => agent.id === update.fromAgentId)} name={update.fromName ?? 'Teammate'} kind={update.requestKind === 'question' ? 'question' : 'approval'} title={typeof update.title === 'string' ? update.title : undefined} onOpenConversation={update.sideSessionId ? () => openSideConversation(update.sideSessionId) : undefined} />
    }
    if (role === 'user' && meta?.kind === 'blob_reply') {
      const fromId = meta.fromAgentId
      return <ReplyChip key={key} from={agents.find((agent) => agent.id === fromId)} name={meta.fromName ?? 'Teammate'} text={text} onOpenConversation={meta.sideSessionId ? () => openSideConversation(meta.sideSessionId) : fromId ? () => openBlobConversation(fromId) : undefined} />
    }
    if (role === 'notice' && meta?.kind === 'blob_created') {
      const createdId = (message.meta as { agentId?: unknown }).agentId
      const created = typeof createdId === 'string' ? agents.find((agent) => agent.id === createdId) : undefined
      const name = created?.name ?? (typeof (message.meta as { name?: unknown }).name === 'string' ? String((message.meta as { name?: unknown }).name) : 'Teammate')
      const detail = [created?.role?.trim(), created?.projectId ? projects.find((project) => project.id === created.projectId)?.name : null].filter(Boolean).join(' · ')
      return <CreatedBotChip key={key} agent={created} name={name} detail={detail || undefined} onOpen={created && !created.archived ? () => openBlobConversation(created.id) : undefined} />
    }
    if (role === 'user' && meta?.kind === 'group_turn') {
      return <GroupTurnCard key={key} id={`conversation-message-${encodeURIComponent(key)}`} meta={message.meta as Record<string, unknown>} prompt={text} onOpenLink={(url) => void openSafeLink(url)} onOpenGroup={(groupId) => { leavePages(); setGroupOpenId(groupId) }} />
    }
    if (role === 'user' && meta?.kind === 'blob_message') {
      const from = agents.find((agent) => agent.id === meta.fromAgentId)
      return <article key={key} id={`conversation-message-${encodeURIComponent(key)}`} className="message-row agent group-start side-peer" aria-label={from ? peerName(from, 'Teammate') : meta.fromName ?? 'Teammate'}>
        <div className="message-content"><span className="message-author">{peerArt(from)}{from ? peerName(from, 'Teammate') : meta.fromName ?? 'Teammate'}</span><div className="message-bubble">{renderText(text)}</div></div>
      </article>
    }
    if (sideSession && role === 'assistant' && text.trim()) {
      return <article key={key} id={`conversation-message-${encodeURIComponent(key)}`} className="message-row agent group-start side-peer side-target" aria-label={peerName(sideAgent, 'Teammate')}>
        <div className="message-content"><span className="message-author target">{peerArt(sideAgent)}{peerName(sideAgent, 'Teammate')}</span><div className="message-bubble">{renderText(text)}</div></div>
      </article>
    }
    if (role === 'plan') {
      const planStepList = planSteps(text)
      const planIndex = (selectedSession?.messages ?? []).findIndex((item) => item.id === message.id)
      const laterAssistant = planIndex < 0 ? [] : (selectedSession?.messages ?? []).slice(planIndex + 1).filter((item) => item.role === 'assistant').map((item) => String(item.content ?? ''))
      return <PlanCard key={key} steps={planStepList} progress={planProgress(planStepList, laterAssistant)} text={text} renderText={renderText} canApprove={!sideSession && planOn && !sessionBusy && message.id === latestPlanId} onApprove={() => void approvePlan()} onRevise={() => composerRef.current?.focus()} />
    }
    if (role === 'notice' && meta?.kind === 'auto_retry') {
      const retryMeta = message.meta as { status?: unknown; itemId?: unknown }
      const pending = typeof retryMeta.itemId === 'string' && !!promptQueue?.items.some((entry) => entry.kind === 'retry' && entry.id === retryMeta.itemId)
      return <AutoRetryNotice key={key} id={`conversation-message-${encodeURIComponent(key)}`} text={text} status={String(retryMeta.status ?? '')} onCancel={pending ? cancelAutoRetry : undefined} />
    }
    if (role === 'user' && isAutoContinue(meta?.kind)) {
      return <div key={key} className="team-chip-row"><span className="team-notice"><RotateCw size={11} aria-hidden="true" />Continuing automatically</span></div>
    }
    // 14 December 2026: the daemon's one follow-up after a turn that ended with no reply and no tool call. It is
    // Retinue's message, not the owner's, so it reads as a chip; the notice beside it says why.
    if (role === 'user' && meta?.kind === 'empty_turn_continuation') {
      return <div key={key} className="team-chip-row"><span className="team-notice"><RotateCw size={11} aria-hidden="true" />Asked it to continue once</span></div>
    }
    if (role === 'notice' && meta?.kind === 'usage_limit') return <UsageLimitNotice key={key} id={`conversation-message-${encodeURIComponent(key)}`} text={text} resetAt={(message.meta as { resetAt?: unknown }).resetAt} guessed={(message.meta as { guessed?: unknown }).guessed} />
    if (role === 'notice' && meta?.kind === 'background_work') return <div key={key} className="team-chip-row"><span className="team-notice">{backgroundWorkText(message.meta, text)}</span></div>
    if (role === 'notice' && meta?.kind === 'context_reset') {
      return <ContextResetDivider key={key} id={`conversation-message-${encodeURIComponent(key)}`} text={text} lost={(message.meta as { contextLost?: unknown }).contextLost === true} />
    }
    const generated = role === 'notice' ? generatedImageMeta(message.meta) : null
    if (generated) return <GeneratedImage key={key} id={`conversation-message-${encodeURIComponent(key)}`} sessionId={(sideSession ?? selectedSession)?.id} meta={generated} />
    if (role === 'notice' && meta?.kind === 'pull_request' && typeof (message.meta as { url?: unknown }).url === 'string') {
      const url = (message.meta as { url: string }).url
      const newest = [...(sideSession ?? selectedSession)?.messages ?? []].reverse().find((item) => (item.meta as { kind?: unknown } | undefined)?.kind === 'pull_request')
      const at = (sideSession ?? selectedSession)?.id
      return <PullRequestNotice key={key} url={url} sessionId={at ?? ''} watch={!!at && newest?.id === message.id} onFix={(prompt) => { if (at) void sendReviewComments(at, prompt).catch((reason) => setError(friendlyErrorText(reason instanceof Error ? reason.message : String(reason)))) }} />
    }
    if (role === 'notice' && meta?.kind === 'proposal' && meta.proposalKind === 'hire') {
      // With agent ids the notice wears the hired employee's face; without them
      // the chip renders the same plain notice as before.
      return <HireNoticeChip key={key} text={text} meta={message.meta} agents={agents} />
    }
    if (role === 'notice') {
      const failed = failedNoticeParts(text, message.meta)
      if (failed) return <FailedNotice key={key} id={`conversation-message-${encodeURIComponent(key)}`} {...failed} />
      return <div key={key} className="team-chip-row"><span className="team-notice">{text}</span></div>
    }
    return null
  }

  const stageMessageReply = (message: Record<string, unknown>) => {
    if (!selectedSession || sideSession) return
    const messageId = typeof message.id === 'string' ? message.id : ''
    const text = originalMessageText(message.content ?? message.text)
    if (!messageId || !text.trim()) { setError('This message has no text to quote.'); return }
    const author = message.role === 'user' ? 'You' : agentName
    const target: ReplyTarget = { sourceSessionId: selectedSession.id, messageId, author, excerpt: messageExcerpt(text) }
    replyTargetRef.current = target
    setReplyTarget(target)
    requestAnimationFrame(() => composerRef.current?.focus())
  }

  const promptForRetry = (message: Record<string, unknown>) => {
    const text = originalMessageText(message.content ?? message.text)
    const meta = message.meta && typeof message.meta === 'object' ? message.meta as Record<string, unknown> : {}
    const rawReply = meta.replyTo && typeof meta.replyTo === 'object' ? meta.replyTo as Record<string, unknown> : null
    const replyTo = rawReply && typeof rawReply.sourceSessionId === 'string' && typeof rawReply.messageId === 'string' && typeof rawReply.author === 'string' && typeof rawReply.excerpt === 'string'
      ? { sourceSessionId: rawReply.sourceSessionId, messageId: rawReply.messageId, author: rawReply.author, excerpt: rawReply.excerpt }
      : null
    const references = Array.isArray(message.references) ? message.references.filter((item): item is { id: string; title: string } => !!item && typeof item === 'object' && typeof item.id === 'string' && typeof item.title === 'string') : []
    const attachments = Array.isArray(message.attachments) ? message.attachments.filter((item): item is { name: string; path: string } => !!item && typeof item === 'object' && typeof item.name === 'string' && typeof item.path === 'string') : []
    return { text, references, attachments, replyTo }
  }

  /** Sends a message again with everything that went with it the first time. */
  const sendAgain = (sessionId: string, { text, references, attachments, replyTo }: ReturnType<typeof promptForRetry>, method: 'session.prompt' | 'session.queue.add' = 'session.prompt') =>
    doRpc(method, {
      sessionId,
      text,
      ...(references.length ? { conversationRefs: references.map((reference) => reference.id) } : {}),
      ...(replyTo ? { replyTo: { sourceSessionId: replyTo.sourceSessionId, messageId: replyTo.messageId } } : {}),
      ...(attachments.length ? { attachments: attachments.map((attachment) => ({ path: attachment.path, name: attachment.name })) } : {}),
    }).then(refresh)
  const retryPrompt = (sessionId: string, prompt: ReturnType<typeof promptForRetry>) => { void sendAgain(sessionId, prompt).catch(() => undefined) }

  /** A message put into a running turn that ended before the coding agent read it: said under the message, with a way to send it again. */
  const [sentAgain, setSentAgain] = useState<ReadonlySet<string>>(new Set())
  const unreadNote = (message: Record<string, unknown>) => {
    const meta = message.meta && typeof message.meta === 'object' ? message.meta as Record<string, unknown> : {}
    const id = String(message.id ?? '')
    if (meta.kind !== 'steer' || meta.unread !== true || !selectedSession || sideSession) return null
    const at = sessionMessages.findIndex((item) => item.id === message.id), prompt = promptForRetry(message)
    const again = sentAgain.has(id) || sessionMessages.slice(at + 1).some((item) => item.role === 'user' && originalMessageText(item.content ?? item.text) === prompt.text)
    return <><span>{agentName} did not read this before the turn ended.</span>{!again && !!prompt.text && <button type="button" className="queue-link" disabled={busy || !runtimeReady} onClick={() => {
      setSentAgain((current) => new Set(current).add(id))
      void sendAgain(selectedSession.id, prompt, turnLive ? 'session.queue.add' : 'session.prompt').catch(() => setSentAgain((current) => { const next = new Set(current); next.delete(id); return next }))
    }}>Send again</button>}</>
  }

  /** Edit and resend: the latest owner message goes back in the composer. A running turn is stopped first, so the edited text replaces the answer in progress rather than queueing behind it. The agent still remembers the earlier text: this is a new prompt, not a rewrite of history. */
  const [editingLast, setEditingLast] = useState<{ sessionId: string; stopped: boolean } | null>(null)
  const editLastMessage = async (message: Record<string, unknown>) => {
    if (!selectedSession || sideSession) return
    const prompt = promptForRetry(message)
    if (!prompt.text) return
    const session = selectedSession
    const running = ['working', 'starting', 'waiting_permission'].includes(session.state ?? '')
    if (running) {
      if (!(await runStop(session.id))) return // runStop has already said why; the message stays where it was.
    }
    setComposer(prompt.text)
    setConversationRefs(prompt.references)
    clearAttachments()
    replyTargetRef.current = prompt.replyTo
    setReplyTarget(prompt.replyTo)
    setEditingLast({ sessionId: session.id, stopped: running })
    requestAnimationFrame(() => composerRef.current?.focus())
  }
  useEffect(() => { if (editingLast && selectedSession?.id !== editingLast.sessionId) setEditingLast(null) }, [selectedSession?.id, editingLast])
  const editingFromMessage = useRef<string | null>(null)
  useEffect(() => { if (!editingLast) { editingFromMessage.current = null; return } if (editingFromMessage.current === null) { editingFromMessage.current = lastUserMessageId ?? ''; return } if (lastUserMessageId !== editingFromMessage.current) setEditingLast(null) }, [editingLast, lastUserMessageId])

  const openUserMessageMenu = (event: ReactMouseEvent<HTMLElement>, message: Record<string, unknown>) => {
    if (!experiments.messageActions || sideSession || message.role !== 'user' || !selectedSession || typeof message.id !== 'string') return
    const prompt = promptForRetry(message)
    if (!prompt.text) return
    event.preventDefault()
    messageMenuAnchor.current = event.currentTarget
    setMessageMenu({
      x: event.clientX,
      y: event.clientY,
      sessionId: selectedSession.id,
      messageId: message.id,
      ...prompt,
      latest: sessionMessages.filter((item) => item.role === 'user').at(-1)?.id === message.id,
      first: sessionMessages.find((item) => item.role === 'user' || item.role === 'assistant')?.id === message.id && selectedSession.messagesTruncated !== true,
    })
  }

  const closeMessageMenu = (restoreFocus = false) => {
    const anchor = messageMenuAnchor.current
    messageMenuAnchor.current = null
    setMessageMenu(null)
    if (restoreFocus) requestAnimationFrame(() => anchor?.isConnected && anchor.focus({ preventScroll: true }))
  }

  /**
   * Sends without holding the composer: the draft clears at once and the
   * message shows as "Sending…" until the daemon confirms it. The row carries
   * three explicit states: sending, saved (it clears as the daemon's own message
   * appears) and failed (the reason stays on the row, with Try again and Edit).
   * A second message while one is still on its way goes to the queue, like a
   * message sent during a turn.
   */
  const [secretToSend, setSecretToSend] = useState<{ kind: string; key: string | null; dueAt?: string; opposite: boolean } | null>(null)
  const sendPrompt = async (dueAt?: string, opposite = false, secretIsMeant = false) => {
    // The box stays open while another action runs, so the text waits in it instead of going out twice.
    if (busy) return
    const secret = secretIsMeant ? null : pastedSecret(composer)
    if (secret) { setSecretToSend({ kind: secret, key: composerKey, dueAt, opposite }); return }
    // A queued message open in the box is saved back to its row, never sent as a new one.
    if (queueEdit) {
      const edit = queueEdit
      const edited = composer.trim()
      if (!edited || edit.key !== composerKey) return
      setQueueEdit(null)
      setComposer(edit.previous)
      await queueRpc('session.queue.update', { id: edit.id, text: edited, ...(dueAt ? { dueAt } : {}) })
      return
    }
    // The `#` an `@` pick added, still empty, was never part of the message.
    const text = (hashRef?.auto && !hashRef.query && composer[hashRef.start] === '#' ? `${composer.slice(0, hashRef.start)}${composer.slice(hashRef.start + 1)}` : composer).trim()
    const ready = attachments.filter((item) => item.status === 'ready' && item.path)
    // A picked or hand-typed leading `/command` travels as a `command` with the
    // message stored exactly as typed.
    const sentCommand = slashCommand ?? leadingCommand(text, { skills: slashSkills, isManager: activeSelectedAgent?.systemRole === 'manager' })
    const typed = sentCommand && slashCommand ? commandMessage(sentCommand, text) : text
    const sentFiles = localFiles
    const outbound = sentFiles.length ? [typed || (sentFiles.length === 1 ? 'Please look at this local file.' : 'Please look at these local files.'), ...sentFiles.map(fileReferenceText)].join('\n\n') : typed
    if ((!outbound && ready.length === 0 && annotations.length === 0) || clipboardReadPending || attachments.some((item) => item.status === 'staging') || !selectedSession || !runtimeUsable(selectedRuntime)) return
    // The box this text was typed in. Navigation can move on while the conversation is created or the daemon answers, so every later step uses this key, never the open one.
    const originKey = composerKey
    // The first message of a locally drafted conversation is what creates it: the
    // daemon stores the row then (and titles it from this text).
    let target = selectedSession
    if (isDraftSession(target)) {
      const agent = activeSelectedAgent
      const named = projectNamedInText(text, projects)
      if (named && 'ambiguous' in named) { setError(`More than one project answers to #${named.ambiguous}. Rename one or use its full name.`); return }
      // The daemon's own reason, when it gave one (22 November 2026: the generic
      // sentence hid an execution gate that refused every Antigravity employee).
      let failure: string | null = null
      const created = agent ? await createConversation(agent, { quiet: true, projectId: named?.project.id, onFailure: (reason) => { failure = reason } }) : null
      if (!created) { setError(failure ?? 'Could not start the conversation. Try again.'); return }
      target = created
    }
    const sessionId = target.id
    // Only plain messages can steer. Scheduled messages and pending sends keep
    // their durable ordering, and richer messages keep their context in Queue.
    const delivery = busyDelivery(busyMode, opposite, target.state, steerAvailable, !!(ready.length || sentCommand || conversationRefs.length || replyTarget || sentFiles.length || annotations.length))
    const live = ['working', 'starting', 'waiting_permission', 'cancelling'].includes(target.state ?? '')
    // A conversation waiting for its usage limit keeps the message until the limit resets (the daemon owns the timer).
    const waitingForLimit = !dueAt && !live ? limitWaitingUntil(target) : null
    const method = dueAt || waitingForLimit || pendingSends.some((item) => item.sessionId === sessionId) ? 'session.queue.add'
      : live ? delivery.mode === 'steer' ? 'session.steer' : 'session.queue.add' : 'session.prompt'
    const queueIt = method === 'session.queue.add'
    setDeliveryNotice(waitingForLimit ? `Goes out when the usage limit resets, at ${limitResetTime(waitingForLimit)}.` : live && queueIt ? delivery.reason : null)
    const sentReplyTarget = replyTarget
    const sentAnnotations = annotations
    const sentRefs = conversationRefs
    const sentChip = slashCommand
    const sentAttachmentIds = new Set(ready.map((item) => item.id))
    const refs = sentRefs.filter((ref) => outbound.includes(`#${ref.title}`)).map((ref) => ref.id)
    const params = { sessionId, text: outbound, ...(sentCommand ? { command: { kind: sentCommand.kind, name: sentCommand.name } } : {}), ...(dueAt ? { dueAt } : waitingForLimit ? { whenLimitResets: true } : {}), ...(sentAnnotations.length ? { annotations: sentAnnotations } : {}), ...(ready.length ? { attachments: ready.map((item) => ({ path: item.path, name: item.name })) } : {}), ...(refs.length ? { conversationRefs: refs } : {}), ...(sentReplyTarget ? { replyTo: { sourceSessionId: sentReplyTarget.sourceSessionId, messageId: sentReplyTarget.messageId } } : {}), ...(method !== 'session.steer' ? { clientMessageId: newClientMessageId() } : {}) }
    const pendingId = `pending-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`
    const heldId = holdDraft(originKey, text)
    setSlash(null)
    setHashRef(null)
    setSlashCommand(null)
    setConversationRefs([])
    setReplyTarget(null)
    setAnnotations([])
    setAttachments((current) => current.filter((item) => !sentAttachmentIds.has(item.id)))
    setLocalFiles([])
    setLocalFileError(null)
    // Queue and steer calls are not transcript messages, so no pending row stands in for them.
    const pending: PendingSend | null = method === 'session.prompt' ? { id: pendingId, sessionId, text: outbound, attachments: ready.length, at: Date.now(), status: 'sending', method, params, files: ready, originKey, heldId } : null
    if (pending) setPendingSends((current) => [...current, pending])
    setError(null)
    const deliver = deliverPendingSend
    if (!pending) {
      try {
        const sent = await sendWithDelivery(method, params)
        releaseDraft(originKey, heldId)
        for (const item of ready) URL.revokeObjectURL(item.previewUrl)
        if (sent.fallback) setDeliveryNotice('Queued because this turn could not accept steering. It sends after the turn ends.')
        if (sent.queued) void loadQueue(sessionId)
        return sessionId
      } catch (reason) {
        setError(messageOf(reason))
        // Back into the box it came from with everything that went with it, beside anything added there since
        // (24 December 2026). With another conversation open, it waits where that box keeps its attachments.
        if (queueEditRef.current?.key === originKey) { releaseDraft(originKey, heldId); if (text) giveBack(originKey, text) }
        else restoreDraft(originKey, heldId)
        if ([originKey, sessionId].includes(composerKeyRef.current)) {
          setSlashCommand((current) => current ?? sentChip)
          setConversationRefs((current) => [...sentRefs, ...current.filter((ref) => !sentRefs.some((sent) => sent.id === ref.id))])
          setReplyTarget((current) => current ?? sentReplyTarget)
          setAnnotations((current) => [...sentAnnotations, ...current])
          setAttachments((current) => [...ready, ...current.filter((item) => !sentAttachmentIds.has(item.id))])
          setLocalFiles((current) => [...sentFiles, ...current.filter((file) => !sentFiles.some((sent) => sent.path === file.path))])
        } else if (ready.length || sentAnnotations.length || sentReplyTarget || sentFiles.length) {
          const kept = heldExtras.current.get(originKey ?? '')
          heldExtras.current.set(originKey ?? '', { attachments: [...ready, ...(kept?.attachments ?? [])], annotations: [...sentAnnotations, ...(kept?.annotations ?? [])], replyTarget: kept?.replyTarget ?? sentReplyTarget, localFiles: [...sentFiles, ...(kept?.localFiles ?? [])] })
        }
      }
      return
    }
    if (await deliver(pending)) return sessionId
  }

  const sendAndNext = async () => {
    if (sendAndNextPending.current || connection !== 'connected' || busy) return
    const origin = selectedSession?.id
    const rows = conversationNavigation.current?.() ?? []
    const index = rows.findIndex(({ id }) => id === origin)
    const afterOrigin = [...rows.slice(index + 1), ...rows.slice(0, Math.max(index, 0))]
    sendAndNextPending.current = true
    try {
      const sent = await sendPrompt()
      if (!sent || !composerRef.current || (selectedSessionIdRef.current !== origin && selectedSessionIdRef.current !== sent)) return
      const current = new Map(conversationNavigation.current?.().filter((row) => row.needsYou).map((row) => [row.id, row]))
      const next = afterOrigin.find(({ id }) => current.has(id))
      if (next) current.get(next.id)?.open()
    } finally { sendAndNextPending.current = false }
  }

  /** Sends one pending row again, keeping its failure reason when it fails again. */
  /** `confirmResend` is only passed for a row the daemon said may already have been delivered, after the owner chose Send again. */
  const deliverPendingSend = async (item: PendingSend, confirmResend = false) => {
    setPendingSends((current) => current.map((row) => row.id === item.id ? { ...row, status: 'sending', error: undefined, ambiguous: false } : row))
    try {
      const sent = await sendWithDelivery(item.method, confirmResend ? { ...item.params, confirmResend: true } : item.params)
      releaseDraft(item.originKey, item.heldId)
      for (const file of item.files ?? []) URL.revokeObjectURL(file.previewUrl)
      if (sent.fallback) setDeliveryNotice('Queued because this turn could not accept steering. It sends after the turn ends.')
      if (sent.queued) void loadQueue(item.sessionId)
      setPendingSends((current) => current.filter((row) => row.id !== item.id))
      return true
    } catch (reason) {
      // The daemon could not confirm delivery: the message may have reached the bot, so it is never sent again on its own.
      const unknown = daemonCodeOf(reason) === 'delivery_unknown'
      const failure = unknown ? AMBIGUOUS_SEND_COPY : refusalText(reason)
      setPendingSends((current) => current.map((row) => row.id === item.id ? { ...row, status: 'failed', ambiguous: unknown, error: failure } : row))
    }
  }

  /**
   * The owner confirmed the pull request dialog: send the request to this conversation's coding agent as
   * an ordinary message (queued behind a running turn). It rejects with the daemon's reason, so the
   * dialog never reports success for a message that was not accepted. Nothing here touches the repository.
   */
  const requestPullRequest = async (sessionId: string, repository: RepositoryState) => {
    const target = sessions.find((item) => item.id === sessionId)
    if (!target || isDraftSession(target)) throw new Error('Open the conversation first.')
    const live = ['working', 'starting', 'waiting_permission', 'cancelling'].includes(target.state ?? '')
    const sent = await sendWithDelivery(live ? 'session.queue.add' : 'session.prompt', { sessionId, text: pullRequestPrompt(repository) })
    // The daemon's own events carry the message, the turn and the queue: a full
    // snapshot reload here only delayed the dialog by its seconds (2026-11-01).
    if (sent.queued) void loadQueue(sessionId)
  }

  /** Review comments are an ordinary message, queued if the bot is working. */
  const sendReviewComments = async (sessionId: string, text: string) => {
    const target = sessions.find((item) => item.id === sessionId)
    if (!target || isDraftSession(target)) throw new Error('Open the conversation first.')
    const live = ['working', 'starting', 'waiting_permission', 'cancelling'].includes(target.state ?? '')
    const sent = await sendWithDelivery(live ? 'session.queue.add' : 'session.prompt', { sessionId, text })
    // As with a pull request: the live events carry this message.
    if (sent.queued) void loadQueue(sessionId)
  }

  /** Puts a failed message back in the composer so it can be changed and sent again. */
  const editFailedSend = (item: PendingSend) => {
    setPendingSends((current) => current.filter((row) => row.id !== item.id))
    // The text is going back into the box to be edited: the held copy is no longer needed.
    releaseDraft(item.originKey, item.heldId)
    giveBack(item.sessionId, item.text)
    if (item.files?.length) setAttachments((current) => [...(item.files ?? []), ...current.filter((existing) => !(item.files ?? []).some((file) => file.id === existing.id))])
  }

  const clearAttachments = (only?: ReadonlySet<string>) => {
    const removed = only ? attachmentsRef.current.filter((item) => only.has(item.id)) : attachmentsRef.current
    for (const item of removed) URL.revokeObjectURL(item.previewUrl)
    setAttachments((current) => only ? current.filter((item) => !only.has(item.id)) : [])
  }
  /** A picture that finishes while another conversation is open is updated where it waits. */
  const updateAttachment = (id: string, change: Partial<ComposerAttachment>) => {
    const apply = (list: ComposerAttachment[]) => list.map((item) => item.id === id ? { ...item, ...change } : item)
    setAttachments(apply)
    for (const held of heldExtras.current.values()) held.attachments = apply(held.attachments)
  }
  const removeAttachment = (id: string) => setAttachments((current) => current.filter((item) => {
    if (item.id === id) URL.revokeObjectURL(item.previewUrl)
    return item.id !== id
  }))
  const addLocalFile = (file: LocalFileRef) => { setLocalFiles((current) => current.some((item) => item.path === file.path) || current.length >= MAX_LOCAL_FILES ? current : [...current, file]); setLocalFileError(null) }
  /** A dropped file has no path the window can read, so a copy is kept beside the pictures and named in the message. */
  const addDroppedFiles = (files: File[]) => {
    const images = imagesSupported ? files.filter((file) => file.type.startsWith('image/')) : []
    if (images.length) addAttachments(images)
    const key = composerKey
    for (const file of files.filter((item) => !images.includes(item)).slice(0, MAX_LOCAL_FILES)) {
      if (file.size > MAX_DROPPED_FILE_BYTES) { setLocalFileError(`${file.name} is larger than 10 MB. Use Attach, then Local file: that sends its path instead of a copy.`); continue }
      void file.arrayBuffer().then((bytes) => stagePromptFile(new Uint8Array(bytes), file.name)).then((path) => {
        const added = { fileName: file.name, path, sizeBytes: file.size }
        if (composerKeyRef.current === key) { addLocalFile(added); return }
        const held = heldExtras.current.get(key ?? '') ?? { attachments: [], annotations: [], replyTarget: null, localFiles: [] }
        heldExtras.current.set(key ?? '', { ...held, localFiles: [...held.localFiles, added] })
      }).catch((reason) => { if (composerKeyRef.current === key) setLocalFileError(messageOf(reason)) })
    }
  }
  const addAttachments = (files: File[]) => {
    const images = files.filter((file) => file.type.startsWith('image/')).slice(0, Math.max(0, MAX_COMPOSER_ATTACHMENTS - attachmentsRef.current.length))
    if (files.length && !images.length) { setError('Only images can be attached.'); return }
    for (const file of images) {
      const id = `${Date.now()}-${Math.random().toString(36).slice(2)}`
      const name = file.name && file.name !== 'image.png' ? file.name : `Pasted image ${new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}.png`
      setAttachments((current) => [...current, { id, name, previewUrl: URL.createObjectURL(file), path: null, status: 'staging' }])
      void prepareImageBytes(file).then(stagePromptAttachment).then((path) => {
        updateAttachment(id, { path, status: 'ready' })
      }).catch((reason) => {
        updateAttachment(id, { status: 'error', error: messageOf(reason) })
      })
    }
  }
  const pasteNativeComposerImage = () => {
    if (!imagesSupported || !inDesktop) return
    const generation = ++clipboardReadGeneration.current
    const sessionId = selectedSessionIdRef.current
    setClipboardReadPending(true)
    void readClipboardImage()
      .then((bytes) => {
        if (generation !== clipboardReadGeneration.current || selectedSessionIdRef.current !== sessionId) return
        const stamp = new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
        addAttachments([new File([bytes], `Pasted image ${stamp}.png`, { type: 'image/png' })])
      })
      .catch((reason) => {
        if (generation !== clipboardReadGeneration.current || selectedSessionIdRef.current !== sessionId) return
        const message = messageOf(reason)
        if (message !== 'The clipboard does not contain a readable image.') setError(message)
      })
      .finally(() => {
        if (generation === clipboardReadGeneration.current) setClipboardReadPending(false)
      })
  }
  const handleComposerPaste = (event: ReactClipboardEvent<HTMLTextAreaElement>) => {
    if (!imagesSupported) return
    const directFiles = Array.from(event.clipboardData.files).filter((file) => file.type.startsWith('image/'))
    const itemFiles = Array.from(event.clipboardData.items ?? [])
      .filter((item) => item.kind === 'file' && item.type.startsWith('image/'))
      .map((item) => item.getAsFile())
      .filter((file): file is File => file !== null)
    const files = directFiles.length ? directFiles : itemFiles
    if (files.length) {
      clipboardReadGeneration.current += 1
      setClipboardReadPending(false)
      event.preventDefault()
      addAttachments(files)
      return
    }
    // Text pastes belong to the textarea. WebViews often report screenshot
    // pastes as an empty event, so read the image from the native clipboard.
    if (event.clipboardData.getData?.('text/plain')) return
    event.preventDefault()
    pasteNativeComposerImage()
  }
  useEffect(() => {
    clipboardReadGeneration.current += 1
    setClipboardReadPending(false)
    // What was attached, quoted or marked for this conversation comes back with it, like its unsent text.
    const kept = heldExtras.current.get(composerKey ?? '')
    heldExtras.current.delete(composerKey ?? '')
    setAttachments(kept?.attachments ?? [])
    replyTargetRef.current = kept?.replyTarget ?? null
    setReplyTarget(kept?.replyTarget ?? null)
    setAnnotations(kept?.annotations ?? [])
    setLocalFiles(kept?.localFiles ?? [])
    setLocalFileError(null)
    messageMenuAnchor.current = null
    setMessageMenu(null)
    setSlash(null)
    setSlashCommand(null)
    return () => {
      const { attachments, annotations, replyTarget, localFiles } = extrasNow.current
      if (attachments.length || annotations.length || replyTarget || localFiles.length) heldExtras.current.set(composerKey ?? '', { attachments, annotations, replyTarget, localFiles })
    }
  }, [composerKey])

  /** Phase 1B: keeps the box in the stash and empties it. */
  const stashDraft = async () => {
    const ready = attachments.filter((item) => item.status === 'ready' && item.path)
    const live = selectedSession && !isDraftSession(selectedSession) ? selectedSession : null
    await doRpc('stash.add', { text: composer.trim(), attachments: ready.map((item) => ({ path: item.path, name: item.name })), agentId: activeSelectedAgent?.id ?? null, sessionId: live?.id ?? null, projectId: live ? projectOfSession(live, projects)?.id ?? null : null })
    setComposer('')
    clearAttachments()
    return true
  }
  const restoreStashedDraft = (restored: RestoredDraft) => {
    setComposer((current) => current.trim() ? `${current}\n\n${restored.text}` : restored.text)
    setAttachments((current) => [...current, ...restored.attachments])
    requestAnimationFrame(() => composerRef.current?.focus())
  }
  const addAnnotation = (annotation: ReplyAnnotation) => {
    setAnnotations((current) => current.length >= MAX_ANNOTATIONS ? current : [...current, annotation])
    requestAnimationFrame(() => composerRef.current?.focus())
  }
  const openNewProject = () => new Promise<Project | null>((resolve) => { newProjectResolve.current?.(null); newProjectResolve.current = resolve; setNewProjectOpen(true) })
  const finishNewProject = (project: Project | null) => {
    setNewProjectOpen(false)
    newProjectResolve.current?.(project)
    newProjectResolve.current = null
    if (project) {
      setRosterAnnouncement(`Created project ${project.name}.`)
      // The dialog already holds the project the daemon created; the roster
      // takes it from there, and `project.changed` carries the same row.
      setSnapshot((current) => current ? { ...current, projects: [...(current.projects ?? []).filter((item) => item.id !== project.id), project] } : current)
    }
  }
  const sendPromptRef = useRef<(dueAt?: string, opposite?: boolean) => Promise<unknown>>(async () => undefined)
  /**
   * The one way to stop a turn (reliability audit, item 5). The busy state the
   * buttons rely on is kept here, and a refusal is reported once, in the
   * window's error line. Every Stop button (composer, companion, rail,
   * running-now panel) goes through here.
   */
  const runStop = useCallback(async (sessionId: string) => stopTurn(sessionId, {
    rpc: async (method, params) => { setBusy(true); try { return await rpc(method, params) } finally { setBusy(false) } },
    refresh,
    refreshTray: refreshTrayMenu,
    report: (message) => setError(`Stop failed. ${message}`),
  }), [refresh])
  /** Change direction: stop the running turn, wait until it has really ended, then send the box as a new message. Never a silent fallback to the queue. */
  const interruptAndSend = async () => {
    const target = selectedSession
    if (!target || isDraftSession(target)) return
    if (!(await runStop(target.id))) return
    const stateOf = () => snapshotRef.current?.sessions?.find((item) => item.id === target.id)?.state ?? ''
    const live = () => ['working', 'starting', 'waiting_permission', 'cancelling'].includes(stateOf())
    for (let waited = 0; waited < 12000 && live(); waited += 250) await new Promise((resolve) => window.setTimeout(resolve, 250))
    await refresh().catch(() => undefined)
    // The stop can take seconds, and `sendPromptRef` sends whatever is open by then (24 December 2026).
    if (selectedSessionIdRef.current !== target.id) { setError(`Your message to ${peerName(agents.find((agent) => agent.id === target.agentId), 'that conversation')} was not sent, because another conversation was open when the turn stopped. It is still in that message box.`); return }
    if (live()) { setError('The turn is still stopping, so your message was not sent. It is still in the box; send it once the turn has stopped.'); return }
    await sendPromptRef.current()
  }
  const cancelTurn = async (session: Session | null = selectedSession) => {
    if (!session) return
    await runStop(session.id)
  }

  /** Queued prompts for the open conversation; the daemon pushes `queue.changed`, this loads the first view and heals gaps. */
  const loadQueue = useCallback(async (sessionId: string) => {
    if (sessionId.startsWith(DRAFT_SESSION_PREFIX)) return
    try {
      const result = await rpc<unknown>('session.queue.list', { sessionId })
      const state = normalizeQueueState(result)
      setSnapshot((current) => current ? { ...current, queues: { ...current.queues, [sessionId]: state } } : current)
      return state
    } catch { /* The queue is optional chrome; the conversation keeps working without it. */ }
  }, [])
  useEffect(() => { if (selectedSession?.id && !isDraftSession(selectedSession) && connection === 'connected') void loadQueue(selectedSession.id) }, [selectedSession?.id, connection, loadQueue])
  const queueRpc = async <T,>(method: string, params: Record<string, unknown>, target = selectedSession): Promise<T | undefined> => {
    if (!target || queueActions.current.has(target.id)) return
    const sessionId = target.id
    const resuming = method === 'session.queue.resume'
    const waitingIds = snapshotRef.current?.queues?.[sessionId]?.items.map((item) => item.id) ?? []
    queueActions.current.add(sessionId)
    const feedback = (value: (typeof queueFeedback)[string]) => setQueueFeedback((current) => ({ ...current, [sessionId]: value }))
    feedback({ pending: true, resuming })
    return withFinally(async () => { try {
      const result = await rpc<T>(method, { sessionId, ...params })
      const queue = await loadQueue(sessionId)
      feedback(resuming ? { waitingIds: queue && waitingIds.every((id) => queue.items.some((item) => item.id === id && item.status !== 'sending')) ? waitingIds : undefined, unchecked: !queue } : {})
      return result
    } catch (reason) {
      feedback({ error: queueErrorText(messageOf(reason)) })
      void loadQueue(sessionId)
    } }, () => { queueActions.current.delete(sessionId) })
  }
  const sendQueuedNow = (id: string, confirmResend = false) => void queueRpc('session.queue.send_now', { id, ...(confirmResend ? { confirmResend: true } : {}) })
  const deleteQueued = (id: string) => void queueRpc('session.queue.delete', { id })
  const reorderQueued = (ids: string[]) => void queueRpc('session.queue.reorder', { ids })
  const resumeQueue = () => void queueRpc('session.queue.resume', {})
  const editQueued = (item: QueuedPrompt) => {
    setQueueFeedback((current) => ({ ...current, [item.sessionId]: {} }))
    if (queueEdit) setComposer(queueEdit.previous)
    setQueueEdit({ id: item.id, key: composerKey, previous: queueEdit ? queueEdit.previous : composer })
    setComposer(item.text)
    requestAnimationFrame(() => composerRef.current?.focus())
  }
  const cancelQueueEdit = () => { if (!queueEdit) return; setComposer(queueEdit.previous); setQueueEdit(null) }
  /** "Send now" while a turn runs: one call, and the daemon puts the message into the turn and takes it off the queue, or keeps it at the front and says why. */
  const steerQueued = async (id: string) => {
    const session = selectedSession
    if (!session) return
    const result = await queueRpc<{ steered?: boolean; reason?: string }>('session.queue.send_now', { id, steer: true }, session)
    setDeliveryNotice(result?.steered === false ? result.reason?.trim() || 'This turn could not take the message. It is next in the queue.' : null)
  }
  /** "Stop and send": stop the running turn, wait until it has really ended, then send this queued message. */
  const stopAndSendQueued = async (id: string) => {
    const target = selectedSession
    if (!target || isDraftSession(target)) return
    if (!(await runStop(target.id))) return
    const stateOf = () => snapshotRef.current?.sessions?.find((item) => item.id === target.id)?.state ?? ''
    const live = () => ['working', 'starting', 'waiting_permission', 'cancelling'].includes(stateOf())
    for (let waited = 0; waited < 12000 && live(); waited += 250) await new Promise((resolve) => window.setTimeout(resolve, 250))
    await refresh().catch(() => undefined)
    if (live()) { setError('The turn is still stopping, so the message was not sent. It is still in the queue; send it once the turn has stopped.'); return }
    await queueRpc('session.queue.send_now', { id }, target)
  }
  /** Per-conversation resume and snooze exist only where the daemon reports them on the conversation. */
  const setLimitResume = async (on: boolean) => {
    // A conversation snoozed by an older version is woken by the same switch, so "on" always means it will resume.
    if (on && selectedSession?.limitSnoozed === true) await queueRpc('session.limit.snooze', { snoozed: false })
    return (await queueRpc('session.limit.resume', { autoResume: on })) !== undefined
  }
  const cancelAutoRetry = () => void queueRpc('turn.retry.cancel', {})

  /** Schedules (automations): the daemon owns the timer; these calls only edit definitions and read runs. */
  const loadAutomations = useCallback(async () => {
    try {
      const result = await rpc<{ automations?: unknown[] }>('automation.list', {})
      const list = (Array.isArray(result.automations) ? result.automations : []).filter(isAutomation)
      setSnapshot((current) => current ? { ...current, automations: list } : current)
      setSchedulesError(null)
    } catch (reason) { setSchedulesError(messageOf(reason)) }
  }, [])
  useEffect(() => { if (schedulesOpen && connection === 'connected') void loadAutomations() }, [schedulesOpen, connection, loadAutomations])
  const [schedulesNowMs, setSchedulesNowMs] = useState(() => Date.now())
  useEffect(() => {
    if (!schedulesOpen) return
    setSchedulesNowMs(Date.now())
    const timer = window.setInterval(() => setSchedulesNowMs(Date.now()), 30_000)
    return () => window.clearInterval(timer)
  }, [schedulesOpen])
  const automationPayload = (input: AutomationInput) => ({ agentId: input.agentId, name: input.name, prompt: input.prompt, schedule: input.schedule, sessionMode: input.sessionMode, approvalMode: input.approvalMode, maxRuntimeSecs: input.maxRuntimeSecs, ...(input.enabled === undefined ? {} : { enabled: input.enabled }), ...(input.skipUnchanged === undefined ? {} : { skipUnchanged: input.skipUnchanged }), ...(input.spendCheckUsd === undefined ? {} : { spendCheckUsd: input.spendCheckUsd }), ...(input.endsAt === undefined ? {} : { endsAt: input.endsAt }), ...(input.checkCommand === undefined ? {} : { checkCommand: input.checkCommand }) })
  const createAutomation = async (input: AutomationInput) => { await rpc('automation.create', automationPayload(input)); await loadAutomations() }
  const updateAutomation = async (id: string, input: AutomationInput) => { await rpc('automation.update', { id, ...automationPayload(input) }); await loadAutomations() }
  const setAutomationEnabled = async (id: string, enabled: boolean) => { await rpc(enabled ? 'automation.resume' : 'automation.pause', { id }); await loadAutomations() }
  const runAutomationNow = async (id: string) => { await rpc('automation.run_now', { id }); await loadAutomations() }
  const deleteAutomation = async (id: string) => { await rpc('automation.delete', { id }); await loadAutomations() }
  const loadAutomationRuns = async (id: string): Promise<AutomationRun[]> => {
    const result = await rpc<{ runs?: AutomationRun[] }>('automation.runs', { id, limit: 20 })
    return Array.isArray(result.runs) ? result.runs : []
  }
  const previewAutomation = (schedule: DaemonSchedule): Promise<string[]> => previewSchedule(schedule)
  const setAutomationsPaused = async (paused: boolean) => {
    await rpc('settings.set', { key: 'automations.paused', value: paused })
    setSchedulesPaused(paused)
  }
  const resumeAll = async () => {
    try { for (const key of PAUSE_ALL_SETTINGS) { await rpc('settings.set', { key, value: false }); applyWindowSetting(key, false) } }
    catch (reason) { setError(messageOf(reason)) }
  }
  const openAutomationSession = (sessionId: string) => {
    const target = sessions.find((item) => item.id === sessionId)
    if (!target) { setError('This conversation is no longer available.'); return }
    afterEdits(() => {
      setSchedulesOpen(false); setBlobPage(null); setAnalyticsOpen(false); setSideSessionId(null); setCompareOpen(false)
      selectSession(target)
    })
  }

  // Keep-awake: only while the user opted in and a blob is working, a scheduled run is going, or one is about to start.
  const [powerNowMs, setPowerNowMs] = useState(() => Date.now())
  useEffect(() => {
    if (!keepAwakeEnabled || companion) return
    const timer = window.setInterval(() => setPowerNowMs(Date.now()), 60_000)
    return () => window.clearInterval(timer)
  }, [keepAwakeEnabled, companion])
  useEffect(() => { if (keepAwakeEnabled && !companion && connection === 'connected') void loadAutomations() }, [keepAwakeEnabled, companion, connection, loadAutomations])
  const keepAwakeWanted = keepAwakeEnabled && !companion && (
    sessions.some((item) => ['working', 'starting', 'waiting_permission'].includes(item.state ?? ''))
    || (snapshot?.automations ?? []).some((item) => item.running === true || (item.enabled && !!item.nextRunAt && Date.parse(item.nextRunAt) - powerNowMs < 15 * 60_000 && Date.parse(item.nextRunAt) - powerNowMs > -60_000))
  )
  useEffect(() => {
    if (!inDesktop || companion) return
    void invokeNative('set_keep_awake', { enabled: keepAwakeWanted }).catch(() => undefined)
  }, [keepAwakeWanted, companion])
  useEffect(() => () => { if (inDesktop) void invokeNative('set_keep_awake', { enabled: false }).catch(() => undefined) }, [])

  const answerPermission = async (permission: PermissionRequest, choice: string, options?: PermissionReplyOptions): Promise<boolean> => {
    const now = Date.now()
    if (!isPendingPermissionLive(permission, now) || !isPermissionReplyAllowed(permission, choice)) {
      setPermissionClock(now)
      await refresh()
      setError('This approval expired or is no longer pending. No reply was sent. Check the refreshed request state before continuing.')
      return false
    }
    try { await doRpc('permission.reply', { permissionId: permission.id, choice, ...(options?.remember ? { remember: true, ...(options.rememberScope ? { rememberScope: options.rememberScope } : {}) } : {}) }); await refresh(); return true } catch (reason) {
      await refresh()
      setError(messageOf(reason))
      return false
    }
  }

  const refreshRuntimes = useCallback(async () => {
    try { await scanRuntimes() } catch { /* Scan status carries the safe error. */ }
  }, [scanRuntimes])

  const showUsage = () => { setGroupOpenId(null); setTeamPage(null); setSchedulesOpen(false); setTasksOpen(false); setCompareOpen(false); setAnalyticsOpen(true) }
  const openTeam = (tab: TeamTab = 'team', projectId: string | null = null) => afterEdits(() => { setGroupOpenId(null); setSchedulesOpen(false); setTasksOpen(false); setCompareOpen(false); setAnalyticsOpen(false); setBlobPage(null); setTeamPage({ tab, projectId }) })
  // The Workspace kit's list of places (owner, 14 December 2026): each place is an action the window already has.
  const openWorkspacePlace = (place: WorkspacePlace) => {
    if (place === 'search') { openQuickSwitcher(); return }
    if (place === 'project') { void openNewProject(); return }
    if (place === 'hire') { openTeam('hire'); return }
    const starter = place === 'new' ? activeSelectedAgent ?? managerOf(agents) : null
    if (place === 'new' && !starter) return
    afterEdits(() => {
      setGroupOpenId(null); setTeamPage(null); setBlobPage(null); setSchedulesOpen(false); setTasksOpen(false); setCompareOpen(false); setAnalyticsOpen(false)
      if (starter) void createConversation(starter)
      if (place === 'tasks') setTasksOpen(!tasksOpen)
      if (place === 'scheduled') { setSchedulesAgentId(null); setSchedulesOpen(!schedulesOpen) }
      if (place === 'usage') setAnalyticsOpen(!analyticsOpen)
    })
  }
  /** Starts a CEO conversation in a project and asks it to staff the project. */
  const askCeoToStaff = async (projectId: string) => {
    const ceo = managerOf(agents)
    if (!ceo) { setError('Set up your CEO first.'); return }
    setTeamPage(null)
    const session = await createConversation(ceo, { projectId })
    if (!session) return
    const name = projects.find((project) => project.id === projectId)?.name ?? 'this project'
    try { await doRpc('session.prompt', { sessionId: session.id, text: `Help me staff ${name}. Interview me briefly about the project, then propose who to hire.` }) } catch { /* shown inline */ }
  }
  const openUsageSetting = () => { setSettingsInitialPage('General'); setSettingsGroup('Usage'); setSettingsFocus(null); setSettingsSheet(true) }

  const refreshQuota = () => {
    setQuotaRefreshing(true)
    void rpc('quota.refresh').catch((reason) => {
      setQuotaRefreshing(false)
      setError(messageOf(reason))
    })
    window.setTimeout(() => setQuotaRefreshing(false), 15_000)
  }

  const usageTip = windowSettingsLoaded && usageTipsEnabled && surfaceFocused
    ? selectUsageTip(companion ? companionRuntime?.provider : selectedRuntime?.provider, snapshot?.quotas ?? [], usageTipDismissals, now, companion ? (companionAgent as { accountId?: string | null } | null)?.accountId : selectedAgent?.accountId)
    : null

  const dismissUsageTip = (tip: UsageTipModel) => {
    const previous = usageTipDismissalsRef.current
    const next = appendUsageTipDismissal(previous, tip.dismissal)
    usageTipDismissalsRef.current = next
    setUsageTipDismissals(next)
    void rpc('settings.set', { key: 'experimental.usageTipDismissals', value: next }).catch((reason) => {
      usageTipDismissalsRef.current = previous
      setUsageTipDismissals(previous)
      setError(messageOf(reason))
    })
  }

  const toggleMessageReaction = async (sessionId: string, messageId: string, emoji: string) => {
    await rpc('message.reaction.toggle', { sessionId, messageId, emoji })
  }

  const jumpToMessage = (sourceSessionId: string, messageId: string) => {
    if (sourceSessionId !== selectedSession?.id) { setError('This reply points to a message in another conversation.'); return }
    const target = transcriptElement(`conversation-message-${encodeURIComponent(`message:${messageId}`)}`)
    if (!target) { setError('The original message is not visible in this conversation.'); return }
    target.scrollIntoView({ behavior: scrollMotion(), block: 'center' })
    target.focus({ preventScroll: true })
  }

  const selectAgent = (agent: Agent) => { setGroupOpenId(null);
    setTeamPage(null)
    const main = mainSessionFor(sessions, agent.id)
    setSideSessionId(null)
    setAnalyticsOpen(false)
    setSchedulesOpen(false)
    setSelectedAgentId(agent.id)
    setSelectedRuntimeId(agent.runtimeId)
    setSelectedSessionId(main?.id ?? null)
    void setActiveRuntime(agent.runtimeId)
    // A bot with no conversation is not announced as the active session: there is
    // none to announce yet. Its local draft is shown instead, and the conversation
    // is created (and announced) with the first message.
    if (main) announceSession(main.id)
    setBlobPage((page) => page && page.agentId !== agent.id ? null : page)
  }
  /** The box a bot opens into: its main conversation, or its new-chat draft when it has none (the same rule selectAgent applies). */
  const draftKeyForAgent = (agent: Agent) => mainSessionFor(sessions, agent.id)?.id ?? draftSessionFor(agent).id
  /** Jump to a blob and its latest conversation; the delegation chips link here. */
  const openBlobConversation = (agentId: string) => {
    const agent = agents.find((item) => item.id === agentId && !item.archived)
    if (agent) selectAgent(agent)
  }
  const upsertSession = (session: Session) => setSnapshot((current) => {
    if (!current) return current
    const exists = (current.sessions ?? []).some((item) => item.id === session.id)
    return exists ? mergeHydratedSession(current, session.id, session) : { ...current, sessions: [session, ...(current.sessions ?? [])] }
  })
  /** `import.continue` answered: the same conversation is live again, or a new one for that employee waits with a summary in its composer. */
  const continueImported = (result: ImportContinueResult, agent: Agent) => {
    upsertSession(result.session)
    if (result.mode === 'carry_over') {
      if (result.draft?.text) saveDraft(result.session.id, result.draft.text)
      selectSession({ ...result.session, agentId: result.session.agentId ?? agent.id })
      requestAnimationFrame(() => composerRef.current?.focus())
    }
    void refresh()
  }
  const openSideConversation = (sessionId: string | undefined | null) => {
    if (!sessionId) return
    if (!sideSessionId) sideReturn.current = { agentId: activeSelectedAgent?.id ?? null, sessionId: selectedSession?.id ?? null }
    const session = sessions.find((item) => item.id === sessionId)
    if (!session) { void refresh().then(() => setSideSessionId(sessionId)); return }
    setSideSessionId(sessionId)
  }
  /** Back to the conversation the side conversation was opened from. */
  const closeSideConversation = () => {
    const back = sideReturn.current
    sideReturn.current = null
    setSideSessionId(null)
    if (back?.agentId && agents.some((agent) => agent.id === back.agentId && !agent.archived)) {
      setSelectedAgentId(back.agentId)
      if (back.sessionId) setSelectedSessionId(back.sessionId)
    }
  }
  /** Persists a new roster order for the blob's runtime (the daemon needs every active id). */
  const reorderRoster = async (agent: Agent, agentIds: string[]) => {
    try {
      const result = await doRpc<{ agents?: Agent[] }>('agent.reorder', { runtimeId: agent.runtimeId, agentIds }, (reason) => messageForDaemonCode(daemonCodeOf(reason), 'agent.reorder'))
      for (const updated of result.agents ?? []) mergeAgent(updated)
    } catch { /* inline */ }
  }
  const reorderAgent = (agent: Agent, direction: -1 | 1) => {
    const order = reorderAgentInProject(agents, agent.id, direction)
    if (!order) return
    setRosterAnnouncement(`Moved ${agent.name} ${direction === -1 ? 'up' : 'down'}.`)
    void reorderRoster(agent, order)
  }
  const placeAgent = async (agent: Agent, target: Agent, edge: 'before' | 'after') => {
    setRosterAnnouncement(`Moved ${agent.name} next to ${target.name}.`)
    if ((agent.projectId ?? null) !== (target.projectId ?? null)) await teamUpdate(agent, { projectId: target.projectId ?? null })
    const order = placeAgentOrder(agents, agent.id, target.id, edge)
    if (order) await reorderRoster(agent, order)
  }
  const teamUpdate = async (agent: Agent, params: Record<string, unknown>) => {
    try {
      const result = await doRpc<{ agent?: Agent }>('agent.team.update', { agentId: agent.id, ...params }, (reason) => messageForDaemonCode(daemonCodeOf(reason), 'agent.update'))
      if (result.agent?.id) {
        if (params.leader === true) setSnapshot((current) => current ? { ...current, agents: (current.agents ?? []).map((item) => item.id !== result.agent!.id && item.leader ? { ...item, leader: false } : item) } : current)
        mergeAgent(result.agent)
      }
      if ('projectId' in params) await refresh()
    } catch { /* inline */ }
  }
  const projectAction = async (method: string, params: Record<string, unknown>) => {
    try {
      const result = await doRpc<{ project?: Project }>(method, params)
      if (result.project?.id) {
        const project = result.project
        setSnapshot((current) => current ? { ...current, projects: [...(current.projects ?? []).filter((item) => item.id !== project.id), project] } : current)
      }
      if (method === 'project.delete') await refresh()
      return result.project ?? null
    } catch { return null }
  }
  /**
   * A project's icon shows the moment it is picked, and the daemon's reply is
   * what stays. If the save is refused, the old icon comes back and the reason
   * is shown: the screen never keeps a change that did not happen.
   */
  const setProjectIcon: NonNullable<ProjectActions['onSetProjectIcon']> = async (project, icon) => {
    const current = snapshotRef.current?.projects?.find((item) => item.id === project.id) ?? project
    const showIcon = (next: Project) => setSnapshot((snapshot) => snapshot ? { ...snapshot, projects: (snapshot.projects ?? []).map((item) => item.id === next.id ? next : item) } : snapshot)
    showIcon({ ...current, overrides: { ...(current.overrides ?? {}), icon } })
    try {
      const result = await rpc<{ project?: Project }>('project.icon.set', { projectId: current.id, icon })
      if (result?.project?.id) showIcon(result.project)
      return result?.project ?? null
    } catch (reason) {
      showIcon(current)
      setError(messageOf(reason))
      return null
    }
  }

  // --- Uniform undo -----------------------------------------------------------------
  const deleteAgent = async (agent: Agent) => {
    const result = await doRpc<{ agent?: Agent }>('agent.delete', { agentId: agent.id }, (reason) => messageForDaemonCode(daemonCodeOf(reason), 'agent.delete'))
    if (result.agent?.id) mergeAgent(result.agent)
    else mergeAgent({ ...agent, archived: true })
  }
  const restoreAgent = async (agent: Agent) => { const result = await rpc<{ agent: Agent }>('agent.restore', { agentId: agent.id }); mergeAgent(result.agent); await refresh() }
  const archiveBlob = useUndoable<[Agent]>(deleteAgent, restoreAgent, (agent) => `Archived '${agent.name}'.`)

  const renameAgent = async (agent: Agent, name: string) => {
    const result = await doRpc<{ agent?: Agent }>('agent.update', { agentId: agent.id, name }, (reason) => messageForDaemonCode(daemonCodeOf(reason), 'agent.update', { sentName: true }))
    if (result.agent?.id) mergeAgent(result.agent)
  }
  const renameBlob = useUndoable<[Agent, string, string]>(
    async (agent, name) => { await renameAgent(agent, name) },
    async (agent, _name, previous) => { await renameAgent(agent, previous) },
    (agent, name) => `Renamed '${agent.name}' to '${name}'.`,
  )

  const moveAgent = async (agent: Agent, projectId: string | null) => { await teamUpdate(agent, { projectId }) }
  const moveBlob = useUndoable<[Agent, string | null, string | null]>(
    async (agent, projectId) => { await moveAgent(agent, projectId) },
    async (agent, _projectId, previous) => { await moveAgent(agent, previous) },
    (agent, projectId) => {
      const project = projectId ? projects.find((item) => item.id === projectId)?.name ?? 'that project' : null
      return project ? `${agent.name}'s new conversations start in ${project}.` : `${agent.name}'s new conversations start with no project.`
    },
  )

  const deleteProject = async (project: Project) => { await projectAction('project.delete', { projectId: project.id }) }
  const restoreProject = async (project: Project, memberIds: string[]) => {
    const created = await projectAction('project.create', { name: project.name, path: project.path ?? null })
    if (created?.id) {
      // Each bot's own row comes back from its update, so the roster is right
      // without waiting for a full snapshot.
      let missed = 0
      for (const id of memberIds) {
        const result = await rpc<{ agent?: Agent }>('agent.team.update', { agentId: id, projectId: created.id }).catch(() => { missed += 1; return null })
        if (result?.agent) mergeAgent(result.agent)
      }
      if (missed) setError(`${project.name} is back, but ${missed === 1 ? 'one employee' : `${missed} employees`} could not rejoin it. Move ${missed === 1 ? 'them' : 'each one'} back from the employee's menu.`)
    }
  }
  const removeProject = useUndoable<[Project, string[]]>(
    async (project) => { await deleteProject(project) },
    async (project, memberIds) => { await restoreProject(project, memberIds) },
    (project) => `Deleted project '${project.name}'.`,
  )

  const scheduleConversationDelete = async (session: Session) => {
    await rpc<{ deadline: number }>('session.delete.schedule', { sessionId: session.id })
    // The daemon archives the row and says so with `session.changed`, which
    // takes it out of the snapshot; the selection is not moved here, because the
    // reconcile effect chooses the next one once, deterministically.
  }
  const cancelConversationDelete = async (session: Session) => { await rpc('session.delete.cancel', { sessionId: session.id }); await refresh() }
  const deleteConversation = useUndoable<[Session]>(
    scheduleConversationDelete,
    cancelConversationDelete,
    (session) => `Deleted '${session.title?.trim() || 'Conversation'}'.`,
  )
  const reconnectFailed = connection !== 'connected' && reconnectAttempts >= 3 && error !== null
  const retryConnection = () => { setReconnectAttempts(0); void refresh() }
  const createProject = async () => {
    const path = await openProjectFolder()
    if (!path) return
    const name = path.split(/[\\/]/).filter(Boolean).pop() ?? 'Project'
    const project = await projectAction('project.create', { name, path })
    if (project) setRosterAnnouncement(`Created project ${project.name}.`)
    return project
  }
  const renameProject = (project: Project) => setTextPrompt({ title: 'Rename project', label: 'Project name', value: project.name, confirmLabel: 'Rename', onSubmit: async (name) => { await projectAction('project.update', { projectId: project.id, name }) } })
  const changeProjectFolder = (project: Project) => void openProjectFolder().then((path) => { if (path) void projectAction('project.update', { projectId: project.id, path }) })
  /** Phase 1A: projects are managed where their conversations are listed, inside each bot. */
  const conversationProjectActions: ProjectActions = { projectMute: (project) => isProjectMuted(mutedProjects, project.id) ? mutedProjects[project.id] : undefined, onMuteProject: (project, choice) => muteProject(project.id, choice), onOpenProjectSettings: setProjectSettings, onCreateProject: openNewProject, onImportProject: createProject, onRenameProject: renameProject, onChangeProjectFolder: changeProjectFolder, onDeleteProject: setProjectDelete, onSetProjectIcon: (project, icon) => void setProjectIcon(project, icon) }
  /** Puts a starter in the open message box, the caret at its end, for the owner to edit and send. */
  const startWith = (prompt: string) => { setComposer(prompt); requestAnimationFrame(() => { const box = composerRef.current; if (box) { box.focus(); box.setSelectionRange(box.value.length, box.value.length) } }) }
  /** Opens the CEO's conversation with a starter message to edit and send; false without a Manager. */
  const planWithManager = (text: string) => {
    const manager = managerOf(agents)
    if (!manager) return false
    selectAgent(manager)
    // The starter goes to the CEO's own box, wherever the open one is.
    saveDraft(draftKeyForAgent(manager), text)
    window.setTimeout(() => composerRef.current?.focus(), 0)
    return true
  }
  const startProjectWithManager = () => {
    setCreateMenuOpen(false)
    if (!planWithManager('I want to start a new project. Ask me about it, then propose the project and a team.')) void createProject()
  }
  const importProjectWithManager = async () => {
    setCreateMenuOpen(false)
    if (!managerOf(agents)) { void createProject(); return }
    const path = await openProjectFolder()
    if (!path) return
    planWithManager(`I want to bring in the existing project at ${path}. Look through it, ask me what you need, then propose the project and a team.`)
  }
  const selectSession = (session: Session) => {
    const target = sessionSelectionTarget(agents, activeSelectedAgent, session)
    if (!target) return
    const owner = activeAgents(agents).find((item) => item.id === target.agentId)
    if (!owner) return
    if (owner.id !== activeSelectedAgent?.id) {
      setSelectedAgentId(owner.id)
      setSelectedRuntimeId(owner.runtimeId)
      void setActiveRuntime(owner.runtimeId)
      setBlobPage((page) => page && page.agentId !== owner.id ? null : page)
    }
    setSelectedSessionId(target.sessionId)
    announceSession(target.sessionId)
  }

  const selectedMood = deriveCompanionStatus({ connected: connection === 'connected', runtime: selectedRuntime, session: selectedSession, composing: !!composer.trim(), now }).mood
  const sessionBusy = ['working', 'starting', 'waiting_permission'].includes(selectedSession?.state ?? '')
  const limitUntil = sessionBusy ? null : limitWaitingUntil(selectedSession, now)
  // The usage limit's one line, above the message box. The daemon keeps the timer and this conversation's own choice.
  const limitPerConversation = typeof selectedSession?.limitAutoResume === 'boolean'
  const limitLine: LimitLine | null = !sessionBusy && (limitUntil || selectedSession?.state === 'limited') ? {
    until: selectedSession?.limitedUntil ?? null,
    guessed: selectedSession?.limitGuessed === true,
    resumes: (limitPerConversation ? selectedSession?.limitAutoResume === true : experiments.resumeAfterUsageLimits === true) && selectedSession?.limitSnoozed !== true,
    ...(limitPerConversation ? { onResumeAtReset: setLimitResume } : {}),
    ...(agents.some((item) => !item.archived && !item.hidden && item.id !== activeSelectedAgent?.id) ? { onContinueElsewhere: () => { setHandoffError(null); setHandoffLimited(selectedSession?.provider ?? null); setHandoffOpen(true) } } : {}),
  } : null
  const queueWaitNote = sessionBusy ? busyDelivery('steer', false, selectedSession?.state, steerAvailable).reason : null
  // "Waiting on N subagents" (28 November 2026): the open conversation's own assignments still at work.
  const activeDelegations = [...delegationLedger.records.values()].filter((record) => record.status === 'queued' || record.status === 'running').sort((a, b) => (b.startedAt ?? b.createdAt ?? '').localeCompare(a.startedAt ?? a.createdAt ?? ''))
  const waitingProfessional = useWorkMode() === 'professional'
  // Professional mode's default agents (owner, 28 November 2026, option A): one per coding agent, each with an unused
  // picture, created by the daemon when the window asks. An older daemon without the method is left alone.
  const defaultsAsked = useRef(false)
  useEffect(() => {
    if (!waitingProfessional || connection !== 'connected' || defaultsAsked.current || !runtimes.some((runtime) => runtimeUsable(runtime))) return
    defaultsAsked.current = true
    void rpc<{ agents?: unknown[] }>('agent.ensureDefaults', {}).then((result) => { if (result?.agents?.length) void refresh() }).catch(() => undefined)
  }, [waitingProfessional, connection, runtimes, refresh])
  // A troubleshooting conversation is there to be watched, so its thinking shows whatever the setting says.
  const thoughts = useMemo(() => showThinking || selectedSession?.link?.kind === 'troubleshoot' ? thoughtsByTurn(selectedSession) : new Map<string, TurnThought>(), [showThinking, selectedSession])
  // "Thought for N s" moved from above the activity summary to the reply's own footer row, right-aligned (owner, 31 December 2026).
  // It rides on the last ordinary assistant reply of its turn, so a turn with several replies shows it once.
  const lastReplyByTurn = useMemo(() => {
    const out = new Map<string, string>()
    for (const entry of groupedConversationItems) {
      if (entry.kind !== 'message' || entry.value?.role !== 'assistant') continue
      const meta = entry.value.meta && typeof entry.value.meta === 'object' ? entry.value.meta as Record<string, unknown> : {}
      if (['blob_reply', 'blob_update', 'blob_message', 'delegation', 'auto_retry', 'watchdog_continuation', 'empty_turn_continuation'].includes(String(meta.kind ?? ''))) continue
      const turn = typeof entry.value.turnId === 'string' ? entry.value.turnId : ''
      if (turn) out.set(turn, entry.id)
    }
    return out
  }, [groupedConversationItems])
  const waitingLine = activeDelegations.length && selectedSession ? {
    count: activeDelegations.length,
    noun: waitingProfessional ? (activeDelegations.length === 1 ? 'subagent' : 'subagents') : (activeDelegations.length === 1 ? 'teammate' : 'teammates'),
    line: doingNowFor(sessions.find((session) => session.id === activeDelegations[0].sideSessionId)) ?? null,
    onDetails: () => { const groups = document.querySelectorAll<HTMLElement>('.delegation-group'); const group = groups[groups.length - 1]; if (!group) return; group.scrollIntoView({ block: 'center', behavior: scrollMotion() }); if (!group.classList.contains('open')) group.querySelector<HTMLButtonElement>('.delegation-head')?.click() },
    onStop: async () => { try { await rpc('delegation.cancelGroup', { originSessionId: selectedSession.id, delegationIds: activeDelegations.map((record) => record.id) }) } catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)) } },
  } : null
  sendPromptRef.current = sendPrompt
  shortcutHandlers.current = {
    'app.searchProject': () => { if (inDesktop) setProjectSearchOpen(true) },
    'app.shortcutSheet': () => { if (experiments.shortcuts) setShortcutsOpen(true) },
    'conversation.new': () => { if (connection === 'connected' && activeSelectedAgent) newSession() },
    'conversation.togglePanel': () => { if (desk) toggleDeskFold(); else setConvosVisible(!convosOpen) },
  }
  const turnLive = ['working', 'waiting_permission'].includes(selectedSession?.state ?? '')
  // While the turn runs, its plan sits above the composer; when it ends the plan settles back into the thread.
  /** The preview shortens the quiet window so the state can be seen without waiting minutes. */
  const quietThreshold = quietPreview ? 3_000 : QUIET_AFTER_MS
  const quietSince = useQuietSince(selectedSession?.id, selectedSession?.state)
  // An open tool step means the agent is working however long it is quiet: the
  // daemon widens its own silence window the same way (`RUNNING_TOOL_FACTOR`).
  const toolRunning = (selectedSession?.tools ?? []).some((tool) => ['running', 'pending', 'started'].includes(String(tool.state ?? '').toLowerCase()))
  const quiet = turnLive && !toolRunning ? quietFor(selectedSession?.id, selectedSession?.state, quietSince, now, quietThreshold) : null
  const composerDelivery = busyDelivery(busyMode, false, selectedSession?.state, steerAvailable, !!(attachments.length || slashCommand || leadingCommand(composer, { skills: slashSkills, isManager: activeSelectedAgent?.systemRole === 'manager' }) || conversationRefs.length || replyTarget))
  const promptQueue = selectedSession ? snapshot?.queues?.[selectedSession.id] : undefined
  const [queueNowMs, setQueueNowMs] = useState(() => Date.now())
  const queueAction = selectedSession ? queueFeedback[selectedSession.id] : undefined
  const stillWaiting = promptQueue?.items.filter((item) => queueAction?.waitingIds?.includes(item.id)) ?? []
  const resumeNote = queueAction?.unchecked ? 'Could not check the queue after resuming.'
    : queueAction?.waitingIds && promptQueue?.paused ? 'The queue is still paused.'
    : stillWaiting.length === 0 ? null
    : stillWaiting.every((item) => item.status === 'failed') ? 'Failed messages need to be sent again manually.'
    : ['working', 'starting', 'waiting_permission', 'cancelling'].includes(selectedSession?.state ?? '') ? 'Queued messages are waiting for the current turn to finish.'
    : stillWaiting.every((item) => item.whenLimitResets) && selectedSession?.limitSnoozed ? 'Queued messages are waiting because usage-limit resume is snoozed.'
    : stillWaiting.every((item) => item.whenLimitResets) && selectedSession?.limitedUntil && Date.parse(selectedSession.limitedUntil) > queueNowMs ? 'Queued messages are waiting for the usage limit to reset.'
    : stillWaiting.every((item) => item.dueAt && Date.parse(item.dueAt) > queueNowMs) ? 'Queued messages are waiting for their scheduled time.'
    : 'Messages are still in the queue.'
  const hasScheduledPrompt = !!promptQueue?.items.some((item) => item.kind === 'send_later')
  useEffect(() => {
    if (!hasScheduledPrompt) return
    setQueueNowMs(Date.now())
    const timer = window.setInterval(() => setQueueNowMs(Date.now()), 30_000)
    return () => window.clearInterval(timer)
  }, [hasScheduledPrompt])
  const imagesSupported = ['claude', 'codex', 'opencode'].includes(String(selectedRuntime?.provider ?? '').toLowerCase())
  const generatesImages = useCachedRpc<{ generatesImages?: boolean }>('runtime.capabilities', selectedRuntime ? { runtimeId: selectedRuntime.id } : null).value?.generatesImages === true
  const askForImage = () => {
    const next = imagePromptFrom(composer)
    setComposer(next)
    requestAnimationFrame(() => { const field = composerRef.current; field?.focus(); field?.setSelectionRange(next.length, next.length) })
  }
  const sessionQuota = (() => {
    const provider = String(selectedRuntime?.provider ?? '').toLowerCase()
    const accountId = selectedAgent?.accountId ?? ''
    const own = (snapshot?.quotas ?? []).filter((item) => String(item.provider).toLowerCase() === provider)
    return own.find((item) => (typeof item.accountId === 'string' ? item.accountId : '') === accountId) ?? own.find((item) => !item.accountId) ?? own[0] ?? null
  })()
  const selectedModelLock = selectedSession?.modelLock
  const contextModel = selectedModelLock && Object.prototype.hasOwnProperty.call(selectedModelLock, 'model')
    ? selectedModelLock.model ?? null
    : activeSelectedAgent?.model ?? null
  const runtimeReady = runtimeUsable(selectedRuntime)
  // An approval may take the keyboard only when nobody is writing, decided once, when it appears: leaving a field later
  // never pulls the keyboard into the card (22 December 2026).
  // Stepping with Previous or Next keeps the keyboard on that button: a second Enter there must not answer a request.
  const approvalShown = useRef<{ id: string | null; focus: boolean; at: number }>({ id: null, focus: false, at: 0 })
  if (approvalShown.current.id !== (activePermission?.id ?? null)) approvalShown.current = { id: activePermission?.id ?? null, focus: !composerTypingRef.current && !isWriting() && !document.activeElement?.closest('.waiting-line'), at: performance.now() }
  const approvalFocusOnMount = approvalShown.current.focus
  const canStartSession = connection === 'connected' && !busy && !!activeSelectedAgent && runtimeReady && !sideSession
  const visiblePendingSends = selectedSession && !sideSession ? pendingSends.filter((item) => item.sessionId === selectedSession.id && !(selectedSession.messages ?? []).some((message) => message.role === 'user' && originalMessageText(message.content ?? message.text).trim() === item.text && Date.parse(String(message.createdAt ?? '')) >= item.at - 5000)) : []
  const lastPrompt = sessionMessages.filter((message) => message.role === 'user').at(-1)
  const lastStop = conversationItems.filter((item) => item.activityKind === 'turn').at(-1)
  const retryLastStop = !sideSession && lastPrompt && lastStop && lastStop.activity?.state !== 'cancelled'
    && !lastStop.activity?.recoveryHandled && lastStop.activity?.delivery !== 'unknown'
    && (!lastPrompt.turnId || !lastStop.activity?.id || lastPrompt.turnId === lastStop.activity.id)
    && conversationItems.indexOf(lastStop) > conversationItems.findIndex((item) => item.value === lastPrompt)
    && selectedSession && connection === 'connected' && runtimeReady && !busy && !sessionBusy
    && (['error', 'failed'].includes(String(selectedSession.state)) || selectedSession.turns?.at(-1) === lastStop.activity)
    && !['limited', 'rate_limited'].includes(String(selectedSession.state)) && !selectedSession.partial
    && originalMessageText(lastPrompt.content ?? lastPrompt.text).trim()
    ? () => retryPrompt(selectedSession.id, promptForRetry(lastPrompt)) : undefined
  const conversationEmpty = !selectedSession || (selectedSession.messages ?? []).length === 0
  const lastAgentIndex = conversationItems.reduce((last, item, index) => item.kind === 'message' && !isUserMessage(item.value) ? index : last, -1)
  // The details panel describes the open conversation, so it steps aside for the blob editor and Analytics.
  const detailsVisible = inspectorOpen && !groupOpenId && !blobPage && !analyticsOpen && !tasksOpen && !compareOpen
  const docVisible = !!openDoc && !companion && !blobPage && !analyticsOpen && !tasksOpen && !compareOpen
  const toggleInspector = () => setInspectorOpen((open) => { localStorage.setItem('retinue.inspector.open', open ? '0' : '1'); return !open })
  const detailsToggleRef = useRef<HTMLButtonElement>(null)
  useFloatingPanel(detailsVisible && !docVisible, '.app-shell > .context-pane', detailsToggleRef, toggleInspector)
  const editingAgent = blobPage?.mode === 'edit' ? agents.find((agent) => agent.id === blobPage.agentId) ?? null : null
  const page = groupOpenId ? 'group' : teamPage ? 'team' : compareOpen ? 'comparisons' : tasksOpen ? 'tasks' : schedulesOpen ? 'schedules' : analyticsOpen ? 'usage' : blobPage && draft ? 'employee' : 'conversation'
  // Portrait lights the window for the person on screen; a page about no one keeps the plain light.
  const windowLight = useEmployeeLight(sideAgent ?? activeSelectedAgent, portraitKit && (page === 'conversation' || page === 'employee'))
  useAgentNotices({
    watching: selectedSession?.id ?? null,
    onSeeAll: () => { setSettingsInitialPage('Connections'); setSettingsFocus(null); setSettingsSheet(true) },
    onOpen: (target) => {
      if (target.page === 'settings') { setSettingsInitialPage('General'); setSettingsFocus(null); setSettingsSheet(true); return }
      leavePages()
      if (target.page === 'team') openTeam('team')
      else if (target.page === 'usage') showUsage()
      else if (target.page === 'schedules') setSchedulesOpen(true)
      else if (target.page === 'tasks' || target.taskId) setTasksOpen(true)
      else if (target.groupId) setGroupOpenId(target.groupId)
      else if (target.conversationId) {
        const session = sessions.find((item) => item.id === target.conversationId), owner = agents.find((item) => item.id === session?.agentId)
        if (!session) { toast('That conversation is no longer here.', { tone: 'danger' }); return }
        if (isSideSession(session)) { openSideConversation(session.id); return }
        if (owner) selectAgent(owner)
        selectConversation(session)
      }
    },
  })
  // A page is on screen, not an employee: nobody stays selected in the sidebar (the id is kept for the way back).
  const pageOpen = !['conversation', 'employee'].includes(page) || (page === 'employee' && blobPage?.mode !== 'edit')
  const pageTitle = page === 'conversation' ? [activeSelectedAgent?.name, selectedSession?.title?.trim()].filter((part, index, all): part is string => !!part && all.indexOf(part) === index).join(', ') || 'Conversation' : page === 'group' ? groupsState.groups.find((group) => group.id === groupOpenId)?.name ?? 'Group' : page === 'employee' ? blobPage?.mode === 'edit' ? `Edit ${editingAgent?.name ?? noun}` : `New ${noun}` : PAGE_TITLES[page]
  useEffect(() => { if (!companion && typeof document !== 'undefined') document.title = `${pageTitle}, Retinue` }, [pageTitle, companion])
  const otherNames = activeAgents(bots).filter((agent) => agent.id !== editingAgent?.id).map((agent) => agent.name)
  const fieldErrors = draft ? validateAgentDraft(draft, otherNames) : {}
  const draftReady = Object.keys(fieldErrors).length === 0
  const draftDirty = !!(draft && baseline && isAgentDirty(draft, baseline))
  const draftRuntime = draft ? runtimes.find((runtime) => runtime.id === draft.runtimeId) ?? null : selectedRuntime
  const pageSessions = editingAgent ? agentSessions(sessions, editingAgent.id) : []
  const pageLegacy = legacySessions(sessions, (editingAgent ?? activeSelectedAgent)?.runtimeId ?? draft?.runtimeId ?? '')
  const planOn = selectedSession?.modelLock?.planMode === true
  const latestPlanId = [...(selectedSession?.messages ?? [])].reverse().find((message) => message.role === 'plan')?.id ?? null
  const latestLimitId = [...(selectedSession?.messages ?? [])].reverse().find((message) => message.role === 'notice' && (message.meta as { kind?: unknown } | undefined)?.kind === 'usage_limit')?.id ?? null
  // Status notes and errors the agent recovered from fold into one divider; the newest stop and the latest usage
  // limit stay in view while the owner may still act on them.
  // A retry still waiting in the queue keeps its Cancel in view.
  const pendingRetryIds = (selectedSession?.messages ?? []).filter((message) => {
    const meta = message.meta as { kind?: unknown; itemId?: unknown } | undefined
    return message.role === 'notice' && meta?.kind === 'auto_retry' && typeof meta.itemId === 'string' && !!promptQueue?.items.some((entry) => entry.kind === 'retry' && entry.id === meta.itemId)
  }).map((message) => `message:${String(message.id)}`)
  const shownNoticeRuns = noticeRuns(groupedConversationItems, transcriptStart, new Set([lastStop?.id, selectedSession?.state === 'limited' && latestLimitId ? `message:${String(latestLimitId)}` : undefined, ...pendingRetryIds].filter((id): id is string => typeof id === 'string')))
  const toggleNoticeRun = (id: string) => setOpenNoticeRuns((current) => { const next = new Set(current); if (next.has(id)) next.delete(id); else next.add(id); return next })
  const handoffChoices = agents.filter((item) => !item.archived && !item.hidden && item.id !== activeSelectedAgent?.id).length
  const lastTurnWasPlan = planOn && !sessionBusy && (selectedSession?.messages ?? []).some((message) => message.role === 'assistant' || message.role === 'plan')
  const mentionCandidates = mention ? mentionMatches(agents.filter((agent) => agent.id !== activeSelectedAgent?.id && !agent.hidden), mention.query) : []
  const draftProjectId = selectedSession && isDraftSession(selectedSession) ? projectOfSession(selectedSession, projects)?.id ?? null : null
  const fileSearchTarget: SearchTarget = selectedSession && !isDraftSession(selectedSession) ? { sessionId: selectedSession.id } : draftProjectId ? { projectId: draftProjectId } : null
  const fileCandidates = useFileMatches(fileSearchTarget, mention ? mention.query : null)
  const mentionCount = mentionCandidates.length + fileCandidates.length
  const { machines, selfId: machineSelfId, reload: reloadMachines } = useMachines(!companion && connection === 'connected')
  const professional = useWorkMode() === 'professional'
  const desk = useWindowLayout() === 'desk' && !professional
  const [deskFolded] = useDeskFold()
  const [machineView, setMachineView] = useState<{ machineId: string; botId: string; sessionId?: string } | null>(null)
  // Another machine's projects and devices, from here (17 November 2026).
  const [machineAction, setMachineAction] = useState<{ kind: 'project' | 'manage'; machineId: string; mode?: 'folder' | 'clone' } | null>(null)
  const actionMachine = machineAction ? machines.find((item) => item.id === machineAction.machineId) ?? null : null
  const [movedHere, setMovedHere] = useState<string | null>(null)
  const viewedMachine = machineView ? machines.find((item) => item.id === machineView.machineId) ?? null : null
  const viewedMachineBot = machineView ? viewedMachine?.bots.find((bot) => bot.id === machineView.botId) ?? null : null
  // Preview only: `?open-remote` opens the demo chat on the Work laptop, as a click in the list would.
  const openedRemoteDemo = useRef(false)
  // Preview only: `?pro-menu=project|chat|device` opens that Professional-mode menu, `?remote-project=folder|clone` the dialog for the Work laptop.
  useEffect(() => {
    if (!previewMode) return
    const query = new URLSearchParams(window.location.search)
    const wanted = query.get('pro-menu')
    const dialog = query.get('remote-project')
    if (dialog === 'folder' || dialog === 'clone') { const machine = machines.find((item) => item.id === 'preview-laptop'); if (machine) setMachineAction({ kind: 'project', machineId: machine.id, mode: dialog }) }
    if (!wanted) return
    const label = wanted === 'project' ? 'New project' : wanted === 'device' ? 'New chat or project on Work laptop' : 'New chat'
    const timer = window.setTimeout(() => document.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`)?.click(), 700)
    return () => window.clearTimeout(timer)
  }, [machines.length])
  useEffect(() => {
    if (!previewMode || openedRemoteDemo.current || !new URLSearchParams(window.location.search).has('open-remote')) return
    const machine = machines.find((item) => item.id === 'preview-laptop')
    const bot = machine?.bots.find((item) => item.id === 'preview-rae')
    if (!machine || !bot) return
    openedRemoteDemo.current = true
    rememberRemoteTab(machine.id, bot.id, 'preview-remote-1', { title: 'Fix the invoice export', provider: bot.provider ?? null, machineName: machine.name })
    setMachineView({ machineId: machine.id, botId: bot.id, sessionId: 'preview-remote-1' })
  }, [machines])
  useOpenMachineBotRequests(!companion, (machineId, botId) => setMachineView({ machineId, botId }))
  // Demo (preview only): `?machines=1&demo-machine-view` opens the first other-machine employee in the conversation pane.
  const demoMachineViewOpened = useRef(false)
  useEffect(() => { if (!previewMode || demoMachineViewOpened.current || !new URLSearchParams(location.search).has('demo-machine-view')) return; const first = machines.find((item) => item.bots.length); if (first) { demoMachineViewOpened.current = true; setMachineView({ machineId: first.id, botId: first.bots[0].id }) } }, [machines])
  // A conversation just taken over arrives with the next refresh.
  useEffect(() => {
    if (!movedHere) return
    const target = sessions.find((item) => item.id === movedHere)
    if (!target) return
    setMovedHere(null)
    setSideSessionId(null)
    selectSession(target)
  }, [movedHere, sessions])
  const reviewChanges = (sessionId: string, options: { scope?: 'branch'; from?: string | null } = {}) => {
    const target = sessions.find((item) => item.id === sessionId)
    if (!target) return
    setSideSessionId(null)
    selectSession(target)
    setChangesFor({ sessionId, path: null, ...options })
  }
  const closeChanges = () => {
    const back = changesFor?.from ? sessions.find((item) => item.id === changesFor.from) : undefined
    setChangesFor(null)
    if (back) selectSession(back)
  }
  useOpenChangesRequests(!companion, reviewChanges)
  const hashCandidates = hashRef ? projectMatches(projects, hashRef.query) : []
  const slashCandidates = slash ? slashItems(slash.query, { skills: slashSkills, isManager: activeSelectedAgent?.systemRole === 'manager' }) : []
  const visibleSessions = sessions.filter((session) => session.archived !== true)
  const quickSwitcherItems: QuickSwitcherItem[] = [
    ...activeAgents(bots).map((agent) => ({ id: agent.id, kind: 'blob' as const, title: agent.name, subtitle: [agent.role?.trim(), agent.description].filter(Boolean).join(' · '), searchText: `${agent.name} ${agent.role ?? ''} ${agent.description}`, color: agentColorHex(agent.color), look: agentLook(agent) })),
    ...visibleSessions.map((session) => {
      const owner = agents.find((agent) => agent.id === session.agentId)
      const title = sessionDisplayTitle(session)
      const place = conversationPlaceName(session, agents, projects)
      const subtitle = [owner?.name ?? labelize(session.provider, Noun), place].filter(Boolean).join(' · ')
      return { id: session.id, kind: 'conversation' as const, title, subtitle, searchText: `${title} ${subtitle} ${session.projectPath ?? ''}`, recentAt: session.updatedAt ?? session.createdAt ?? null }
    }),
    ...activeAgents(bots).flatMap((agent) => projectGroups(visibleSessions, agent.id).filter((project) => project.key !== null).map((project) => ({ id: `${agent.id}:${project.key}`, kind: 'project' as const, title: project.label, subtitle: agent.name, searchText: `${project.label} ${agent.name} ${project.path}` }))),
    ...(activeSelectedAgent ? [{ id: 'new-session', kind: 'action' as const, category: 'Create' as const, icon: 'new-conversation' as const, title: 'New conversation', subtitle: `With ${activeSelectedAgent.name}`, searchText: `New conversation session chat ${activeSelectedAgent.name}` }] : []),
    { id: 'new-blob', kind: 'action', category: 'Create', icon: 'new-bot', title: `New ${noun}`, subtitle: '', searchText: `New ${noun} create` },
    ...(experiments.search ? [{ id: 'search-messages', kind: 'action' as const, category: 'Go to' as const, icon: 'search' as const, title: 'Search messages', subtitle: 'Across all conversations', searchText: 'Search messages text history' }] : []),
    { id: 'usage', kind: 'action', category: 'Go to', icon: 'usage', title: 'Usage', subtitle: 'Plan limits and tokens', searchText: 'Usage limits quota tokens' },
    { id: 'remote-devices', kind: 'action', category: 'Go to', icon: 'remote', title: 'Remote devices', subtitle: 'Reach your employees from a phone', searchText: 'Remote devices phone tablet browser pair mobile settings' },
    { id: 'settings', kind: 'action', category: 'Settings', icon: 'settings', title: 'Settings', subtitle: '', searchText: 'Settings preferences' },
    { id: 'switch-mode', kind: 'action', category: 'Settings', icon: 'look', title: professional ? 'Switch to Employees mode' : 'Switch to Professional mode', subtitle: professional ? 'Your team, with faces and hiring' : 'A plain list of chats with provider logos', searchText: 'Switch mode professional employees interface view' },
    { id: 'change-look', kind: 'action', category: 'Settings', icon: 'look', title: 'Change look', subtitle: 'Retinue, Stone and more looks, wallpaper, fonts', searchText: 'Change look appearance theme style retinue stone accent legacy pop dot frost wallpaper glass font colour' },
    { id: 'find-agents', kind: 'action', category: 'Settings', icon: 'agents', title: 'Find coding agents', subtitle: 'Scan for Claude Code, Codex and OpenCode', searchText: 'Find coding agents runtime scan claude codex opencode' },
    { id: 'toggle-details', kind: 'action', category: 'Settings', icon: 'details', title: 'Toggle details panel', subtitle: '', searchText: 'Toggle details panel inspector rail' },
    { id: 'whats-new', kind: 'action', category: 'Help', icon: 'whats-new', title: 'What’s new', subtitle: 'Release notes', searchText: 'What is new changelog release notes version' },
    { id: 'export-diagnostics', kind: 'action', category: 'Help', icon: 'details', title: 'Export diagnostics', subtitle: 'Logs, versions and settings', searchText: 'Export diagnostics logs support report problem bug' },
    { id: 'take-tour', kind: 'action', category: 'Help', icon: 'tour', title: 'Take the tour', subtitle: 'A short walk through the window', searchText: 'Take the tour guide onboarding help' },
    ...(inDesktop && fileSearchTarget ? [{ id: 'search-project', kind: 'action' as const, category: 'Go to' as const, icon: 'search' as const, title: 'Search this project', subtitle: 'Find text in its files', hint: 'Ctrl+Shift+F', searchText: 'Search this project find text content grep' }] : []),
    { id: 'shortcuts', kind: 'action', category: 'Help', icon: 'shortcuts', title: 'Keyboard shortcuts', subtitle: '', hint: 'Ctrl+/', searchText: 'Keyboard shortcuts keys hotkeys' },
  ]
  // Everyone waiting for an answer, the open conversation included: the bell counts them the same way.
  const waitingSessionIds = useMemo(() => new Set([...approvalSessionIds, ...(snapshot?.permissions ?? []).flatMap((permission) => typeof permission.sessionId === 'string' && isPendingPermissionLive(permission, permissionClock) ? [permission.sessionId] : [])]), [approvalSessionIds, snapshot?.permissions, permissionClock])
  // Ctrl+K, message search and project search are tabs of one window; what was typed goes along (A-35).
  const commandTabs: CommandTabsProps = {
    places: ['go', ...(experiments.search ? ['messages' as const] : []), ...(inDesktop && fileSearchTarget ? ['files' as const] : [])],
    onPlace: (place, query) => { setCommandQuery(query); setQuickSwitcherOpen(place === 'go'); setMessageSearchOpen(place === 'messages'); setProjectSearchOpen(place === 'files') },
  }
  const chooseQuickSwitcherItem = (item: QuickSwitcherItem) => {
    // A choice that opens a conversation leaves the page it would open behind (24 December 2026).
    if (item.kind !== 'action' || item.id === 'new-session') afterEdits(() => { leavePages(); runQuickSwitcherItem(item) }); else runQuickSwitcherItem(item)
  }
  const runQuickSwitcherItem = (item: QuickSwitcherItem) => {
    if (item.id === 'whats-new') { setWhatsNewOpen(true); return }
    if (item.id === 'search-messages' && experiments.search) { setMessageSearchOpen(true); return }
    if (item.kind === 'blob') {
      const agent = agents.find((candidate) => candidate.id === item.id && !candidate.archived)
      if (agent) selectAgent(agent)
    } else if (item.kind === 'conversation') {
      const session = sessions.find((candidate) => candidate.id === item.id && !candidate.archived)
      if (session) selectSession(session)
    } else if (item.kind === 'project') {
      const [agentId, ...keyParts] = item.id.split(':')
      const key = keyParts.join(':')
      const agent = agents.find((candidate) => candidate.id === agentId && !candidate.archived)
      if (agent) {
        const project = projectGroups(visibleSessions, agent.id).find((candidate) => candidate.key === key)
        if (project?.sessions[0]) selectSession(project.sessions[0])
        else selectAgent(agent)
      }
    } else {
      if (item.id === 'new-session' && activeSelectedAgent) newSession(activeSelectedAgent.id)
      else if (item.id === 'new-blob') openTeam('hire')
      else if (item.id === 'usage') showUsage()
      else if (item.id === 'switch-mode') setWorkMode(professional ? 'employees' : 'professional')
      else if (item.id === 'settings') { setSettingsInitialPage('General'); setSettingsFocus(null); setSettingsSheet(true) }
      else if (item.id === 'find-agents') { setSettingsInitialPage('Agents'); setSettingsFocus(null); setSettingsSheet(true); void refreshRuntimes() }
      else if (item.id === 'toggle-details') toggleInspector()
      else if (item.id === 'change-look') { setSettingsInitialPage('Appearance'); setSettingsFocus(null); setSettingsSheet(true) }
      else if (item.id === 'remote-devices') { setSettingsInitialPage('Remote'); setSettingsFocus(null); setSettingsSheet(true) }
      else if (item.id === 'take-tour') startTour()
      else if (item.id === 'search-project') setProjectSearchOpen(true)
      else if (item.id === 'shortcuts') setShortcutsOpen(true)
      else if (item.id === 'export-diagnostics') { setQuickSwitcherOpen(false); setDiagnosticsOpen(true) }
    }
  }
  const launchWarnings = launchWarningsFor(launchChecks.filter((check) => check.id !== 'discovery'), runtimes)
  if (discoveryStatus.failure && !discoveryStatus.retrying) launchWarnings.push(discoveryStatus.failure.step + ': ' + discoveryStatus.failure.message)
  const retryLaunch = () => {
    launchAbort.current?.abort()
    setLaunchRunId((id) => id + 1)
  }
  const finishLaunch = () => {
    launchAbort.current?.abort()
    setLaunchVisible(false)
    void rpc<Record<string, unknown>>('settings.get').then(async (result) => {
      const settings = result.settings && typeof result.settings === 'object' ? result.settings as Record<string, unknown> : result
      if (settings['companion.openAtStartup'] === true) setPendingCompanionStartup(true)
    }).catch(() => undefined)
  }
  const finishOnboarding = () => {
    try {
      localStorage.setItem('retinue.firstRun.complete', '1')
      localStorage.setItem('retinue.firstRun.connected', '1')
    } catch { /* The flow remains complete for this run. */ }
    setOnboardingCompleteThisRun(true)
    setOnboardingVisible(false)
  }
  /** The onboarding's first bot: its look, colour, name, role, description and verified model. */
  /** Onboarding and the upgrade card both set up the CEO (or return the one that exists). */
  const createOnboardedBlob = async (onboardingDraft: AgentDraft) => {
    const draft: AgentDraft = onboardingDraft
    try {
      // Onboarding only offers models from a verified catalog, so the chosen model is sent.
      const params = createParams(draft, { model: true, thinking: false, serviceTier: false })
      const result = await doRpc<{ manager?: Agent }>('manager.ensure', params, (reason) => messageForDaemonCode(daemonCodeOf(reason), 'agent.create'))
      const agent = result.manager
      if (!agent?.id) return null
      mergeAgent(agent)
      setSelectedAgentId(agent.id)
      setSelectedRuntimeId(agent.runtimeId)
      setSelectedSessionId(null)
      return agent
    } catch (reason) { setError(messageForDaemonCode(daemonCodeOf(reason), 'agent.create')); return null }
  }
  // The launch and onboarding screens need Haze's backdrop too: Haze's --surface-app is transparent, so without it they sit on the bare (white) window.
  // LaunchBackdrop sits at the same place in both, so it stays mounted from the launch screen into onboarding.
  // The companion window draws only the companion. It returns here, after every hook, so App keeps one hook order (React Compiler, 21 November 2026).
  const openModelSettings = useCallback((runtimeId: string) => {
    if (companion) { void showMainSettings(companionRealSessionId, 'Agents'); return }
    setSettingsInitialPage('Agents')
    setSettingsGroup(null)
    setSettingsFocus(null)
    setSettingsModelRuntime(runtimeId)
    setSettingsSheet(true)
  }, [companion, companionRealSessionId])
  const modelVisibility = useMemo(() => ({
    hidden: hiddenModels,
    ready: windowSettingsLoaded || hiddenModels !== null,
    openSettings: openModelSettings,
  }), [hiddenModels, windowSettingsLoaded, openModelSettings])
  const settingsDialog = settingsSheet && <Suspense fallback={null}><SettingsSheet experiments={experiments} onExperimentChange={changeExperiment} scanStatus={discoveryStatus} snapshot={snapshot} usageBarEnabled={usageBarEnabled} onUsageBarChange={setUsageBarEnabled} onSendShortcutChange={setSendShortcut} onShortcutBindingsChange={setShortcutBindings} claudeWorkflowsEnabled={claudeWorkflowsEnabled} onClaudeWorkflowsChange={setClaudeWorkflowsEnabled} usageTipsEnabled={usageTipsEnabled} onUsageTipsChange={setUsageTipsEnabled} activityDetails={activityDetails} onActivityDetailsChange={setActivityDetails} runtimeLogos={runtimeLogos} onRuntimeLogosChange={setRuntimeLogos} speechEnabled={speechEnabled} onSpeechEnabledChange={setSpeechEnabled} speechModel={speechModel} onSpeechModelChange={setSpeechModel} initialPage={settingsInitialPage} initialGroup={settingsGroup} initialModelRuntime={settingsModelRuntime} onSaveModelVisibility={saveHiddenModels} focusUpdates={settingsFocus === 'updates'} onClose={() => { setSettingsModelRuntime(null); setSettingsSheet(false); setSettingsFocus(null); setSettingsGroup(null) }} onRefresh={refreshRuntimes} onError={setError} onRunSetup={() => { setSettingsSheet(false); setOnboardingVisible(true) }} onOpenAgent={(agentId) => { const target = agents.find((agent) => agent.id === agentId); setSettingsSheet(false); if (target) openEdit(target) }} onOpenSession={(sessionId) => { const target = sessions.find((item) => item.id === sessionId); setSettingsSheet(false); setSettingsFocus(null); if (!target) return; if (isSideSession(target)) openSideConversation(sessionId); else { setSideSessionId(null); selectSession(target) } }} /></Suspense>
  if (companion) {
    return <ModelVisibilityContext.Provider value={modelVisibility}>
      <Suspense fallback={<main className="companion-root" aria-busy="true" />}><Companion suggestion={suggestion} dismissSuggestion={dismissSuggestion} sendShortcut={sendShortcut} deliveryNotice={deliveryNotice} busyMode={busyMode} steerAvailable={companionSteerAvailable} onToggleReaction={(sessionId, messageId, emoji) => toggleMessageReaction(sessionId, messageId, emoji)} permissionQueue={companionQueue} onPickPermission={setCompanionPick} onSnoozePermission={snoozeCompanionPermission} agent={companionAgent} agents={agents} projects={snapshot?.projects ?? []} sessions={sessions} quotas={snapshot?.quotas ?? []} onSessionUpdated={(updated) => setSnapshot((current) => current ? mergeHydratedSession(current, updated.id, updated) : current)} onError={(reason) => setError(messageOf(reason))} pinned={companionPinned} activityDetails={activityDetails} speechEnabled={speechEnabled} speechModel={speechModel} usageTip={usageTip} onDismissUsageTip={dismissUsageTip} onPinnedChange={(ids) => { setCompanionPinned(ids); void rpc('settings.set', { key: 'companion.pinnedBlobs', value: ids }).catch(() => undefined) }} onAnswerQuestion={answerQuestion} onOpenSession={(sessionId) => void showMainWindow(sessionId)} runtime={companionRuntime} runtimes={runtimes} session={companionSession} usage={snapshot?.usageSummary} connected={connection === 'connected'} appError={error} reconnectAttempts={reconnectAttempts} reconnectFailed={reconnectFailed} onRetryConnection={retryConnection} activityLabel={companionStatus.label} permission={companionPermission} approvalMode={companionMode} onReply={answerPermission} onNewSession={(anchor) => newSession(companionAgent?.id, anchor)} onOpenMain={() => void showMainWindow(companionRealSessionId)} onOpenSettings={(page) => void showMainSettings(companionRealSessionId, page)} onSendPrompt={async (draftOrSessionId, text, command, opposite = false, hasContext = false, noteList = []) => {
        // The first message of a draft is what creates the conversation; the daemon titles it from that message.
        let sessionId = draftOrSessionId
        if (isDraftSession({ id: draftOrSessionId } as Session)) {
          const draftAgent = agents.find((item) => draftOrSessionId === `${DRAFT_SESSION_PREFIX}${item.id}`)
          let failure: string | null = null
          const created = draftAgent ? await createConversation(draftAgent, { quiet: true, onFailure: (reason) => { failure = reason } }) : null
          if (!created) throw new Error(failure ?? 'Could not start the conversation. Try again.')
          sessionId = created.id
        }
        const sendTarget = sessions.find((item) => item.id === sessionId)
        const state = sendTarget?.state
        const live = ['working', 'starting', 'waiting_permission', 'cancelling'].includes(state ?? '')
        const delivery = busyDelivery(busyMode, opposite, state, companionSteerAvailable, hasContext || !!command || noteList.length > 0)
        const waitingForLimit = !live ? limitWaitingUntil(sendTarget) : null
        const method = waitingForLimit ? 'session.queue.add' : live ? delivery.mode === 'steer' ? 'session.steer' : 'session.queue.add' : 'session.prompt'
        return sendWithDelivery(method, { sessionId, text, ...(waitingForLimit ? { whenLimitResets: true } : {}), ...(noteList.length ? { annotations: noteList } : {}), ...(command ? { command: { kind: command.kind, name: command.name } } : {}), ...(method !== 'session.steer' ? { clientMessageId: newClientMessageId() } : {}) }).then(({ queued, fallback }) => { setDeliveryNotice(fallback ? 'Queued because this turn could not accept steering.' : live ? delivery.reason : null); if (queued) void loadQueue(sessionId); void refreshTrayMenu().catch(() => undefined) })
      }} queuedCount={companionSession ? snapshot?.queues?.[companionSession.id]?.items.length ?? 0 : 0} onLoadQueue={(sessionId) => void loadQueue(sessionId)} onCancelTurn={(sessionId) => runStop(sessionId)} onSelectAgent={selectAgent} onSelectConversation={(chosen) => { setSideSessionId(null); setSelectedAgentId(String(chosen.agentId ?? '')); setSelectedSessionId(chosen.id); announceSession(chosen.id) }} slashSkills={slashSkills} /></Suspense>
    </ModelVisibilityContext.Provider>
  }
  if (launchVisible && !companion) return <><AppWallpaper /><LaunchBackdrop /><Suspense fallback={<div className="launch-intro" style={{ position: 'fixed', inset: 0 }} aria-busy="true" />}><LaunchIntro checks={launchChecks} runtimes={runtimes} agent={activeSelectedAgent} serviceDown={launchServiceDown} onRetry={retryLaunch} onContinueOffline={() => { setConnection('disconnected'); finishLaunch() }} onComplete={finishLaunch} /></Suspense></>
  if (onboardingVisible && !companion) return <ModelVisibilityContext.Provider value={modelVisibility}><AppWallpaper /><LaunchBackdrop dim /><Suspense fallback={<div className="onboarding-screen" style={{ position: 'fixed', inset: 0 }} aria-busy="true" />}><FirstRunOnboarding initialStep={previewMode && ['demo-scan-error', 'demo-first-install'].some((flag) => new URLSearchParams(location.search).has(flag)) ? 1 : undefined} runtimes={runtimes} scanning={discoveryStatus.scanning} error={error} onScan={refreshRuntimes} onCreate={createOnboardedBlob} onFinish={finishOnboarding} onSaveName={saveProfileName} /></Suspense>{settingsDialog}</ModelVisibilityContext.Provider>
  const sidebarGroups = !hasActiveBlobs ? null : <GroupsSection groups={groupsState.groups} unread={groupsState.unread} agents={agents} selectedId={groupOpenId} disabled={connection !== 'connected'} onOpen={(groupId) => afterEdits(() => { leavePages(); setGroupOpenId(groupId) })} onNew={() => setGroupCreating(true)} />
  const sidebarMachines = machines.length && !professional ? <MachineGroups bare={localRemoteSidebar()} machines={machines} selected={machineView} onOpen={(machine, bot) => setMachineView({ machineId: machine.id, botId: bot.id })} onNewProject={(machine) => setMachineAction({ kind: 'project', machineId: machine.id })} onManage={(machine) => setMachineAction({ kind: 'manage', machineId: machine.id })} /> : null
  const sidebarBanner = !managerOf(agents) && (hasActiveBlobs || professional) && connection === 'connected' ? <ManagerSetupCard runtimes={runtimes.filter((runtime) => runtimeUsable(runtime))} disabled={connection !== 'connected'} onCreate={createOnboardedBlob} openSignal={ceoSetupSignal} /> : null
  const sidebarActions: TeamSidebarActions = {
          onSelect: (agent) => afterEdits(() => { leavePages(); selectAgent(agent) }),
          onCreate: (projectId) => openTeam('hire', projectId),
          // Professional mode skips "Staff this project?" (owner, 28 November 2026): the project just opens.
          onCreateProject: () => void openNewProject().then((project) => { if (project && !professional) setStaffProject(project) }),
          onEdit: openEdit,
          onArchive: setArchiveTarget,
          onDeleteBot: setPurgeTarget,
          onDuplicate: (agent) => void duplicateAgent(agent),
          onExportBlob: (agent) => void exportBlob(agent),
          onRename: (agent) => setTextPrompt({ title: `Rename ${agent.name}`, label: `${Noun} name`, value: agent.name, confirmLabel: 'Rename', onSubmit: async (name) => { if (experiments.undo) await renameBlob(agent, name, agent.name); else await renameAgent(agent, name) } }),
          onTogglePin: (agentId) => updatePins((current) => toggleFavorite(current, agentId)),
          onMove: (agent, projectId) => { if (experiments.undo) void moveBlob(agent, projectId, agent.projectId ?? null); else void moveAgent(agent, projectId) },
          onReorder: (agent, direction) => reorderAgent(agent, direction),
          onPlace: (agent, target, edge) => void placeAgent(agent, target, edge),
          onSetHidden: (agent, hidden) => void teamUpdate(agent, { hidden }),
          onToggleLock: (agent) => { void rpc<{ agent: Agent }>('agent.lock.set', { agentId: agent.id, locked: agent.locked !== true }).then(({ agent: updated }) => mergeAgent(updated)).catch((reason) => setError(messageOf(reason))) },
          onToggleUnread: (_agent, session, unread) => { if (session) setSeenSessions((current) => markSeen(current, session.id, unread ? new Date(0).toISOString() : new Date().toISOString())) },
          onCopyConversationId: (_agent, session) => { if (session) void navigator.clipboard.writeText(session.id).catch(() => undefined) },
          onDeleteConversation: (_agent, session) => setSessionDeleteTarget(session),
          onRenameProject: renameProject,
          onChangeProjectFolder: changeProjectFolder,
          onDeleteProject: setProjectDelete,
          onToggleProjectCollapsed: (project) => void projectAction('project.update', { projectId: project.id, collapsed: !project.collapsed }),
          onOpenRuntimeSettings: () => { setSettingsInitialPage('Agents'); setSettingsFocus(null); setSettingsSheet(true) },
        }
  const errorStrip = error ? <ProblemLine className="window-problem" role="alert" text={error} onDismiss={() => setError(null)} dismissLabel="Dismiss error" /> : null
  // The request that is waiting here: at the end of the messages, or growing out of the Now bar in the Desk layout.
  // It may come from another employee's conversation, so who asks, where and on which coding agent are read from the
  // request, never from the conversation on screen (22 December 2026).
  const requestHere = !!activePermission && activePermission.sessionId === (sideSession ?? selectedSession)?.id
  const requestSession = activePermission ? sessions.find((item) => item.id === activePermission.sessionId) ?? null : null
  const requestAgent = agents.find((agent) => agent.id === requestSession?.agentId) ?? null
  const requestName = requestHere ? agentName : requestAgent ? peerName(requestAgent, requestAgent.name) : null
  const requestRuntime = runtimes.find((runtime) => runtime.id === (activePermission?.runtimeId ?? requestAgent?.runtimeId)) ?? (requestHere ? selectedRuntime : null)
  const requestNode = activePermission ? <>
              {waitingHere.length > 1 && <div className="approval-count waiting-line"><CircleAlert size={14} aria-hidden="true" /><span role="status">{requestName ?? 'This conversation'} has {waitingHere.length} requests for you. This is {waitingHere.findIndex((item) => item.id === activePermission.id) + 1} of {waitingHere.length}.</span><Button size="s" onClick={() => pickWaiting(-1)}>Previous</Button><Button size="s" onClick={() => pickWaiting(1)}>Next</Button></div>}
              {!runtimeUsable(requestRuntime) && <p className="approval-count">{requestRuntime ? providerBrand(requestRuntime.provider).name : 'The coding agent'} is not running, so an answer may not reach {requestName ?? 'the employee'} until it is back.</p>}
              {activePermission.kind === 'proposal'
                ? <ProposalCard key={activePermission.id} request={activePermission} managerName={managerOf(agents)?.name} projects={projects} runtimes={snapshot?.runtimes ?? []} agents={agents} siblings={proposalSiblings(snapshot?.permissions ?? [], activePermission)} onReviewChanges={(sessionId) => reviewChanges(sessionId, { scope: 'branch', from: selectedSession?.id ?? null })} onDecided={() => void refresh()} />
                : activePermission.kind === 'question'
                ? <QuestionCard key={activePermission.id} request={activePermission} onAnswer={(answers) => answerQuestion(activePermission, answers)} onDismiss={() => void answerQuestion(activePermission, null)} />
                : <ApprovalCard permission={activePermission} step={approvalStep} asker={requestName} folder={requestSession?.projectPath ?? null} focusOnMount={approvalFocusOnMount} onReply={(choice, options) => answerPermission(activePermission, choice, options)} />}
  </> : null
  const nowBarHere = desk && !!selectedSession && !sideSession && !selectedSession.imported?.readOnly && !selectedSession.link?.movedTo
  // The one line that says what the agent is doing now. In the Desk layout the Now bar is that line, so the conversation draws none.
  const workingNow = selectedSession?.state === 'working' && runtimeReady && !nowBarHere
    ? { ...workingLine(selectedSession, agentName, lastSentence(thoughts.get(String(selectedSession.turns?.at(-1)?.id ?? ''))?.text)), since: workingSince(selectedSession) }
    : null
  // One line while a turn runs (owner, 29 December 2026): the working line carries the task list, so the list draws no line of its own.
  const livePlan: LivePlan | null = workingNow && latestPlan && selectedSession
    ? { plan: latestPlan.plan, earlier: latestPlan.earlier, open: livePlanOpen === selectedSession.id, onToggle: () => setLivePlanOpen((current) => current === selectedSession.id ? null : selectedSession.id) }
    : null
  return (
    <ModelVisibilityContext.Provider value={modelVisibility}>
    {!companion && <AppWallpaper />}
    <RuntimesContext.Provider value={runtimes}><PhotoOwnersContext.Provider value={photoOwnerMap}><ProjectsContext.Provider value={projects}>
    <div className={`app-shell ${desk ? `desk-shell${deskFolded ? ' desk-is-folded' : ''}` : ''} ${detailsVisible && !docVisible ? 'inspector-open' : ''} ${docVisible ? `doc-open${docExpanded ? ' doc-expanded' : ''}` : ''} ${(!desk && convosOpen && activeSelectedAgent && !groupOpenId && !teamPage && !schedulesOpen && !tasksOpen && !compareOpen && !analyticsOpen) || (viewedMachine && viewedMachineBot) ? 'convos-open' : ''} ${viewedMachine && viewedMachineBot ? 'remote-open' : ''} ${reducedLaunchFade ? 'reduced-launch-fade' : ''}`} style={{ ...(accent ? { '--agent-accent': accent } : {}), ...windowLight, ...(reducedLaunchFade ? { '--launch-fade-duration': '180ms' } : {}) } as React.CSSProperties}>
      <IconRegion value="nav"><aside className="sidebar" aria-label="Agents">
        {professional && <ProSidebarResize />}
        <div className="sidebar-top">
          <BrandLockup />
          <div className="sidebar-create-actions">
            <NeedsYouBell permissions={snapshot?.permissions ?? []} sessions={sessions} agents={agents} now={permissionClock} unread={unreadSessionIds} tasks={board.tasks} onOpenTask={(id) => afterEdits(() => { leavePages(); setTaskToOpen({ id }); setTasksOpen(true) })} onOpen={(sessionId) => { const target = sessions.find((item) => item.id === sessionId); if (!target) return; afterEdits(() => { leavePages(); if (isSideSession(target)) openSideConversation(sessionId); else { setSideSessionId(null); selectSession(target) } }) }} />
            {!desk && <button type="button" className={`icon-button${tasksOpen ? ' active' : ''}`} title="Tasks" aria-label="Tasks" aria-current={tasksOpen ? 'page' : undefined} disabled={connection !== 'connected'} onClick={() => openWorkspacePlace('tasks')}><ListChecks size={16} /></button>}
            <div className="more-menu-wrap" onKeyDown={(event) => { if (event.key === 'Escape') setPlusMenuOpen(false) }}>
              <button data-testid="create-blob" className="icon-button" title="New" aria-label="New project or employee" aria-haspopup="menu" aria-expanded={plusMenuOpen} disabled={connection !== 'connected' || busy} onClick={() => { setCreateMenuOpen(false); setPlusMenuOpen((open) => !open) }}><Plus size={17} /></button>
              {plusMenuOpen && <div className="menu-surface more-menu" role="menu" aria-label="New">
                {professional ? <>
                  {/* Professional mode (owner, 28 November 2026): no hiring words. A chat starts on a coding agent's default agent. */}
                  {runtimes.filter((runtime) => runtimeUsable(runtime)).map((runtime) => { const agent = agentForProvider(agents, runtime.id); return <button key={runtime.id} className="menu-item" role="menuitem" disabled={!agent} onClick={() => { setPlusMenuOpen(false); if (agent) { leavePages(); newSession(agent.id) } }}><RuntimeMark provider={runtime.provider} size={15} />New chat with {runtime.displayName ?? providerBrand(runtime.provider).name}</button> })}
                  <button className="menu-item" role="menuitem" onClick={() => { setPlusMenuOpen(false); void openNewProject() }}><FolderPlus size={15} />New project…</button>
                  <button className="menu-item" role="menuitem" onClick={() => { setPlusMenuOpen(false); setGroupOpenId(null); setTeamPage(null); setTasksOpen(true); setSchedulesOpen(false) }}><ListPlus size={15} />New task…</button>
                  <button className="menu-item" role="menuitem" onClick={() => { setPlusMenuOpen(false); setImportOpen(true) }}><Download size={15} />Import conversations…</button>
                  <span className="menu-separator" role="separator" />
                  <button className="menu-item" role="menuitem" onClick={() => { setPlusMenuOpen(false); setWorkMode('employees') }}><Users size={15} />Switch to Employees mode</button>
                </> : <>
                  <button className="menu-item" role="menuitem" onClick={() => { setPlusMenuOpen(false); openTeam('hire') }}><BriefcaseBusiness size={15} />Hire an employee…</button>
                  <button className="menu-item" role="menuitem" onClick={() => { setPlusMenuOpen(false); setImportOpen(true) }}><Download size={15} />Import conversations…</button>
                  <span className="menu-separator" role="separator" />
                  <button className="menu-item" role="menuitem" onClick={() => { setPlusMenuOpen(false); void openNewProject().then((project) => { if (project) setStaffProject(project) }) }}><FolderPlus size={15} />New project…</button>
                  <span className="menu-separator" role="separator" />
                  <button className="menu-item" role="menuitem" onClick={() => { setPlusMenuOpen(false); setWorkMode('professional') }}><LayoutList size={15} />Switch to Professional mode</button>
                </>}
              </div>}
            </div>
            <div className="more-menu-wrap" onKeyDown={(event) => { if (event.key === 'Escape') { setCreateMenuOpen(false); restoreCreateFocus() } }}>
              <button type="button" className="icon-button small" title="More ways to create" aria-label={`${Noun} actions`} aria-haspopup="menu" aria-expanded={createMenuOpen} disabled={connection !== 'connected' || busy} onClick={() => { setPlusMenuOpen(false); setCreateMenuOpen((open) => !open) }}><ChevronDown size={14} /></button>
              {createMenuOpen && <div className="menu-surface more-menu" role="menu">
                {managerOf(agents)
                  ? <><button className="menu-item" role="menuitem" onClick={startProjectWithManager}><BriefcaseBusiness size={15} />New project with {managerOf(agents)?.name ?? 'the CEO'}</button>
                    <button className="menu-item" role="menuitem" onClick={() => { setCreateMenuOpen(false); void openNewProject() }}><FolderPlus size={15} />New project…</button>
                    <button className="menu-item" role="menuitem" onClick={() => void importProjectWithManager()}><FolderInput size={15} />Import project folder…</button></>
                  : <><button className="menu-item" role="menuitem" onClick={() => { setCreateMenuOpen(false); void openNewProject() }}><FolderPlus size={15} />New project…</button>
                    <button className="menu-item" role="menuitem" onClick={() => { setCreateMenuOpen(false); void createProject() }}><FolderInput size={15} />Import project folder…</button></>}
                <button className="menu-item" role="menuitem" disabled={bots.filter((agent) => !agent.archived).length < 2} onClick={() => { setCreateMenuOpen(false); setFanoutOpen(true) }}><Split size={15} />Ask several employees…</button>
                <button className="menu-item" role="menuitem" onClick={() => { setCreateMenuOpen(false); setCompareId(null); setTasksOpen(false); setCompareOpen(true) }}><ListChecks size={15} />Comparisons</button>
                <button className="menu-item" role="menuitem" onClick={() => void importBlob()}><Import size={15} />Import {noun}…</button>
              </div>}
            </div>
          </div>
        </div>
        <div className="sr-only" aria-live="polite">{rosterAnnouncement}</div>
        {workspaceKit && <WorkspaceNav disabled={connection !== 'connected' || busy} active={{ tasks: tasksOpen, scheduled: schedulesOpen, usage: analyticsOpen }} hidden={professional ? ['hire'] : []} onOpen={openWorkspacePlace} />}
        {desk ? <DeskSidebar agents={bots} sessions={sessions} projects={projects} permissions={snapshot?.permissions ?? []} tasks={board.tasks} unread={unreadSessionIds} pinnedIds={pins.favorites ?? []} now={now} selectedSessionId={pageOpen ? null : sideSessionId ?? selectedSession?.id ?? null} connected={connection === 'connected'}
          onOpen={(session) => afterEdits(() => { leavePages(); if (isSideSession(session)) { openSideConversation(session.id); return } const owner = agents.find((agent) => agent.id === session.agentId); if (owner) selectAgent(owner); selectConversation(session) })}
          onOpenEmployee={(agent) => afterEdits(() => { leavePages(); selectAgent(agent) })} onNew={(agent) => { const who = agent ?? activeSelectedAgent ?? managerOf(agents); if (who) afterEdits(() => { leavePages(); newSession(who.id) }) }} onSearch={openQuickSwitcher}
          place={teamPage ? 'team' : tasksOpen ? 'tasks' : schedulesOpen ? 'schedules' : null} onPlace={(place) => { if (place === 'team') openTeam('team'); else openWorkspacePlace(place === 'tasks' ? 'tasks' : 'scheduled') }}
          actions={sidebarActions} botLock={experiments.botLock} onRename={(session) => setTextPrompt({ title: 'Rename conversation', label: 'Conversation name', value: session.title ?? '', confirmLabel: 'Rename', onSubmit: (title) => renameConversation(session, title) })} onArchive={(session) => void archiveConversation(session)} onDelete={(session) => setSessionDeleteTarget(session)}
          banner={sidebarBanner} extras={<>{sidebarGroups}{sidebarMachines}</>} />
        : <TeamSidebar groupsSection={sidebarGroups} navigationRef={professional ? conversationNavigation : undefined} remoteCount={machines.length} canCreate={runtimeReady} onOpenTeam={(tab) => openTeam(tab)} teamOpen={!!teamPage} onHire={(projectId) => openTeam('hire', projectId)} onAskCeo={(projectId) => void askCeoToStaff(projectId)} onOpenConversation={(agent, session) => afterEdits(() => { leavePages(); selectAgent(agent); selectConversation(session) })} onStartInProject={(agent, projectId) => afterEdits(() => { leavePages(); newSession(agent.id, null, projectId) })} selectedSessionId={pageOpen ? null : sideSessionId ?? selectedSession?.id ?? null} onOpenSubbot={openSideConversation} proDevices={professional && machines.length ? { machines, selected: machineView, onOpen: (machine, bot, sessionId) => setMachineView({ machineId: machine.id, botId: bot.id, sessionId }), onReload: () => void reloadMachines(), onNewProject: (machine, mode) => setMachineAction({ kind: 'project', machineId: machine.id, mode }), onStartChat: (machine, bot) => void startRemoteChat(machine, bot) } : undefined} machines={sidebarMachines} banner={sidebarBanner} agents={agents} projects={projects} sessions={sessions} runtimes={runtimes} runtimeLogos={runtimeLogos} sidebarModel={experiments.sidebarModel} botLock={experiments.botLock} connected={connection === 'connected'} now={now} pinnedIds={pins.favorites ?? []} unreadSessionIds={unreadSessionIds} approvalSessionIds={approvalSessionIds} selectedAgentId={pageOpen ? null : activeSelectedAgent?.id ?? null} onOpenSearch={openQuickSwitcher} actions={sidebarActions} />}
        {hasActiveBlobs && <RemoteChip onOpen={() => { setSettingsInitialPage('Remote'); setSettingsFocus(null); setSettingsSheet(true) }} />}
        {usageBarEnabled && hasActiveBlobs && <SidebarUsage provider={viewedMachineBot?.provider ?? selectedRuntime?.provider ?? null} accountId={(viewedMachineBot as { accountId?: string | null } | null)?.accountId ?? selectedAgent?.accountId ?? null} quotas={snapshot?.quotas ?? []} accounts={usageAccounts} refreshing={quotaRefreshing} onRefresh={refreshQuota} onOpenDetails={showUsage} onTurnOn={openUsageSetting} />}
        <ProfileMenu
          connection={connection}
          onShortcuts={experiments.shortcuts ? () => setShortcutsOpen(true) : undefined}
          usageActive={analyticsOpen}
          triggerRef={usageLinkRef}
          onUsage={() => { setGroupOpenId(null); setTeamPage(null); setSchedulesOpen(false); setTasksOpen(false); setCompareOpen(false); setAnalyticsOpen(true) }}
          onSchedules={() => { setGroupOpenId(null); setTeamPage(null); setAnalyticsOpen(false); setTasksOpen(false); setCompareOpen(false); setSchedulesAgentId(null); setSchedulesOpen(true) }}
          onRemote={() => { setSettingsInitialPage('Remote'); setSettingsFocus(null); setSettingsSheet(true) }}
          onBackup={() => { setSettingsInitialPage('Backup'); setSettingsFocus(null); setSettingsSheet(true) }}
          onArchivedBots={() => setArchivedBotsOpen(true)}
          onWhatsNew={() => setWhatsNewOpen(true)}
          schedulesActive={schedulesOpen}
          onSettings={() => { setSettingsInitialPage('General'); setSettingsFocus(null); setSettingsSheet(true) }}
          onQuit={requestQuit}
          // The app's and every coding agent's updates, in one quiet place (22 December 2026): never in the top bar.
          trailing={(platform.updater || inDesktop) ? <UpdatePill foot
            appEnabled={platform.updater}
            affected={countInstallAffectedSessions(snapshot?.sessions ?? [], snapshot?.permissions ?? [])}
            onOpenAgents={() => { setSettingsInitialPage('Agents'); setSettingsFocus(null); setSettingsSheet(true) }}
            onOpenUpdates={() => { setSettingsInitialPage('Updates'); setSettingsFocus(null); setSettingsSheet(true) }}
          /> : undefined}
        />
      </aside></IconRegion>

      {activeSelectedAgent && !professional && !desk
        ? <IconRegion value="nav"><ConversationsPanel navigationRef={conversationNavigation} approvalSessionIds={approvalSessionIds} unreadSessionIds={unreadSessionIds} onSnooze={inDesktop ? (session, snoozed) => { void doRpc('session.snooze', { sessionId: session.id, snoozed }).catch(() => undefined) } : undefined} agent={activeSelectedAgent} agents={agents} sessions={sessions} selectedSessionId={selectedSession?.id ?? null} sideSessionId={sideSessionId} canCreate={connection === 'connected' && runtimeReady} onSelect={selectConversation} onOpenSide={openSideConversation} projects={projects} onNew={(projectId) => newSession(undefined, null, projectId)} projectActions={conversationProjectActions} onRename={renameConversation} onArchive={(session) => void archiveConversation(session)} onDelete={(session) => setSessionDeleteTarget(session)} onClose={() => setConvosVisible(false)} /></IconRegion>
        : <aside className="conversations-panel" aria-hidden="true" />}

      <main className="conversation-pane" data-page={page} aria-labelledby="page-title" aria-label={pageTitle} onKeyDownCapture={(event) => { if (event.target instanceof Element && event.target.closest('[data-permission-card]') && isStrayApprovalKey(event.nativeEvent, performance.now() - approvalShown.current.at)) { event.preventDefault(); event.stopPropagation() } }}>
        {professional && <IconRegion value="nav"><ProfessionalTabs sessions={sessions} agents={agents} runtimes={runtimes} selectedSessionId={selectedSession?.id ?? null} openNonce={proOpenNonce} onNewProject={() => { void openNewProject() }} machines={machines} machineView={machineView} onOpenRemote={(machine, bot, sessionId) => setMachineView({ machineId: machine.id, botId: bot.id, sessionId })} onCloseRemote={() => setMachineView(null)} onOpen={(agent, session) => { leavePages(); selectAgent(agent); selectConversation(session) }} onNew={() => { const agent = activeSelectedAgent ?? agents.find((item) => !item.archived); if (agent) { leavePages(); newSession(agent.id, null, null) } }} /></IconRegion>}
        {(launchWarnings.length > 0 || discoveryStatus.retrying) && !agentWarningDismissed && <LaunchWarnings warnings={launchWarnings} details={openLaunchProblems(launchChecks, runtimes).map((check) => check.detail.startsWith(`${check.label}:`) ? check.detail : `${check.label}: ${check.detail}`).join('\n')} retrying={discoveryStatus.retrying} onSettings={() => { setSettingsInitialPage('Agents'); setSettingsSheet(true) }} onDismiss={() => setAgentWarningDismissed(true)} />}
        {discoveryConfirmation && <aside className="launch-scan-confirmation" role="status">{discoveryConfirmation}</aside>}
        {connection === 'connected' && <PausedBanner schedules={schedulesPaused} tasks={tasksPaused} onResume={resumeAll} />}
        {connection === 'connected' && <AutoApproveNotice agents={agents} known={ranBefore} onReview={() => { setSettingsInitialPage('Approvals'); setSettingsFocus(null); setSettingsSheet(true) }} />}
        {page !== 'conversation' && errorStrip}
        {groupOpenId ? <GroupView groupId={groupOpenId} agents={agents} projects={projects} sessions={sessions} newSince={groupsState.newSince} connected={connection === 'connected'} onOpenLink={(url) => void openSafeLink(url)} onError={setError} onClosed={() => { setGroupOpenId(null); void groupsState.reload() }} onOpenSession={(sessionId) => { const session = sessions.find((item) => item.id === sessionId); setGroupOpenId(null); setSelectedAgentId(session?.agentId || null); setSelectedSessionId(sessionId) }} /> : teamPage ? <Suspense fallback={pageFallback}><TeamPage agents={agents} projects={projects} sessions={sessions} permissions={snapshot?.permissions ?? NO_PERMISSIONS} runtimes={runtimes} connected={connection === 'connected'} initialTab={teamPage.tab} initialProjectId={teamPage.projectId} onBack={() => setTeamPage(null)} onOpenAgent={(agent) => { setTeamPage(null); selectAgent(agent) }} onGiveWork={(agent) => { setTeamPage(null); selectAgent(agent); requestAnimationFrame(() => composerRef.current?.focus()) }} onEditAgent={(agent) => { setTeamPage(null); openEdit(agent) }} onCreateOwn={(projectId) => { setTeamPage(null); openCreate(projectId) }} onError={setError} onChanged={() => void refresh()} /></Suspense> : compareOpen ? <Suspense fallback={pageFallback}><CompareView initialId={compareId} agents={agents} connected={connection === 'connected'} onBack={() => setCompareOpen(false)} onStartNew={() => setFanoutOpen(true)} onOpenSession={(sessionId) => { setCompareOpen(false); const session = sessions.find((item) => item.id === sessionId); if (session) { setSelectedAgentId(session.agentId || null); setSelectedSessionId(session.id) } }} /></Suspense> : tasksOpen ? <Suspense fallback={pageFallback}><TasksView newTaskFor={taskFor} openTask={taskToOpen} onReviewChanges={(sessionId) => { setTasksOpen(false); reviewChanges(sessionId) }} agents={agents} projects={projects} runtimes={runtimes} sessions={snapshot?.sessions ?? null} permissions={snapshot?.permissions ?? NO_PERMISSIONS} connected={connection === 'connected'} onBack={() => setTasksOpen(false)} onOpenSession={(sessionId) => { setTasksOpen(false); const session = sessions.find((item) => item.id === sessionId); if (session) { setSelectedAgentId(session.agentId || null); setSelectedSessionId(session.id) } }} /></Suspense> : schedulesOpen ? <Suspense fallback={pageFallback}><SchedulesView automations={snapshot?.automations ?? []} agents={agents} connected={connection === 'connected'} paused={schedulesPaused} nowMs={schedulesNowMs} agentId={schedulesAgentId} loadError={schedulesError} onBack={() => setSchedulesOpen(false)} onCreate={createAutomation} onUpdate={updateAutomation} onSetEnabled={setAutomationEnabled} onRunNow={runAutomationNow} onDelete={deleteAutomation} onLoadRuns={loadAutomationRuns} onPreview={previewAutomation} onSetPaused={setAutomationsPaused} onOpenSession={openAutomationSession} /></Suspense> : analyticsOpen ? <Suspense fallback={pageFallback}><AnalyticsView sessions={sessions} agents={agents} quotas={snapshot?.quotas ?? []} accounts={usageAccounts} connected={connection === 'connected'} onRefreshQuota={refreshQuota} onTurnOnUsage={openUsageSetting} onBack={closeAnalytics} onOpenSession={(sessionId) => { const target = sessions.find((item) => item.id === sessionId); if (target) { closeAnalytics(); setSideSessionId(null); selectSession(target) } }} /></Suspense> : blobPage && draft ? <Suspense fallback={pageFallback}><BlobPage mode={blobPage.mode} agent={editingAgent} onOpenMemory={() => { setSettingsInitialPage('Memory'); setSettingsFocus(null); setSettingsSheet(true) }} onOpenSkills={() => { setSettingsInitialPage('Skills'); setSettingsFocus(null); setSettingsSheet(true) }} changes={draft && baseline ? changedFields(draft, baseline) : []} onDuplicate={editingAgent ? () => void duplicateAgent(editingAgent) : undefined} onExport={editingAgent ? () => void exportBlob(editingAgent) : undefined} draft={draft} runtime={draftRuntime} session={blobPage.mode === 'edit' ? selectedSession : null} runtimes={runtimes} projects={projects} sessions={pageSessions} legacyCount={pageLegacy.length} connected={connection === 'connected'} saving={busy} dirty={draftDirty} ready={draftReady} canStartSession={connection === 'connected' && !busy && runtimeUsable(draftRuntime)} error={formError} remoteNotice={remoteNotice} errors={fieldErrors} execution={executionFromAgent(editingAgent)} autoApprovals={snapshot?.autoApprovals ?? []} bypassNotices={snapshot?.bypassNotices ?? []} onDraftChange={(next) => { setDraft(next); setFormError(null) }} onExecutionGate={(gate) => { executionGate.current = gate }} onBack={() => closeBlobPage(editingAgent?.id ?? activeSelectedAgent?.id ?? null)} onSave={() => void saveBlob()} onCancel={() => { const source = remoteNotice && editingAgent ? draftFromAgent(editingAgent) : baseline; if (!source) return; setDraft(source); setBaseline(source); setRemoteNotice(null); setFormError(null) }} onArchive={() => { if (editingAgent) setArchiveTarget(editingAgent) }} onNewSession={() => { if (editingAgent) newSession(editingAgent.id) }} onOpenSession={(session) => { setSelectedSessionId(session.id); closeBlobPage(editingAgent?.id ?? null) }} /></Suspense> : <>
        <ChatBackgroundLayer empty={conversationEmpty} />
        {selectedSession && <h1 id="page-title" className="sr-only">{pageTitle}</h1>}
        {selectedSession && <ConversationStatusLine conversationId={(sideSession ?? selectedSession).id} name={agentName} state={activePermission && activePermission.sessionId === (sideSession ?? selectedSession).id ? activePermission.kind === 'question' ? 'question' : 'approval' : !runtimeReady && turnLive ? 'offline' : turnLive ? 'working' : ['error', 'failed'].includes(String((sideSession ?? selectedSession).state)) ? 'failed' : 'idle'} />}
        <IconRegion value="nav"><header className="chat-header">
          <div className="chat-title">
            {activeSelectedAgent && !sideSession && !professional && !desk && <button className="icon-button chat-convos-toggle" title={convosOpen ? 'Hide conversations' : 'Show conversations'} aria-label={convosOpen ? 'Hide conversations' : 'Show conversations'} aria-pressed={convosOpen} onClick={() => setConvosVisible(!convosOpen)}>{convosOpen ? <PanelLeftClose size={16} /> : <PanelLeft size={16} />}</button>}
            {/* A side conversation says whose work it is on the header's own line, after a back arrow to the conversation it
                came from (owner, 29 November 2026: both modes). */}
            {sideSession && (() => { const parentId = sideSession.link?.spawnedFromSessionId ?? sideSession.link?.originSessionId; const parent = parentId ? sessions.find((session) => session.id === parentId) : undefined; const owner = parent ? agents.find((agent) => agent.id === parent.agentId) : undefined; const words = waitingProfessional ? (parent ? `Subagent of ${parent.title?.trim() || 'a chat'}` : 'Subagent') : owner ? `Working for ${owner.name}` : null; return <span className="side-lineage"><button type="button" className="icon-button tiny side-back" aria-label={parent ? `Back to ${parent.title?.trim() || 'the conversation'}` : 'Back'} title="Back" onClick={closeSideConversation}><ArrowLeft size={14} aria-hidden="true" /></button>{words && <span title={words}>{words}</span>}</span> })()}
            {sideSession
              ? <SideConversationHeader peer={sidePeer} peerName={sidePeer?.name ?? sideSession.link?.peerName ?? 'Teammate'} target={sideAgent} targetName={sideAgent?.name ?? 'Teammate'} topic={sideTopic(sideSession)} />
              : activeSelectedAgent
                ? professional
                  ? <><RuntimeMark provider={selectedRuntime?.provider} size={16} />{selectedSession && <ConversationCrumb project={currentProjectName} title={selectedSession.title && selectedSession.title !== activeSelectedAgent.name ? selectedSession.title : 'New chat'} />}</>
                  : <>{runtimeLogos && <RuntimeMark provider={selectedRuntime?.provider} size={15} />}<button type="button" className="chat-title-button" aria-label={`Edit ${activeSelectedAgent.name}`} title={`${Noun} settings`} onClick={() => openEdit(activeSelectedAgent)}>{activeSelectedAgent.name}</button><RuntimeProblemMarker runtime={selectedRuntime} onOpenSettings={() => { setSettingsInitialPage('Agents'); setSettingsFocus(null); setSettingsSheet(true) }} />{selectedSession && <ConversationCrumb project={currentProjectName} title={selectedSession.title && selectedSession.title !== activeSelectedAgent.name ? selectedSession.title : 'New chat'} />}</>
                : hasActiveBlobs ? <strong className="chat-title-text">{agentName}</strong> : null}
          </div>
          <div className="header-actions" hidden={!hasActiveBlobs && !selectedSession}>

            {sideSession && <ApprovalPill mode={headerMode} />}
            {!sideSession && !convosOpen && <button className="icon-button" title={conversationEmpty ? 'This conversation is already fresh' : 'Start a fresh conversation'} aria-label="New conversation" disabled={!canStartSession || conversationEmpty} onClick={(event) => newSession(undefined, event.currentTarget)}><SquarePen size={16} /></button>}
            {!sideSession && typeof selectedSession?.fanoutId === 'string' && <button type="button" className="ghost-button small conversation-compare-link" title="See every employee's answer side by side" onClick={() => { setCompareId(selectedSession.fanoutId as string); setCompareOpen(true) }}><Split size={13} aria-hidden="true" />Compare answers</button>}
            {!sideSession && <button className={`icon-button ${terminalDockOpen ? 'active' : ''}`} title="Terminal (Ctrl+`)" aria-label="Toggle terminal" aria-pressed={terminalDockOpen} onClick={() => setTerminalDockOpen((open) => !open)}><SquareTerminal size={16} /></button>}
            <button className={`icon-button ${inspectorOpen ? 'active' : ''}`} title="Details" ref={detailsToggleRef} aria-label="Details" aria-pressed={inspectorOpen} onClick={toggleInspector}><PanelRight size={16} /></button>
            <div className="more-menu-wrap" onKeyDown={(event) => { if (event.key === 'Escape') { setMoreOpen(false); restoreMoreFocus() } }}>
              <button className="icon-button" title="More options" aria-label="More options" aria-haspopup="menu" aria-expanded={moreOpen} onClick={() => setMoreOpen((open) => !open)}><MoreHorizontal size={17} /></button>
              {moreOpen && <div className="menu-surface more-menu" role="menu"><button className="menu-item" role="menuitem" disabled={refreshing} onClick={() => { setMoreOpen(false); void refresh() }}><RefreshCw size={15} />Refresh state</button><button className="menu-item" role="menuitem" disabled={!selectedSession} onClick={() => { setMoreOpen(false); showUsage() }}><Gauge size={15} />Usage details</button><button className="menu-item" role="menuitem" disabled={!selectedSession} onClick={() => { setMoreOpen(false); void exportConversation(true) }}><ClipboardCopy size={15} />Copy as Markdown</button><button className="menu-item" role="menuitem" disabled={!selectedSession} onClick={() => { setMoreOpen(false); void exportConversation(false) }}><FileDown size={15} />Export as Markdown…</button><button className="menu-item" role="menuitem" disabled={!selectedSession} onClick={() => { setMoreOpen(false); void exportConversation(false, 'html') }}><FileCode2 size={15} />Export as a web page…</button>{activeSelectedAgent && <button className="menu-item" role="menuitem" onClick={() => { setMoreOpen(false); openEdit(activeSelectedAgent) }}><Settings2 size={15} />{Noun} settings</button>}{selectedSession && !sideSession && handoffChoices > 0 && <><button className="menu-item" role="menuitem" onClick={() => { setMoreOpen(false); setHandoffError(null); setHandoffLimited(null); setHandoffOpen(true) }}><ArrowUpRight size={15} />Continue in another {noun}…</button><button className="menu-item" role="menuitem" disabled={!selectedSession || isDraftSession(selectedSession) || !sessionMessages.length || connection !== 'connected'} onClick={() => { setMoreOpen(false); if (selectedSession) void branchConversation(selectedSession.id) }}><GitBranch size={15} />Branch this conversation</button></>}<span className="menu-separator" />{platform.tray && <button role="menuitem" className="menu-item danger" onClick={() => { setMoreOpen(false); requestQuit() }}><X size={15} />Quit Retinue</button>}</div>}
            </div>
          </div>
        </header></IconRegion>
        {/* Lineage (28 November 2026, after T3 Code): a child conversation says whose it is, fixed under the header. */}

        <ConnectionBanner state={connection} attempts={reconnectAttempts} failed={reconnectFailed} onRetry={retryConnection} />

        {errorStrip}
        {archiveNotice && <ProblemLine className="window-problem" tone="info" role="status" text={archiveNotice} onDismiss={() => setArchiveNotice(null)} dismissLabel="Dismiss notice" />}

        {!selectedSession ? <>{requestNode}<EmptyConversation connected={connection === 'connected'} hasRuntime={runtimes.length > 0} hasAgent={!!activeSelectedAgent} runtimeReady={runtimeReady} runtimeStatus={selectedRuntime?.status} accent={accent} mood={selectedMood} agentName={agentName} look={activeSelectedAgent ? agentLook(activeSelectedAgent) : null} onNewSession={(anchor) => newSession(undefined, anchor)} needsCeo={!managerOf(agents)} onHireCeo={() => setCeoSetupSignal((value) => value + 1)} hiring={ceoSetupSignal > 0 && !hasActiveBlobs && !managerOf(agents) && connection === 'connected' ? <ManagerSetupCard bare runtimes={runtimes.filter((runtime) => runtimeUsable(runtime))} disabled={connection !== 'connected'} onCreate={createOnboardedBlob} openSignal={ceoSetupSignal} onCancel={() => setCeoSetupSignal(0)} /> : null} onCreate={() => openCreate()} onRefresh={() => void refreshRuntimes()} /></> : <>
          {!sideSession && <ContextTip session={selectedSession} onNewConversation={() => newSession()} />}
          <div className="conversation-frame">
            {findIn === selectedSession.id && <FindBar key={`find-${selectedSession.id}`} sessionId={selectedSession.id} onGo={setSearchTarget} onClose={() => { setFindIn(null); composerRef.current?.focus() }} />}
            {!sideSession && <ChangeBanner session={nowBarHere ? { ...selectedSession, files: [] } : selectedSession} dismissed={reviewDismissals[selectedSession.id] ?? []} onDiff={(path, content) => setDiffViewer({ path, content })} onUndo={(edits, label) => setRevertTarget({ sessionId: selectedSession.id, edits, label })} onDismiss={(ids) => setReviewDismissals((current) => ({ ...current, [selectedSession.id]: [...(current[selectedSession.id] ?? []), ...ids] }))} />}
            {conversationScrollable && <ConversationOutline key={selectedSession.id} sessionId={selectedSession.id} items={outlineItems} />}
          <section ref={attachMessageList} className="message-list" aria-label="Conversation" onScroll={(event) => { const node = event.currentTarget; const gap = gapBelow(node); stickToBottom.current = followsBottom(stickToBottom.current, lastScrollTop.current, node, performance.now() < pinHeldUntil.current); lastScrollTop.current = node.scrollTop; setFarFromBottom((shown) => jumpLatestShown(shown, gap)); if (transcriptStart > 0 && !stickToBottom.current && node.scrollTop < LOAD_EARLIER_WITHIN) loadEarlierRows() }}>
            <div className="conversation-layout">
              <div className="chat-column" role="log" aria-label="Messages" aria-live="polite" aria-relevant="additions" aria-busy={selectedSession.state === 'working' || selectedSession.state === 'starting'}>
              {transcriptStart > 0 && <button type="button" className="link-btn transcript-load-earlier" onClick={loadEarlierRows}>Show earlier messages</button>}
              {groupedConversationItems.length === 0 && visiblePendingSends.length === 0 && !waitingDelegation && !sideSession ? <div className="session-first-state"><BlobCanvas color={accent || '#e6e9ee'} size={112} mood={selectedMood} effectOverscanTop={118} look={activeSelectedAgent ? agentLook(activeSelectedAgent) : null} label={activeSelectedAgent?.name ?? agentName} /><h2>{runtimeReady ? 'Ready when you are.' : 'This employee needs attention.'}</h2><HazeSkyClock /><p>{runtimeReady ? currentProjectName ? <>Ask {agentName} to explore <code>{currentProjectName}</code> or make a change.</> : <>Ask {agentName} a question or make a change.</> : selectedRuntime?.status === 'error' ? 'Open Settings → Coding agents. Update or repair this CLI, then choose Scan again.' : 'Open Settings → Coding agents and scan again before starting a conversation.'}</p>{runtimeReady && (selectedSession && projectOfSession(selectedSession, projects)?.id ? <ProjectSuggestions projectId={projectOfSession(selectedSession, projects)!.id} onPick={startWith} /> : activeSelectedAgent?.systemRole === 'manager' && <FirstTasks onPick={startWith} />)}</div> : groupedConversationItems.map((item, index) => {
                if (index < transcriptStart) return null
                const noticeRun = shownNoticeRuns.member.get(item.id)
                const noticeRunDivider = noticeRun && noticeRun.id === item.id ? <NoticeRunDivider key={`run-${item.id}`} label={describeRun(noticeRun)} errors={noticeRun.errors > 0} open={openNoticeRuns.has(noticeRun.id)} onToggle={() => toggleNoticeRun(noticeRun.id)} /> : null
                if (noticeRun && !openNoticeRuns.has(noticeRun.id)) return noticeRunDivider
                // Owner, 14 November 2026: images made one after another sit side by side in one strip that scrolls.
                const imageOf = (entry: (typeof groupedConversationItems)[number] | undefined) => entry?.kind === 'message' && String(entry.value?.role ?? '') === 'notice' ? generatedImageMeta(entry.value?.meta) : null
                if (imageOf(item) && imageOf(groupedConversationItems[index - 1])) return null
                if (imageOf(item) && imageOf(groupedConversationItems[index + 1])) {
                  const run: Array<{ id: string; meta: GeneratedImageMeta }> = []
                  for (let at = index; imageOf(groupedConversationItems[at]); at += 1) run.push({ id: groupedConversationItems[at]!.id, meta: imageOf(groupedConversationItems[at])! })
                  return <div key={item.id} className="generated-image-strip" role="group" aria-label={`${run.length} generated images`}>{run.map((entry) => <GeneratedImage key={entry.id} id={`conversation-message-${encodeURIComponent(entry.id)}`} sessionId={(sideSession ?? selectedSession)?.id} meta={entry.meta} />)}</div>
                }
                if (delegationFolded.has(item.id)) return null
                const delegationRun = delegationRunMap.get(item.id)
                if (delegationRun) return <div key={item.id} id={`conversation-message-${encodeURIComponent(item.id)}`}><DelegationGroup runtimes={runtimes} originSessionId={selectedSession?.id} onFollowUp={(row) => { setComposer((current) => `${current ? `${current}
` : ''}Check on ${row.name}'s work on "${row.topic}" and tell me where it stands.`); requestAnimationFrame(() => composerRef.current?.focus()) }} rows={buildDelegationRows(delegationRun, delegationLedger.records, sessions, agents, delegationApprovals, newestLegacyBySide, Date.now(), delegationQuestions)} onOpen={openSideConversation} /></div>
                const team = item.kind === 'message' ? teamItem(item.value!, item.id) : null
                const content = item.kind === 'activity-group'
                  ? (activityDetails || sideSession || !item.items.every((entry) => isMakingImage(entry)) ? <ActivitySummaryLine group={item} live={item === liveGroupItem && workingNow ? { ...workingNow, activity: turnActivityFor(selectedSession), plan: livePlan } : null} onDiff={(path, content) => setDiffViewer({ path, content })} /> : <ImageMakingCards group={item} />)
                  : item.kind === 'message'
                    ? (team && experiments.search && !team.props.id ? <div id={`conversation-message-${encodeURIComponent(item.id)}`}>{team}</div> : team) ?? <MessageItem note={item.value?.role === 'user' ? unreadNote(item.value) : null} live={index === lastAgentIndex && selectedSession.state === 'working'} id={`conversation-message-${encodeURIComponent(item.id)}`} message={item.value!} accent={accent} agentName={agentName} avatar={activeSelectedAgent ? <BlobCanvas decorative color={accent} size={36} look={agentLook(activeSelectedAgent)} label={agentName} /> : undefined} showAvatar={!isUserMessage(item.value) && (index === 0 || isPreviousItemNonMessageOrUser(groupedConversationItems, index))} mood={index === lastAgentIndex ? selectedMood : 'idle'} agents={agents} onOpenReference={openSideConversation} sourceSessionId={selectedSession?.id ?? ''} sourceMessages={sessionMessages} onJumpToMessage={jumpToMessage} onContextMenu={item.value?.role === 'user' && !sideSession ? (event) => openUserMessageMenu(event, item.value!) : undefined} onToggleReaction={experiments.messageActions && !sideSession && item.value?.id ? (emoji) => { void toggleMessageReaction(selectedSession.id, String(item.value!.id), emoji).catch(() => setError('Could not save your reaction. Try again.')) } : undefined} onTroubleshoot={managerOf(agents) && activeSelectedAgent && activeSelectedAgent.systemRole !== 'manager' ? (turnId) => void askCeoToTroubleshoot(selectedSession.id, turnId) : undefined} />
                    : <ActivityItem ways={{ 'open-settings': () => { setSettingsInitialPage('Agents'); setSettingsFocus(null); setSettingsSheet(true) }, ...(canStartSession && !sideSession ? { 'new-conversation': () => void continueInNewConversation(), 'hand-over': () => { setHandoffError(null); setHandoffLimited(null); setHandoffOpen(true) } } : {}) }} item={item} onDiff={(path, content) => setDiffViewer({ path, content })} runtime={selectedRuntime} onSignedIn={() => void refresh()} onRetry={item === lastStop && !shownNoticeRuns.recovered.has(item.id) ? retryLastStop : undefined} onTroubleshoot={item.activityKind === 'turn' && item.activity?.state !== 'cancelled' && !shownNoticeRuns.recovered.has(item.id) && managerOf(agents) && activeSelectedAgent ? (choice) => void askCeoToTroubleshoot(selectedSession.id, typeof item.activity?.id === 'string' ? item.activity.id : null, choice) : undefined} sessionId={selectedSession.id} ceoConversation={activeSelectedAgent?.systemRole === 'manager'} />
                const message = item.kind === 'message' ? item.value : undefined
                const text = originalMessageText(message?.content ?? message?.text)
                const messageMeta = message?.meta && typeof message.meta === 'object' ? message.meta as Record<string, unknown> : {}
                const hasUserOrAssistantMessage = (message?.role === 'user' || message?.role === 'assistant') && !['blob_reply', 'blob_update', 'blob_message', 'delegation', 'auto_retry', 'watchdog_continuation', 'empty_turn_continuation'].includes(String(messageMeta.kind ?? ''))
                const actions = experiments.messageActions && !sideSession && hasUserOrAssistantMessage
                const userMessage = message?.role === 'user'
                const groupStart = !!message && !userMessage && (index === 0 || isPreviousItemNonMessageOrUser(groupedConversationItems, index))
                const files = experiments.changeReview && !sideSession && message ? filesUnderReply(selectedSession, message) : []
                // While the turn still runs its newest thought is the working line's; the settled "Thought for N s" waits until it ends.
                const replyIsLive = turnLive && (liveTurn === true || (typeof message?.turnId === 'string' && liveTurn === message.turnId))
                const replyThought = item.kind === 'message' && !replyIsLive && message?.role === 'assistant' && hasUserOrAssistantMessage && typeof message.turnId === 'string' && lastReplyByTurn.get(message.turnId) === item.id ? thoughts.get(message.turnId) ?? null : null
                return <Fragment key={item.id}>
                  {noticeRunDivider}
                  {actions && message ? <div className={`message-action-shell${userMessage ? ' user' : ''}${groupStart ? ' group-start' : ''}`} onKeyDown={(event) => {
                    if (!userMessage || !(event.key === 'ContextMenu' || (event.key === 'F10' && event.shiftKey))) return
                    event.preventDefault()
                    const row = event.currentTarget.querySelector<HTMLElement>('.message-row')
                    if (!row) return
                    const rect = row.getBoundingClientRect()
                    row.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: rect.left + Math.min(rect.width, 120), clientY: rect.top + Math.min(rect.height, 48) }))
                  }}>{content}<div className="message-footer"><MessageActions text={text} time={messageClock(message?.createdAt)} reactions={Array.isArray(message.reactions) ? message.reactions as string[] : []} canReply={!!text.trim() && !!message.id} onReply={() => stageMessageReply(message)} onEdit={userMessage && !sideSession && connection === 'connected' && lastUserMessageId === message.id ? () => void editLastMessage(message) : undefined} editLabel={sessionBusy ? 'Stop and edit' : 'Edit and resend'} onToggleReaction={(emoji) => toggleMessageReaction(selectedSession.id, String(message.id), emoji)} onError={setError} />{replyThought && <ThoughtDisclosure thought={replyThought} />}</div></div> : replyThought ? <>{content}<div className="message-footer thought-only"><ThoughtDisclosure thought={replyThought} /></div></> : content}
                  {files.length > 0 && <ChangeReview files={files} folder={(selectedSession.link?.worktree as { path?: string } | undefined)?.path ?? selectedSession.projectPath} dismissed={reviewDismissals[selectedSession.id] ?? []} onKeep={(ids) => dismissReviewFile(selectedSession.id, ids)} onRevert={(edits, label) => setRevertTarget({ sessionId: selectedSession.id, edits, label })} onDiff={(path, content) => setDiffViewer({ path, content })} onReview={() => setChangesFor({ sessionId: selectedSession.id, path: null, scope: 'turn', turnId: typeof message?.turnId === 'string' ? message.turnId : null })} />}
                </Fragment>
              })}
              {visiblePendingSends.map((item) => <article key={item.id} data-state={item.status} className={`message-row user pending ${item.status}`} aria-label="You, sending" aria-busy={item.status === 'sending'}>
                <div className="message-content"><div className="message-bubble-wrap"><div className="message-bubble"><SafeMessageText text={item.text} /></div></div>
                  {item.status === 'sending'
                    ? <div className="message-pending-note" role="status">{item.attachments ? `Sending with ${item.attachments} ${item.attachments === 1 ? 'file' : 'files'}…` : 'Sending…'}</div>
                    : <ProblemLine className="message-pending-note failed" role="alert" text={item.error || 'This message could not be sent.'} actions={[
                      { key: 'send-again', label: item.ambiguous ? 'Send again' : 'Try again', icon: RotateCw, onClick: () => void deliverPendingSend(item, item.ambiguous === true) },
                      { key: 'edit', label: 'Edit', icon: Pencil, onClick: () => editFailedSend(item) },
                    ]} />}
                </div>
              </article>)}
              {!nowBarHere && requestNode}
              {!sideSession && lastTurnWasPlan && !latestPlanId && <div className="plan-ready-bar" role="status"><span>Plan mode is on. Approve the plan to let {agentName} start building.</span><button type="button" className="primary-button small" onClick={() => void approvePlan()}>Approve &amp; build</button></div>}
              {latestPlan && !livePlan && <TurnPlan plan={latestPlan.plan} stopped={!turnLive || latestPlan.earlier} earlier={latestPlan.earlier} />}
              {selectedSession.state === 'starting' && runtimeReady && !nowBarHere && <div className="working-indicator starting"><WorkingMark label={`Starting ${agentName}…`} activity="starting" turnId={typeof selectedSession.turns?.at(-1)?.id === "string" ? String(selectedSession.turns.at(-1)!.id) : null} /></div>}
              {turnLive && !runtimeReady && <p className="working-indicator paused">{agentName} is paused</p>}
              {workingNow && !liveGroupItem && (livePlan
                ? <LivePlanLine live={livePlan}><WorkingMark {...workingNow} activity={turnActivityFor(selectedSession)} turnId={typeof selectedSession.turns?.at(-1)?.id === "string" ? String(selectedSession.turns.at(-1)!.id) : null} step={liveStepFor(livePlan)} /></LivePlanLine>
                : <div className="working-indicator"><WorkingMark {...workingNow} activity={turnActivityFor(selectedSession)} turnId={typeof selectedSession.turns?.at(-1)?.id === "string" ? String(selectedSession.turns.at(-1)!.id) : null} /></div>)}
              {waitingDelegation && selectedSession.state !== 'working' && <div className="working-indicator waiting"><WorkingMark label={`Waiting for a free working slot for ${sideAgent?.name ?? agentName}…`} activity="waiting" turnId={typeof selectedSession.turns?.at(-1)?.id === "string" ? String(selectedSession.turns.at(-1)!.id) : null} /></div>}
              </div>
            </div>
          </section>
          </div>
          {!sideSession && <ReplyAnnotator container={messageListRef} full={annotations.length >= MAX_ANNOTATIONS} onAdd={addAnnotation} />}
          {!sideSession && selectedSession && !isDraftSession(selectedSession) && <SubbotFleet sessionId={selectedSession.id} parent={activeSelectedAgent ?? undefined} onOpen={openSideConversation} />}
          {sideSession?.link?.subbot === true ? <SubbotComposer sessionId={sideSession.id} name={agents.find((agent) => agent.id === sideSession.agentId)?.name ?? 'this helper'} onClose={closeSideConversation} /> : sideSession ? <div className="side-close"><button type="button" className="secondary-button" onClick={closeSideConversation}>Close chat</button></div> : selectedSession?.imported?.readOnly ? <ImportedBar session={selectedSession} agents={agents} providerOf={(agent) => runtimes.find((runtime) => runtime.id === agent.runtimeId)?.provider ?? null} onContinued={(result, agent) => continueImported(result, agent)} /> : selectedSession?.link?.movedTo ? <Suspense fallback={<div className="moved-bar" aria-busy="true" />}><MovedBar sessionId={selectedSession.id} movedTo={selectedSession.link.movedTo} machines={machines} onMoved={() => { void refresh(); void reloadMachines() }} /></Suspense> : <div className="composer-wrap">
            {ownerGrants.filter((grant) => grant.sessionId === selectedSession?.id).map((grant) => <OwnerComputerBar key={grant.sessionId} grant={grant} name={agents.find((agent) => agent.id === grant.agentId)?.name ?? agentName} />)}
            {/* Issue #14: always mounted and never moved; showing or hiding is opacity only, and a click jumps straight to the latest message. */}
            <button type="button" className={`jump-latest${farFromBottom ? ' is-shown' : ''}`} aria-hidden={!farFromBottom} tabIndex={farFromBottom ? 0 : -1} title="Back to the latest message" onClick={() => { const node = messageListRef.current; if (!node) return; stickToBottom.current = true; node.scrollTop = node.scrollHeight; setFarFromBottom(false) }}><span>Jump to latest</span><ArrowDown size={14} aria-hidden="true" /></button>
            {usageTip && <UsageTip tip={usageTip} onDismiss={() => dismissUsageTip(usageTip)} onViewUsage={() => showUsage()} />}
            {inDesktop && connection === 'connected' && !runtimeReady && <AgentOfflineStrip key={selectedRuntime?.id ?? 'none'} runtime={selectedRuntime} agentName={agentName} onStart={refreshRuntimes} onDetails={() => { setSettingsInitialPage('Agents'); setSettingsFocus(null); setSettingsSheet(true) }} />}
            {selectedSession.interrupted === true && !sessionBusy && runtimeReady && <InterruptedStrip key={`interrupted-${selectedSession.id}`} sessionId={selectedSession.id} onError={setError} />}
            {nowBarHere && <NowBar key={selectedSession.id} session={runtimeReady ? selectedSession : null} agentName={agentName} request={requestNode} stopping={busy} onStop={() => void cancelTurn()} onReview={() => { const cards = messageListRef.current?.querySelectorAll<HTMLElement>('.change-review'); const card = cards?.[cards.length - 1]; card?.scrollIntoView({ block: 'center' }); card?.querySelector<HTMLButtonElement>('button')?.focus({ preventScroll: true }) }} />}
            <div data-tour="composer" className={`composer-box ${composerDropActive ? 'drop-active' : ''}`} onMouseDown={(event) => { if (event.button === 0 && isComposerGap(event.target, event.currentTarget)) { event.preventDefault(); composerRef.current?.focus() } }} onDragOver={(event) => { if (!Array.from(event.dataTransfer.items).some((item) => item.kind === 'file')) return; event.preventDefault(); setComposerDropActive(true) }} onDragLeave={(event) => { if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setComposerDropActive(false) }} onDrop={(event) => { setComposerDropActive(false); const files = Array.from(event.dataTransfer.files); if (!files.length) return; event.preventDefault(); addDroppedFiles(files) }}>
              <ComposerStatus activitySession={connection === 'connected' ? selectedSession : null} onInterrupt={turnLive && composer.trim() && !busy ? () => void interruptAndSend() : undefined} quiet={quiet ? quietLine(quiet) : null} items={promptQueue?.items ?? []} paused={promptQueue?.paused ?? false} sessionBusy={sessionBusy} notice={resumeNote ?? deliveryNotice} queueError={queueAction?.error} resuming={queueAction?.resuming} nowMs={queueNowMs} disabled={connection !== 'connected' || queueAction?.pending} limit={limitLine} editing={queueEdit && queueEdit.key === composerKey ? { id: queueEdit.id, onCancel: cancelQueueEdit } : null} botName={agentName} waiting={waitingLine} steer={steerAvailable && selectedSession?.state === 'working'} waitNote={queueWaitNote} onResume={resumeQueue} onSendNow={sendQueuedNow} onSteer={(id) => void steerQueued(id)} onStopAndSend={turnLive ? (id) => void stopAndSendQueued(id) : undefined} onEdit={editQueued} onDelete={(id) => { if (queueEdit?.id === id) cancelQueueEdit(); deleteQueued(id) }} onReorder={reorderQueued} onCancelRetry={cancelAutoRetry} />
              {replyTarget && <ReplyContextStrip target={replyTarget} onCancel={() => { replyTargetRef.current = null; setReplyTarget(null) }} />}
              {editingLast && editingLast.sessionId === selectedSession?.id && <div className="edit-last-strip" role="status"><SquarePen size={13} aria-hidden="true" /><span>{editingLast.stopped ? 'Reply stopped. ' : ''}Editing your last message. Sending makes it a new prompt; the agent still has the earlier one.</span><button type="button" className="reply-context-cancel" aria-label="Stop editing" title="Stop editing" onClick={() => { setEditingLast(null); setComposer('') }}><X size={14} aria-hidden="true" /></button></div>}
              <AnnotationTray annotations={annotations} onRemove={(index) => setAnnotations((current) => current.filter((_, position) => position !== index))} />
              <AttachmentTray attachments={attachments} onRemove={removeAttachment} />
              <ComposerTags text={composer} agents={agents} projects={projects} />
              {(localFiles.length > 0 || localFileError) && <div className="composer-file-ref" role="group" aria-label={localFiles.length > 1 ? 'Attached files' : 'Attached file'}>
                {localFiles.map((file) => <span key={file.path} className="composer-file-chip" title={file.path}><Paperclip size={12} aria-hidden="true" /><strong>{file.fileName}</strong><small>{formatBytes(file.sizeBytes)} · sent as a path</small><button type="button" aria-label={`Remove ${file.fileName}`} onClick={() => { setLocalFiles((current) => current.filter((item) => item.path !== file.path)); setLocalFileError(null) }}><X size={12} aria-hidden="true" /></button></span>)}
                {localFileError && <span className="composer-file-error" role="alert">{localFileError}</span>}
              </div>}
              {clipboardReadPending && <p className="clipboard-paste-status" role="status">Preparing pasted image…</p>}
              {slashCommand && <SlashCommandChip command={slashCommand} onRemove={() => setSlashCommand(null)} />}
              {slash && slashCandidates.length > 0 && <SlashMenu items={slashCandidates} activeIndex={slash.index} onPick={pickSlash} onHover={(index) => setSlash((current) => current ? { ...current, index } : current)} />}
              {hashRef && !mention && <ProjectPicker projects={projects} query={hashRef.query} activeIndex={hashRef.index} onPick={pickProject} onHover={(index) => setHashRef((current) => current ? { ...current, index } : current)} />}
              {mention && <MentionPicker agents={agents.filter((agent) => agent.id !== activeSelectedAgent?.id && !agent.hidden)} query={mention.query} activeIndex={mention.index} onPick={pickMention} onHover={(index) => setMention((current) => current ? { ...current, index } : current)} files={fileCandidates} onPickFile={pickFileMention} />}
              <SuggestionTextarea ref={composerRef} value={composer} suggestion={suggestion} dismissSuggestion={dismissSuggestion} onAcceptSuggestion={setComposer} onFocus={() => { composerTypingRef.current = true; setDraftFocus(composerKey, true) }} onBlur={() => { composerTypingRef.current = false; setDraftFocus(composerKey, false) }} onChange={(event) => { let value = event.target.value; let caret = event.target.selectionStart ?? value.length; const autoHash = hashRef?.auto ? hashRef.start : null; const left = autoHash === null ? null : leaveProjectStep(value, caret, autoHash, projects); if (left) { value = left.text; caret = left.caret; requestAnimationFrame(() => composerRef.current?.setSelectionRange(left.caret, left.caret)) } setComposer(value); const slashFound = slashQuery(value, caret); setSlash(slashFound ? { ...slashFound, index: 0 } : null); const found = slashFound ? null : mentionQuery(value, caret); setMention(found ? { ...found, index: 0 } : null); const hash = (slashFound || found) ? null : hashQuery(value, caret); setHashRef(hash && projects.length && !/^\s/.test(hash.query) ? { ...hash, index: 0, auto: hash.start === autoHash } : null) }} onPaste={handleComposerPaste} onKeyDownCapture={(event) => { if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === 'v') pasteNativeComposerImage() }} onKeyDown={(event) => {
                if (event.nativeEvent.isComposing) return
                const decision = composerApprovalChoice(event.nativeEvent, requestHere ? activePermission : null, { empty: !composer && !attachments.length, shownForMs: performance.now() - approvalShown.current.at, moved: movedFor.current === activePermission?.id })
                if (decision && activePermission) { event.preventDefault(); if (!busy) void answerPermission(activePermission, decision); return }
                const enter = mainComposerEnterAction(event.nativeEvent, sendShortcut)
                if (enter === 'send-and-next') {
                  event.preventDefault()
                  if (!event.repeat) void sendAndNext()
                  return
                }
                if (event.key === 'Backspace' && slashCommand && !composer) { event.preventDefault(); setSlashCommand(null); return }
                if (slash && slashCandidates.length) {
                  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') { event.preventDefault(); setSlash({ ...slash, index: (slash.index + (event.key === 'ArrowDown' ? 1 : slashCandidates.length - 1)) % slashCandidates.length }); return }
                  if (event.key === 'Enter' || event.key === 'Tab') { event.preventDefault(); pickSlash(slashCandidates[Math.min(slash.index, slashCandidates.length - 1)]); return }
                  if (event.key === 'Escape') { event.preventDefault(); setSlash(null); return }
                }
                if (mention && mentionCount) {
                  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') { event.preventDefault(); setMention({ ...mention, index: (mention.index + (event.key === 'ArrowDown' ? 1 : mentionCount - 1)) % mentionCount }); return }
                  if (event.key === 'Enter' || event.key === 'Tab') {
                    event.preventDefault()
                    const picked = Math.min(mention.index, mentionCount - 1)
                    if (picked < mentionCandidates.length) pickMention(mentionCandidates[picked]!)
                    else pickFileMention(fileCandidates[picked - mentionCandidates.length]!)
                    return
                  }
                  if (event.key === 'Escape') { event.preventDefault(); setMention(null); return }
                }
                if (hashRef && hashCandidates.length) {
                  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') { event.preventDefault(); setHashRef({ ...hashRef, index: (hashRef.index + (event.key === 'ArrowDown' ? 1 : hashCandidates.length - 1)) % hashCandidates.length }); return }
                  if (event.key === 'Enter' || event.key === 'Tab') { event.preventDefault(); pickProject(hashCandidates[Math.min(hashRef.index, hashCandidates.length - 1)]!); return }
                  if (event.key === 'Escape') {
                    event.preventDefault()
                    if (hashRef.auto && !hashRef.query) { const at = hashRef.start; setComposer(`${composer.slice(0, at)}${composer.slice(at + 1)}`); requestAnimationFrame(() => composerRef.current?.setSelectionRange(at, at)) }
                    setHashRef(null)
                    return
                  }
                }
                if (enter) { event.preventDefault(); void sendPrompt(undefined, enter === 'opposite'); return }
                if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return
                if (event.key === 'Escape' && !event.repeat && turnLive && !busy && !composer && !attachments.length && !localFiles.length && !annotations.length) { event.preventDefault(); void cancelTurn(); return }
                const recalled = queueEdit ? null : recallPrompt(event.key, composer, sentPrompts(selectedSession?.messages))
                if (recalled !== null) { event.preventDefault(); setComposer(recalled); requestAnimationFrame(() => composerRef.current?.setSelectionRange(recalled.length, recalled.length)) }
              }} placeholder={!runtimeReady ? `${agentName}'s coding agent is not ready` : queueEdit && queueEdit.key === composerKey ? 'Edit the queued message, then send to save it' : limitUntil ? `A message you send now goes out at ${limitResetTime(limitUntil)}` : selectedSession.state === 'waiting_permission' ? `Answer the request above, or queue a message for ${agentName}${requestHere && activePermission && approvalChoices(activePermission.choices).allow && !['proposal', 'question'].includes(String(activePermission.kind)) ? '. Ctrl+Enter allows once, Ctrl+Backspace denies' : ''}` : sessionBusy ? composerDelivery.mode === 'steer' ? `Steer ${agentName} now` : `Queue a message for ${agentName}` : activeSelectedAgent?.systemRole === 'manager' && !(selectedSession.messages ?? []).some((message) => message.role === 'user') ? `Tell ${agentName} what needs doing. Type @ to name an employee` : `Message ${agentName}`} aria-label={`Message ${agentName}`} disabled={!runtimeReady || (busy && isDraftSession(selectedSession))} rows={1} />
              <div className="composer-control-strip" data-tour="controls">
                <div className="composer-controls-start">
                  <AttachMenu imagesSupported={imagesSupported} imagesDisabled={connection !== 'connected' || busy || !runtimeReady} imageCount={attachments.length} fileDisabled={connection !== 'connected' || busy || !runtimeReady || !selectedSession} onImages={addAttachments} onGenerateImage={generatesImages && connection === 'connected' && !busy && runtimeReady ? askForImage : undefined} onPickFile={() => { void (async () => { try { const path = await selectLocalFile(); if (!path) return; const info = await inspectLocalFile(path); addLocalFile({ fileName: info.fileName, path: info.path, sizeBytes: info.sizeBytes }) } catch (reason) { setLocalFileError(messageOf(reason)) } })() }} />
                  {selectedSession && !isDraftSession(selectedSession) && activeSelectedAgent?.systemRole === 'manager' && selectedSession.link?.kind !== 'side' && <LanesMenu sessionId={selectedSession.id} projectId={selectedSession.projectId ?? null} agents={agents} runtimes={runtimes} professional={waitingProfessional} disabled={connection !== 'connected'} />}
                  <PermissionModeControl planOn={planOn} planDisabled={sessionBusy} onPlanChange={(enabled) => void setPlanMode(enabled)} session={selectedSession} agent={activeSelectedAgent} disabled={connection !== 'connected' || activeSelectedAgent?.locked === true} locked={activeSelectedAgent?.locked === true} onSessionUpdated={(updated) => setSnapshot((current) => current ? mergeHydratedSession(current, updated.id, updated) : current)} onAgentUpdated={(updated) => mergeAgent(updated)} onError={(reason) => setError(messageOf(reason))} />
                  {/* Last in its group: it comes and goes with the draft, and nothing beside it moves. */}
                  <StashMenu disabled={connection !== 'connected' || busy} canStash={!!composer.trim() || attachments.some((item) => item.status === 'ready')} onStash={stashDraft} onRestored={restoreStashedDraft} onError={setError} />
                </div>
                <div className="composer-controls-end">
                  {selectedSession && activeSelectedAgent && <SessionExecutionControls session={selectedSession} agent={activeSelectedAgent} provider={selectedRuntime?.provider} locked={activeSelectedAgent.locked === true} onSessionUpdated={(updated) => setSnapshot((current) => current ? mergeHydratedSession(current, updated.id, updated) : current)} onAgentUpdated={(updated) => mergeAgent(updated)} onError={(reason) => setError(messageOf(reason))} />}
                  {(typeof selectedSession.contextUsed === 'number' || !!sessionQuota) && <ContextWindowIndicator used={selectedSession.contextUsed} size={selectedSession.contextSize} contextModel={selectedSession.contextModel} contextEstimated={selectedSession.contextEstimated} categories={selectedSession.contextCategories} model={contextModel} isNewConversation={(selectedSession.messages ?? []).length === 0} quota={sessionQuota} onOpenUsage={() => showUsage()} />}
                  {platform.nativeSpeech && speechEnabled && <DictationButton owner="desktop" modelId={speechModel} onFinal={(text) => setComposer((current) => (current ? `${current} ${text}` : text))} disabled={connection !== 'connected' || busy || selectedSession.state === 'waiting_permission' || !runtimeReady} />}
                  {/* One round button (A-27): Stop while there is nothing to send, otherwise Send or Queue. */}
                  {turnLive && (!nowBarHere || !!requestNode) && !composer.trim() && !annotations.length && !localFiles.length && !attachments.length && !(queueEdit && queueEdit.key === composerKey)
                    ? <button className="send-button cancel" onClick={() => void cancelTurn()} disabled={busy} aria-label="Stop" title="Stop"><span key="stop" className="send-icon" aria-hidden="true"><Square size={12} fill="currentColor" /></span></button>
                    : <button className="send-button" onClick={(event) => void sendPrompt(undefined, event.ctrlKey || event.metaKey)} disabled={connection !== 'connected' || busy || clipboardReadPending || (!composer.trim() && !annotations.length && !localFiles.length && !attachments.some((item) => item.status === 'ready')) || attachments.some((item) => item.status === 'staging') || !runtimeReady} aria-label={queueEdit && queueEdit.key === composerKey ? 'Save queued message' : limitUntil ? 'Send when the limit resets' : sessionBusy ? composerDelivery.mode === 'steer' ? 'Steer now' : 'Queue message' : 'Send message'} title={clipboardReadPending ? 'Preparing the pasted image' : connection !== 'connected' ? 'Waiting for the connection' : queueEdit && queueEdit.key === composerKey ? 'Save the queued message' : limitUntil ? `Goes out when the limit resets, at ${limitResetTime(limitUntil)}` : sessionBusy ? composerDelivery.mode === 'steer' ? `Steer this turn now. ${mainOppositeKeys(sendShortcut)} queues instead.` : `Add to the queue. ${mainOppositeKeys(sendShortcut)} sends the other way where supported.` : 'Send'}><span key={busy ? 'busy' : limitUntil ? 'later' : sessionBusy && composerDelivery.mode === 'queue' ? 'queue' : 'send'} className="send-icon" aria-hidden="true">{busy ? <LoaderCircle size={16} className="spinning" /> : limitUntil ? <Clock size={16} /> : sessionBusy && composerDelivery.mode === 'queue' ? <ListPlus size={17} /> : <ArrowUp size={17} />}</span></button>}
                </div>
              </div>
            </div>
          </div>}
        </>}
        </>}
        {!tasksOpen && !compareOpen && <TerminalDock session={selectedSession && !isDraftSession(selectedSession) ? selectedSession : null} sessions={sessions} sessionId={selectedSession && !isDraftSession(selectedSession) ? selectedSession.id : null} botName={activeSelectedAgent?.name ?? 'The employee'} open={terminalDockOpen} projectPath={selectedSession && !isDraftSession(selectedSession) ? selectedSession.projectPath ?? null : null} watchRequest={watchTool} onHide={() => setTerminalDockOpen(false)} onError={(message) => setError(message)} />}
      </main>

      {docVisible && openDoc && <DocumentPane doc={openDoc} expanded={docExpanded} onToggleExpanded={() => setDocExpanded((value) => !value)} onOpenLink={(url) => void openSafeLink(url)} />}
      <aside className="context-pane" aria-label="Conversation details" aria-hidden={!detailsVisible || docVisible} inert={!detailsVisible || docVisible}>
        {professional ? <section className="context-head compact pro-context-head">
          <span className="pro-context-logo" aria-hidden="true">{selectedRuntime?.provider ? <ProviderLogo provider={selectedRuntime.provider} size={18} /> : <Code2 size={16} />}</span>
          <h2 title={selectedSession?.title ?? undefined}>{selectedSession?.title?.trim() || 'New chat'}</h2>
          <p>{[selectedRuntime ? providerBrand(selectedRuntime.provider).name : null, currentProjectName].filter(Boolean).join(' · ') || 'No coding agent selected'}</p>
        </section> : <section className="context-head compact">
          {activeSelectedAgent ?<BlobCanvas color={accent} size={32} mood={selectedMood} look={agentLook(activeSelectedAgent)} label={activeSelectedAgent.name} /> : <span className="context-head-placeholder"><Code2 size={20} /></span>}
          <h2>{agentName}</h2>
          {(() => { const line = selectedSession?.title?.trim() || (selectedRuntime ? [labelize(selectedRuntime.provider), selectedRuntime.version].filter(Boolean).join(' · ') : 'No coding agent selected'); return line.toLowerCase() === agentName.trim().toLowerCase() ? null : <p>{line}</p> })()}
        </section>}
        <SessionRail employeeActions={portraitKit && activeSelectedAgent ? { onNewChat: () => newSession(activeSelectedAgent.id), canNewChat: canStartSession && !conversationEmpty, onGiveTask: connection === 'connected' ? () => { leavePages(); setTaskFor(activeSelectedAgent.id); setTasksOpen(true) } : undefined, onEdit: () => openEdit(activeSelectedAgent) } : undefined} agents={agents} provider={selectedRuntime?.provider ?? null} placeName={currentProjectName} isManager={activeSelectedAgent?.systemRole === 'manager'} onOpenSessionById={(sessionId) => { const target = sessions.find((item) => item.id === sessionId); if (!target) return; if (isSideSession(target)) openSideConversation(sessionId); else { setSideSessionId(null); selectSession(target) } }} onOpenSchedules={() => setSchedulesOpen(true)} active={detailsVisible} botName={activeSelectedAgent?.name ?? 'The employee'} canCreatePr={connection === 'connected' && !!selectedSession && !isDraftSession(selectedSession) && !selectedSession.archived && runtimeUsable(selectedRuntime)} onCreatePr={(repository) => selectedSession && setPullRequestFor({ sessionId: selectedSession.id, repository })} onReview={inDesktop && selectedSession && !isDraftSession(selectedSession) ? (path) => setChangesFor({ sessionId: selectedSession.id, path }) : undefined} workingBots={<WorkingBotsPanel sessions={sessions} agents={agents} selectedId={sideSessionId} selectedSessionId={selectedSession?.id ?? null} onOpen={openSideConversation} onOpenSession={(sessionId) => { const target = sessions.find((item) => item.id === sessionId); if (!target) return; if (isSideSession(target)) { setSideSessionId(sessionId) } else { setSideSessionId(null); selectSession(target) } }} onStop={(sessionId) => void runStop(sessionId)} background={snapshot?.background} onStopBackground={(sessionId, id) => rpc('session.background.stop', { sessionId, id }).then(() => undefined, (reason: unknown) => setError(messageOf(reason)))} onWatchTool={handleWatchTool} />} session={selectedSession} usage={snapshot?.usage ?? []} appliedModel={appliedModelState?.sessionId === selectedSession?.id ? appliedModelState?.model ?? null : null} onOpenFile={(path) => void openInEditor(path, selectedSession?.projectPath).catch((reason) => setError(messageOf(reason)))} onRevealFile={(path) => void revealInExplorer(path, selectedSession?.projectPath).catch((reason) => setError(messageOf(reason)))} onCopyPath={async (path) => { try { await navigator.clipboard.writeText(await resolveProjectFile(path, selectedSession?.projectPath)) } catch (reason) { setError(messageOf(reason)) } }} onDiff={(path, content) => setDiffViewer({ path, content })} onOpenFolder={(path) => void revealInExplorer(path, path).catch((reason) => setError(messageOf(reason)))} runtimeFacts={selectedRuntime ? [`${labelize(selectedRuntime.provider)} ${selectedRuntime.version ?? ''}`.trim(), `Sign-in: ${labelize(selectedRuntime.authState, 'unknown')}`, selectedRuntime.executablePath ? `Executable: ${selectedRuntime.executablePath}` : null].filter(Boolean).join(' · ') : undefined} />
      </aside>

      {!companion && <ContextualHints enabled={connection === 'connected' && !launchVisible && !onboardingVisible && !settingsSheet && !quickSwitcherOpen && !whatsNewOpen} />}
      {!companion && <TourHost enabled={connection === 'connected' && !launchVisible && !onboardingVisible && !settingsSheet} justOnboarded={onboardingCompleteThisRun} agentColor={activeSelectedAgent?.color ?? '#b7a7f4'} />}
      {quickSwitcherOpen && <QuickSwitcher items={quickSwitcherItems} needsYou={waitingSessionIds} initialQuery={commandQuery} tabs={commandTabs} onChoose={chooseQuickSwitcherItem} onClose={() => { setQuickSwitcherOpen(false); setCommandQuery('') }} />}
      {settingsDialog}
      {secretToSend && secretToSend.key === composerKey && <ConfirmDialog tone="warning" title={`This message seems to hold ${secretToSend.kind}`} body="It would be stored in this conversation and sent to the coding agent's provider. Under Settings, Secrets you can keep it on this computer and let an employee use it." confirmLabel="Send anyway" cancelLabel="Go back" onCancel={() => setSecretToSend(null)} onConfirm={() => { const { dueAt, opposite } = secretToSend; setSecretToSend(null); void sendPrompt(dueAt, opposite, true) }} />}
      {messageMenu && selectedSession?.id === messageMenu.sessionId && <MessageContextMenu position={messageMenu} canRetry={messageMenu.latest && connection === 'connected' && runtimeReady && !busy && !sessionBusy} onClose={closeMessageMenu} onRetry={() => {
        retryPrompt(messageMenu.sessionId, messageMenu)
      }} onBranch={messageMenu.first || connection !== 'connected' ? undefined : () => void branchConversation(messageMenu.sessionId, messageMenu.messageId, messageMenu.text)} onEdit={() => {
        setComposer(messageMenu.text)
        setConversationRefs(messageMenu.references)
        clearAttachments()
        replyTargetRef.current = messageMenu.replyTo
        setReplyTarget(messageMenu.replyTo)
        requestAnimationFrame(() => composerRef.current?.focus())
      }} />}
      {messageSearchOpen && experiments.search && <MessageSearch agents={agents} currentSessionId={selectedSession && !isDraftSession(selectedSession) ? selectedSession.id : null} initialQuery={commandQuery} tabs={commandTabs} onClose={() => { setMessageSearchOpen(false); setCommandQuery('') }} onChoose={(result) => {
        const session = sessions.find((s) => s.id === result.sessionId)
        if (!session) { setError('This conversation is no longer available.'); return }
        afterEdits(() => {
          leavePages()
          const owner = agents.find((a) => a.id === session.agentId && !a.archived)
          if (session.agentId && !owner) {
            void rpc<{ agent: Agent }>('agent.get', { agentId: session.agentId }).then(({ agent }) => {
              mergeAgent(agent); openSideConversation(session.id); setSearchTarget(result)
            }).catch(() => setError('Could not open this saved conversation.'))
          } else {
            if (session.link?.kind === 'side' || (!session.agentId && !agents.some((a) => !a.archived && a.runtimeId === session.runtimeId))) openSideConversation(session.id)
            else { setSideSessionId(null); selectSession(session) }
            setSearchTarget(result)
          }
        })
      }} />}
      {handoffOpen && selectedSession && <HandoffDialog agents={agents} sourceAgentId={activeSelectedAgent?.id ?? null} busy={handoffBusy} error={handoffError} limitedProvider={handoffLimited} providerOf={(agent) => runtimes.find((runtime) => runtime.id === agent.runtimeId)?.provider ?? null} onClose={() => setHandoffOpen(false)} onPick={(target) => void (async () => {
        setHandoffBusy(true)
        setHandoffError(null)
        await withFinally(async () => { try {
          const result = await rpc<{ draft?: string }>('session.handoff.draft', { fromSessionId: selectedSession.id })
          const draftText = typeof result.draft === 'string' ? result.draft : ''
          setHandoffOpen(false)
          selectAgent(target)
          saveDraft(draftKeyForAgent(target), draftText)
          requestAnimationFrame(() => composerRef.current?.focus())
        } catch (reason) { setHandoffError(messageOf(reason)) } }, () => setHandoffBusy(false))
      })()} />}
      {groupCreating && !companion && <CreateGroupDialog agents={agents} projects={projects} initialProjectId={selectedSession && !isDraftSession(selectedSession) ? selectedSession.projectId ?? null : null} onClose={() => setGroupCreating(false)} onCreated={(group) => { setGroupCreating(false); void groupsState.reload(); leavePages(); setGroupOpenId(group.id) }} />}
      {whatsNewOpen && !companion && <WhatsNewDialog onClose={() => setWhatsNewOpen(false)} onOpenLink={(url) => void openSafeLink(url)} />}
      {shortcutsOpen && experiments.shortcuts && <ShortcutSheet speechEnabled={speechEnabled} bindings={shortcutBindings} sendShortcut={sendShortcut} onClose={() => setShortcutsOpen(false)} />}
      {diagnosticsOpen && !companion && <DiagnosticsDialog onClose={() => setDiagnosticsOpen(false)} />}
      {fanoutOpen && !companion && <FanoutDialog agents={bots} projects={projects} runtimes={runtimes} initialAgent={activeSelectedAgent ?? null} onCancel={() => setFanoutOpen(false)} onStarted={(fanout) => { setFanoutOpen(false); setCompareId(fanout.id); setTasksOpen(false); setCompareOpen(true) }} />}
      {projectSettings && !companion && <ProjectSettingsDialog project={projectSettings} runtimes={runtimes} onClose={() => setProjectSettings(null)} onSaved={() => { setProjectSettings(null); void refresh() }} />}
      {newProjectOpen && !companion && <NewProjectDialog onCancel={() => finishNewProject(null)} onDone={finishNewProject} />}
      {staffProject && !companion && <StaffProjectDialog project={staffProject} ceoName={managerOf(agents)?.name ?? 'the CEO'} canAskCeo={!!managerOf(agents) && connection === 'connected'} onAskCeo={() => { const id = staffProject.id; setStaffProject(null); void askCeoToStaff(id) }} onHire={() => { const id = staffProject.id; setStaffProject(null); openTeam('hire', id) }} onSkip={() => setStaffProject(null)} />}
      <UndoToasts toasts={undoToasts} onRemove={removeUndoToast} onError={setError} />
      <Toasts />
      {importOpen && <Suspense fallback={null}><ImportDialog agents={agents} ceo={agents.find((agent) => agent.systemRole === 'manager' && !agent.archived) ?? null} onClose={() => { setImportOpen(false); void refresh() }} onOpen={(sessionId) => { void refresh().then(() => { const session = snapshotRef.current?.sessions?.find((item) => item.id === sessionId); if (session) selectSession(session) }) }} /></Suspense>}
      {revertTarget && <ConfirmDialog title={revertTarget.label.startsWith('all ') ? `Undo ${revertTarget.label}?` : `Revert ${revertTarget.label}?`} body={revertTarget.edits.length === 1 ? 'Only this turn’s saved change will be reversed. Later edits that conflict with it prevent the revert.' : `This turn’s ${revertTarget.edits.length} saved edits are reversed, newest first. Later edits that conflict with them stop the undo where it is.`} confirmLabel={revertTarget.edits.length === 1 ? 'Revert change' : 'Undo changes'} cancelLabel="Keep it" tone="warning" onConfirm={async () => {
        const { sessionId, edits } = revertTarget
        const done: string[] = []
        try {
          // One edit at a time, newest first: each reverse applies to the text the next one left.
          for (const edit of edits) {
            await rpc('file.revert', { sessionId, fileChangeId: edit.id })
            done.push(String(edit.id))
          }
          dismissReviewFile(sessionId, done)
          setRevertTarget(null)
        } catch (reason) {
          if (done.length) dismissReviewFile(sessionId, done)
          setRevertTarget(null)
          setError(done.length ? `Undid ${done.length} of ${edits.length} edits, then stopped: ${messageOf(reason)}` : messageOf(reason))
        }
      }} onCancel={() => setRevertTarget(null)} />}
      {diffViewer && <DiffViewer path={diffViewer.path} content={diffViewer.content} onClose={() => setDiffViewer(null)} />}
      {projectSearchOpen && !companion && <ProjectSearchDialog target={fileSearchTarget} canPreview={!!selectedSession && !isDraftSession(selectedSession)} initialQuery={commandQuery} tabs={commandTabs} onClose={() => { setProjectSearchOpen(false); setCommandQuery('') }} onMention={insertReference} />}
      <SecretRequests active={connection === 'connected'} />
      {!companion && <VaultUseRequests active={connection === 'connected'} />}
      {actionMachine && machineAction?.kind === 'project' && !companion && <Suspense fallback={null}><NewProjectOnMachine machine={actionMachine} initialMode={machineAction.mode} onClose={() => setMachineAction(null)} onStarted={(bot, sessionId) => { setMachineAction(null); setMachineView({ machineId: actionMachine.id, botId: bot.id, sessionId }) }} /></Suspense>}
      {actionMachine && machineAction?.kind === 'manage' && !companion && <Suspense fallback={null}><ManageMachine machine={actionMachine} onClose={() => setMachineAction(null)} /></Suspense>}
      {viewedMachine && viewedMachineBot && !companion && <Suspense fallback={null}><MachineConversation key={`${viewedMachine.id}-${viewedMachineBot.id}-${machineView?.sessionId ?? ''}`} initialSessionId={machineView?.sessionId ?? null} machine={viewedMachine} bot={viewedMachineBot} selfId={machineSelfId} onClose={() => setMachineView(null)} onMoved={(sessionId) => { setMachineView(null); setMovedHere(sessionId); void refresh(); void reloadMachines() }} /></Suspense>}
      {changesFor && selectedSession?.id === changesFor.sessionId && !companion && <Suspense fallback={null}><ChangesView sessionId={changesFor.sessionId} initialPath={changesFor.path} initialScope={changesFor.scope} initialTurnId={changesFor.turnId ?? null} botName={activeSelectedAgent?.name ?? 'The employee'} onClose={closeChanges} onSendComments={(text) => sendReviewComments(changesFor.sessionId, text)} onCreatePr={(repository) => { setChangesFor(null); setPullRequestFor({ sessionId: changesFor.sessionId, repository }) }} /></Suspense>}
      {pullRequestFor && selectedSession?.id === pullRequestFor.sessionId && <PullRequestDialog sessionId={pullRequestFor.sessionId} onCreated={() => void refresh()} repository={pullRequestFor.repository} botName={activeSelectedAgent?.name ?? 'The employee'} busy={['working', 'starting', 'waiting_permission', 'cancelling'].includes(selectedSession.state ?? '')} onSend={() => requestPullRequest(pullRequestFor.sessionId, pullRequestFor.repository)} onClose={() => setPullRequestFor(null)} />}
      {archivedBotsOpen && <ArchivedBots runtimes={runtimes} onClose={() => setArchivedBotsOpen(false)} onRestore={restoreAgent} onDelete={setPurgeTarget} />}
      {purgeTarget && <ConfirmDialog title={`Permanently delete ${agents.find((agent) => agent.id === purgeTarget.id)?.name || purgeTarget.name || 'this employee'}?`} body="This permanently removes the employee, all its conversations, and every side-conversation it took part in, including those shown under other employees. Its schedules and private memory are also removed. This cannot be undone. Project files and the coding agent's own history are kept. Stop any running work first." confirmLabel="Delete employee and conversations" cancelLabel="Keep employee" holdToConfirm successTitle="Employee deleted" successBody="The employee and its conversations were permanently removed from Retinue." onConfirm={async () => { await rpc('agent.purge', { agentId: purgeTarget.id, confirm: true }); await refresh() }} onComplete={() => setPurgeTarget(null)} onCancel={() => setPurgeTarget(null)} />}
      {quitPrompt && <QuitDialog affected={countInstallAffectedSessions(snapshot?.sessions ?? [], snapshot?.permissions ?? [])} onQuit={quitRetinue} onCancel={() => setQuitPrompt(false)} />}
      {pauseAllPrompt && <ConfirmDialog title="Pause all agents?" body="Retinue asks every active conversation to cancel its turn, and a cancelled turn may not be resumable. Scheduled runs and queued tasks are paused too, until you choose Resume." confirmLabel="Pause all" cancelLabel="Keep working" tone="warning" onConfirm={() => void pauseAllAgents()} onCancel={() => setPauseAllPrompt(false)} />}
      {leaveAsk && draft && baseline && <ConfirmDialog title="Discard unsaved changes?" body={`Unsaved changes: ${summarizeChanges(changedFields(draft, baseline), 8)}.`} confirmLabel="Discard" cancelLabel="Keep editing" onConfirm={() => { setLeaveAsk(null); leaveAsk() }} onCancel={() => setLeaveAsk(null)} />}
      {archiveTarget && <ConfirmDialog title={`Archive ${archiveTarget.name}?`} body={experiments.undo ? "It leaves the sidebar and companion. Its conversations stay saved. You can undo this for eight seconds." : "It leaves the sidebar and companion. Its conversations stay saved. Restore it from Archived employees in your profile menu."} confirmLabel={`Archive ${noun}`} cancelLabel="Keep it" tone="warning" icon={<BlobCanvas decorative color={agentColorHex(archiveTarget.color)} size={34} mood="sleeping" look={agentLook(archiveTarget)} label={`${archiveTarget.name} preview`} />} onConfirm={() => void confirmArchive()} onCancel={() => setArchiveTarget(null)} />}
      {sessionDeleteTarget && <ConfirmDialog title="Delete this conversation?" body="This removes it and its messages from Retinue. The coding agent's own history is not touched." confirmLabel="Delete" cancelLabel="Cancel" holdToConfirm successTitle="Conversation deleted" successBody={experiments.undo ? "Deletion is scheduled. Use Undo within eight seconds to keep the conversation." : "This conversation and its messages were removed from Retinue."} onConfirm={async () => { if (experiments.undo) await deleteConversation(sessionDeleteTarget); else await rpc('session.delete', { sessionId: sessionDeleteTarget.id }) }} onComplete={() => { setSessionDeleteTarget(null); focusSidebarBlob() }} onCancel={() => { const id = sessionDeleteTarget.id; setSessionDeleteTarget(null); focusSidebarSession(id) }} />}
      {textPrompt && <TextPromptDialog {...textPrompt} onCancel={() => setTextPrompt(null)} onSubmit={async (value) => { try { await textPrompt.onSubmit(value); setTextPrompt(null) } catch (reason) { setError(messageOf(reason)) } }} />}
      {projectDelete && <ConfirmDialog title={`Delete ${projectDelete.name}?`} body="The project is removed from Retinue, with any approvals saved only for it. Its conversations stay, under No project. The folder on disk is not touched." confirmLabel="Delete project" cancelLabel="Keep it" tone="danger" onConfirm={() => { const project = projectDelete; setProjectDelete(null); const memberIds = agents.filter((agent) => agent.projectId === project.id).map((agent) => agent.id); if (experiments.undo) void removeProject(project, memberIds); else void projectAction('project.delete', { projectId: project.id }) }} onCancel={() => setProjectDelete(null)} />}
      {pendingBlobImport && <ImportBlobDialog blob={pendingBlobImport} runtimes={runtimes} onCancel={() => { setPendingBlobImport(null); restoreCreateFocus() }} onCreate={(runtimeId) => createImportedBlob(pendingBlobImport, runtimeId)} />}
    </div>
    </ProjectsContext.Provider></PhotoOwnersContext.Provider></RuntimesContext.Provider>
    </ModelVisibilityContext.Provider>
  )
}

function ImportBlobDialog({ blob, runtimes, onCancel, onCreate }: { blob: SharedBlob; runtimes: Runtime[]; onCancel: () => void; onCreate: (runtimeId: string) => void }) {
  const noun = useEntityNoun()
  const Noun = useEntityNoun({ capital: true })
  const { ref, close } = useDialogAccessibility(onCancel)
  const suggested = runtimes.find((runtime) => runtime.provider === blob.providerId)?.id ?? runtimes[0]?.id ?? ''
  const [runtimeId, setRuntimeId] = useState(suggested)
  const instructionLength = blob.instructions.trim().length
  const facts = [
    { label: 'Shape', value: SHAPE_LABELS[blob.look.shape] },
    { label: 'Model', value: blob.model ?? 'Agent default' },
    blob.thinking ? { label: 'Effort', value: labelize(blob.thinking) } : null,
    blob.speed ? { label: 'Speed', value: labelize(blob.speed) } : null,
    { label: 'Approvals', value: blob.defaultApprovalMode === 'auto' ? 'Auto-approve' : 'Ask first' },
    { label: 'Instructions', value: instructionLength ? `${instructionLength.toLocaleString()} characters` : 'None' },
  ].filter((fact): fact is { label: string; value: string } => !!fact)
  const pick = (index: number) => { const next = runtimes[(index + runtimes.length) % runtimes.length]; if (next) { setRuntimeId(next.id); document.getElementById(`import-runtime-${next.id}`)?.focus() } }
  const entered = useDialogEntered()
  return <div className={`sheet-backdrop blob-dialog-backdrop${entered ? ' is-entered' : ''}`}><section ref={ref} className="blob-dialog import-dialog" role="dialog" aria-modal="true" aria-labelledby="import-blob-title" tabIndex={-1} style={{ ['--import-accent' as string]: blob.colour }}>
    <header className="import-hero">
      <span className="import-hero-stage"><BlobCanvas color={blob.colour} size={92} mood="idle" look={blob.look} label={`${blob.name} preview`} /></span>
      <span className="import-hero-copy">
        <span className="import-kicker">{Noun} file</span>
        <h2 id="import-blob-title">Import {blob.name}</h2>
        <p>{blob.description.trim() || 'No description in this file.'}</p>
      </span>
    </header>
    <dl className="import-facts">{facts.map((fact) => <div key={fact.label}><dt>{fact.label}</dt><dd>{fact.value}</dd></div>)}</dl>
    {runtimes.length === 0
      ? <p className="import-empty" role="alert">No coding agents are available. Scan again before importing.</p>
      : <div className="import-runtimes" role="radiogroup" aria-label={`Attach imported ${noun} to coding agent`}>
        <span className="import-section-label">Runs on</span>
        {runtimes.map((runtime, index) => {
          const selected = runtime.id === runtimeId
          const matching = runtime.provider === blob.providerId
          return <button key={runtime.id} id={`import-runtime-${runtime.id}`} type="button" role="radio" aria-checked={selected} tabIndex={selected ? 0 : -1} className={`import-runtime${selected ? ' selected' : ''}`} onClick={() => setRuntimeId(runtime.id)} onKeyDown={(event) => {
            if (event.key === 'ArrowDown' || event.key === 'ArrowRight') { event.preventDefault(); pick(index + 1) }
            if (event.key === 'ArrowUp' || event.key === 'ArrowLeft') { event.preventDefault(); pick(index - 1) }
          }}>
            <ProviderLogo provider={runtime.provider} size={18} />
            <span className="import-runtime-copy"><strong>{providerBrand(runtime.provider).name}</strong><small>{[runtime.version, labelize(runtime.status, '')].filter(Boolean).join(' · ') || 'Installed on this device'}</small></span>
            {matching && <span className="import-match">Matches the file</span>}
            <span className="import-radio" aria-hidden="true" />
          </button>
        })}
      </div>}
    <p className="import-note">Continue opens a draft you can edit. Nothing is created until you choose Create {noun}.</p>
    <div className="blob-dialog-actions"><button type="button" className="secondary-button" data-dialog-initial-focus onClick={close}>Cancel</button><button type="button" className="primary-button" disabled={!runtimeId} onClick={() => onCreate(runtimeId)}>Continue</button></div>
  </section></div>
}

/** "Project / Conversation" beside the bot's name in the chat header. */
/** An @mention of an employee; Professional mode shows the provider's logo and name instead of the cartoon and the employee's name. */
function MentionChip({ agent }: { agent: Agent }) {
  const who = usePeerIdentity(agent, agent.name)
  return <span className="mention" style={{ ['--mention' as string]: agentColorHex(agent.color) }} title={`@${who.name}`}>
    {who.professional ? who.logo(16) : <BlobCanvas decorative color={agentColorHex(agent.color)} size={18} mood="idle" look={agentLook(agent)} label={agent.name} />}{who.name}
  </span>
}

/** An employee named with @ in the draft, as a face and a name (Professional mode shows the provider instead). */
function ComposerAgentTag({ agent }: { agent: Agent }) {
  const who = usePeerIdentity(agent, agent.name)
  return <span className="composer-tag composer-tag-agent" style={{ ['--mention' as string]: agentColorHex(agent.color) }} title={`@${who.name}`}>
    <MiniBlob agent={agent} name={who.name} size={16} /><span className="composer-tag-name">{who.name}</span>
  </span>
}

/** The employees and projects a draft names with @ and #, shown as chips while typing.
 *  Display only: it reads the draft and never changes the text, the pickers or keystrokes. */
function ComposerTags({ text, agents, projects }: { text: string; agents: readonly Agent[]; projects: readonly Project[] }) {
  type Segment = { text: string; agent?: Agent; project?: Project }
  const chips = splitMentions(text, agents).flatMap((part): Segment[] => part.agent ? [part] : splitProjectTags(part.text, projects)).filter((segment) => segment.agent || segment.project)
  if (!chips.length) return null
  return <div className="composer-tags" role="group" aria-label="People and projects named in this draft">
    {chips.map((segment, index) => segment.agent
      ? <ComposerAgentTag key={index} agent={segment.agent} />
      : <span key={index} className="composer-tag composer-tag-project" title={`#${segment.project!.name}`}><ProjectIcon project={segment.project} size={13} /><span className="composer-tag-name">{segment.project!.name}</span></span>)}
  </div>
}

function ConversationCrumb({ project, title }: { project: string | null; title: string }) {
  const text = project ? `${project} / ${title}` : title
  return <span className="conversation-crumb" title={text}>{project && <><span className="conversation-crumb-project">{project}</span><span className="conversation-crumb-sep" aria-hidden="true">/</span></>}<span className="conversation-crumb-title">{title}</span></span>
}

function EmptyConversation({ connected, hasRuntime, hasAgent, runtimeReady, runtimeStatus, accent, mood, agentName, look, needsCeo = false, onHireCeo, hiring = null, onNewSession, onCreate, onRefresh }: { connected: boolean; hasRuntime: boolean; hasAgent: boolean; runtimeReady: boolean; runtimeStatus?: string; accent: string; mood: BlobMood; agentName: string; look: BlobLook | null; needsCeo?: boolean; onHireCeo?: () => void; hiring?: ReactNode; onNewSession: (anchor?: HTMLElement | null) => void; onCreate: () => void; onRefresh: () => void }) {
  const noun = useEntityNoun()
  const canvas = hasAgent ? <BlobCanvas color={accent} size={128} mood={connected ? mood : 'offline'} effectOverscanTop={135} look={look} label={agentName} /> : <BlobCanvas color="#e6e9ee" size={128} mood={connected ? 'idle' : 'offline'} effectOverscanTop={135} label="Frost" />
  const needsRuntimeRecovery = hasAgent && !runtimeReady
  // Nothing to work with yet: the same place offers the coding agents, instead of a scan that found nothing.
  const [installing, setInstalling] = useState<string | null>(null)
  const installFirst = connected && !hasAgent && !hasRuntime
  // With no CEO yet, the first hire is the CEO (owner, 16 November 2026): the button opens its form in the sidebar.
  // Professional mode never asks to hire (owner, 28 November 2026): its default agents start chats.
  const hireCeo = connected && !hasAgent && hasRuntime && needsCeo && !!onHireCeo && currentWorkMode() !== 'professional'
  const heading = !connected ? 'Connect to your local runtime' : needsRuntimeRecovery ? 'Coding agent needs attention' : hasAgent ? `Start a conversation with ${agentName}` : hireCeo ? 'Hire your CEO' : hasRuntime ? `Create your first ${noun}` : 'Install a coding agent'
  const description = !connected ? 'Reconnect to load the latest state.' : needsRuntimeRecovery ? runtimeStatus === 'error' ? 'Update or repair this CLI in Settings → Coding agents, then scan again.' : 'This coding agent is offline. Open Settings → Coding agents and scan again before starting a conversation.' : hasAgent ? 'Your coding agent starts when you send the first message.' : hireCeo ? `Your CEO plans the work with you and hires the rest of your team.` : hasRuntime ? `An ${noun} is a teammate on one of your coding agents.` : 'Employees work through a coding agent on this computer. None was found, so choose one to install.'
  const label = !connected ? 'Try again' : needsRuntimeRecovery ? 'Scan again' : hasAgent ? 'New conversation' : hireCeo ? 'Hire your CEO' : hasRuntime ? `Create your first ${noun}` : 'Scan again'
  return <div className="empty-conversation"><PixelClouds className="empty-clouds" /><div className="empty-art">{canvas}</div><h1>{heading}</h1><p className="empty-description">{description}</p>{hiring ?? (installFirst ? <><div className="empty-install">{FIRST_CODING_AGENTS.map((provider, index) => <Button key={provider} size="l" tone={index === 0 ? 'primary' : 'neutral'} aria-label={`Install ${providerBrand(provider).name}`} icon={<ProviderLogo provider={provider} size={15} />} onClick={() => setInstalling(provider)}>{providerBrand(provider).name}</Button>)}</div><Button tone="quiet" size="s" onClick={onRefresh}>Scan again</Button></> : <button className="primary-button" onClick={(event) => { if (!connected || needsRuntimeRecovery || !hasAgent && !hasRuntime) onRefresh(); else if (hasAgent) onNewSession(event.currentTarget); else if (hireCeo) onHireCeo!(); else onCreate() }} disabled={!connected && !hasRuntime}>{connected && !needsRuntimeRecovery ? <Plus size={15} /> : <RefreshCw size={15} />}{label}</button>)}{installing && <Suspense fallback={null}><AgentInstallDialog provider={installing} found={false} onClose={() => setInstalling(null)} onChanged={onRefresh} /></Suspense>}</div>
}

/** Your own message, with @mentions of team blobs shown as their avatar and name in their colour. */
/** Files named in one message, and the largest one that is copied when dropped (the shell's own limit). */
const MAX_LOCAL_FILES = 10
const MAX_DROPPED_FILE_BYTES = 10 * 1024 * 1024

function UserMessageText({ text, agents, references, onOpenReference }: { text: string; agents: readonly Agent[]; references?: Array<{ id: string; title: string }> | null; onOpenReference?: (sessionId: string) => void }) {
  const split = splitFileReferences(text)
  if (split.files.length) return <>{split.body && <UserMessageText text={split.body} agents={agents} references={references} onOpenReference={onOpenReference} />}{split.files.map((file) => <FileReferenceChip key={file.path} file={file} />)}</>
  const projects = useContext(ProjectsContext)
  type Segment = { text: string; agent?: Agent; reference?: { id: string; title: string }; project?: Project }
  const segments: Segment[] = splitReferences(text, references).flatMap((part): Segment[] => part.reference ? [part] : splitMentions(part.text, agents)).flatMap((part): Segment[] => part.agent || part.reference ? [part] : splitProjectTags(part.text, projects))
  if (!segments.some((segment) => segment.agent || segment.reference || segment.project)) return <SafeMessageText text={text} />
  return <p dir="auto" className="message-mentions">{segments.map((segment, index) => segment.reference
    ? <button key={index} type="button" className="conversation-ref" title="Open this side conversation" onClick={() => onOpenReference?.(segment.reference!.id)}><Hash size={12} aria-hidden="true" />{segment.reference.title}</button>
    : segment.agent
    ? <MentionChip key={index} agent={segment.agent} />
    : segment.project
    ? <span key={index} className="mention project-mention" title={`#${segment.project.name}`}><ProjectIcon project={segment.project} size={14} />{segment.project.name}</span>
    : <span key={index}><SafeMarkdownInline text={segment.text} onOpenLink={(url) => void openSafeLink(url)} /></span>)}</p>
}

function MessageItem({ note, live = false, id, message, accent, agentName, avatar, showAvatar, mood, agents = [], onOpenReference, sourceSessionId, sourceMessages = [], onJumpToMessage, onContextMenu, onToggleReaction, onTroubleshoot }: { /** What the owner should know about this message, under its bubble. */ note?: ReactNode; /** The reply being written now: its text is shown at a steady pace. */ live?: boolean; id: string; message: Record<string, unknown>; accent: string; agentName: string; avatar?: ReactNode; showAvatar: boolean; mood: BlobMood; agents?: readonly Agent[]; onOpenReference?: (sessionId: string) => void; sourceSessionId: string; sourceMessages?: Array<Record<string, unknown>>; onJumpToMessage: (sessionId: string, messageId: string) => void; onContextMenu?: (event: ReactMouseEvent<HTMLElement>) => void; onToggleReaction?: (emoji: string) => void; onTroubleshoot?: (turnId: string | null) => void }) {
  const isUser = isUserMessage(message)
  const via = isUser ? outsideSender(message) : null
  const role = String(message.role ?? message.kind ?? 'assistant').toLowerCase()
  const text = typeof message.text === 'string' ? message.text : typeof message.content === 'string' ? message.content : typeof message.delta === 'string' ? message.delta : ''
  const shownText = useSteadyText(text, live)
  const toolName = typeof message.toolName === 'string' ? message.toolName : typeof message.tool === 'string' ? message.tool : undefined
  const eventType = typeof message.eventType === 'string' ? message.eventType : ''
  const isTool = Boolean(toolName) || eventType.startsWith('tool.') || eventType.startsWith('command.')
  const isError = message.status === 'error' || role === 'error' || eventType === 'turn.error'
  const meta = message.meta && typeof message.meta === 'object' ? message.meta as Record<string, unknown> : {}
  const rawReply = meta.replyTo && typeof meta.replyTo === 'object' ? meta.replyTo as Record<string, unknown> : null
  const replyTarget = rawReply && typeof rawReply.messageId === 'string' && typeof rawReply.sourceSessionId === 'string' && typeof rawReply.author === 'string' && typeof rawReply.excerpt === 'string'
    ? { messageId: rawReply.messageId, sourceSessionId: rawReply.sourceSessionId, author: rawReply.author, excerpt: rawReply.excerpt }
    : null
  const replyAvailable = !!replyTarget && replyTarget.sourceSessionId === sourceSessionId && sourceMessages.some((candidate) => candidate.id === replyTarget.messageId)
  const time = typeof message.createdAt === 'string' ? new Date(message.createdAt) : null
  const stamp = time && !Number.isNaN(time.valueOf()) ? <time>{time.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</time> : null
  return <article id={id} tabIndex={-1} className={`message-row ${isUser ? 'user' : 'agent'} ${showAvatar ? 'group-start' : ''}`} aria-label={isUser ? (via ? `Sent by ${via}` : 'You') : agentName} data-message-id={typeof message.id === 'string' ? message.id : undefined} data-state={message.status === 'streaming' || live ? 'writing' : isError ? 'failed' : 'done'} data-annotate-id={!isUser && role === 'assistant' && typeof message.id === 'string' ? message.id : undefined} data-mood={isError ? 'error' : mood} data-accent={accent || undefined} onContextMenu={onContextMenu}>
    {!isUser && avatar && <span className="message-avatar" aria-hidden="true">{showAvatar ? avatar : null}</span>}
    <div className="message-content">
      {!isUser && avatar && showAvatar && <div className="message-author-line"><strong>{agentName}</strong>{stamp}</div>}
      {replyTarget && <ReplyContextStrip target={replyTarget} compact available={replyAvailable} onJump={onJumpToMessage} />}
      {isUser && via && <div className="message-via"><Cable size={11} aria-hidden="true" />via {via}</div>}
      {isUser && <MessageAnnotations meta={message.meta} />}
      {isUser && <MessageAttachments attachments={message.attachments} sessionId={sourceSessionId} messageId={typeof message.id === 'string' ? message.id : undefined} />}
      <div className="message-bubble-wrap">{isTool ? <div className={`activity-card ${isError ? 'error' : ''}`}><div className="activity-heading"><Terminal size={14} /><strong>{labelize(toolName ?? eventType.replace('.', ' '))}</strong><span>{isError ? 'Failed' : formatUnknownSafe(String(message.status ?? ''), 'Activity')}</span></div><p>{text || (typeof message.command === 'string' ? message.command : typeof message.summary === 'string' ? message.summary : 'Details are unavailable for this event.')}</p>{typeof message.path === 'string' && <code className="path-tail" title={message.path}><bdi dir="ltr">{message.path}</bdi></code>}</div> : text || !(isUser && Array.isArray(message.attachments) && message.attachments.length) ? <div className={`message-bubble ${isError ? 'message-error' : ''}`}>{isError && onTroubleshoot && <button type="button" className="troubleshoot-button" title="Open a conversation with the CEO about this error" onClick={() => onTroubleshoot(typeof message.turnId === 'string' ? message.turnId : null)}><Stethoscope size={13} aria-hidden="true" />Ask the CEO to troubleshoot</button>}{isUser && text ? isLongMessage(text) ? <FoldedText><UserMessageText text={text} agents={agents} references={Array.isArray(message.references) ? message.references as Array<{ id: string; title: string }> : null} onOpenReference={onOpenReference} /></FoldedText> : <UserMessageText text={text} agents={agents} references={Array.isArray(message.references) ? message.references as Array<{ id: string; title: string }> : null} onOpenReference={onOpenReference} /> : <SafeMessageText text={shownText || 'Message content unavailable.'} />}</div> : null}
      <MessageReactionBadges reactions={message.reactions} onRemove={onToggleReaction} /></div>
      {note && <div className="message-pending-note unread" role="status">{note}</div>}
      {stamp && <div className="message-time">{stamp}</div>}
    </div>
  </article>
}

type PendingSend = {
  id: string
  sessionId: string
  text: string
  attachments: number
  at: number
  /** `sending` until the daemon answers; `failed` keeps the reason and offers Try again. */
  status: 'sending' | 'failed'
  error?: string
  /** The daemon could not confirm delivery, so the message may already be with the bot. */
  ambiguous?: boolean
  method: string
  params: Record<string, unknown>
  /** The staged images, kept so a failed row can retry or return to the composer. */
  files?: ComposerAttachment[]
  /** The draft box the text was sent from; it is held there until the daemon accepts the message. */
  originKey?: string | null
  /** Which hold in that box is this message's, so only its own answer can release it. */
  heldId?: string | null
}

function TextPromptDialog({ title, label, value, confirmLabel, onSubmit, onCancel }: { title: string; label: string; value: string; confirmLabel: string; onSubmit: (value: string) => void | Promise<void>; onCancel: () => void }) {
  const { ref, close } = useDialogAccessibility(onCancel)
  const [text, setText] = useState(value)
  const [saving, setSaving] = useState(false)
  const trimmed = text.trim()
  return <div className="sheet-backdrop blob-dialog-backdrop is-entered">
    <section ref={ref as React.RefObject<HTMLElement>} className="blob-dialog" role="dialog" aria-modal="true" aria-labelledby="text-prompt-title">
      <h2 id="text-prompt-title">{title}</h2>
      <form className="text-prompt-form" onSubmit={async (event) => { event.preventDefault(); if (!trimmed || saving) return; setSaving(true); try { await onSubmit(trimmed) } finally { setSaving(false) } }}>
        <label className="blob-field">{label}<input data-dialog-initial-focus value={text} maxLength={80} onChange={(event) => setText(event.target.value)} onFocus={(event) => event.currentTarget.select()} /></label>
        <div className="blob-dialog-actions">
          <button type="button" className="secondary-button" onClick={close}>Cancel</button>
          <button type="submit" className="primary-button" disabled={!trimmed || trimmed === value.trim() || saving}>{saving ? 'Saving…' : confirmLabel}</button>
        </div>
      </form>
    </section>
  </div>
}

/** Local clock time of a message, for the hover toolbar. */
function messageClock(value: unknown) {
  if (typeof value !== 'string') return undefined
  const time = new Date(value)
  return Number.isNaN(time.valueOf()) ? undefined : time.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
}

function storageFlag(key: string) {
  try { return localStorage.getItem(key) === '1' } catch { return false }
}

function readStoredAgentId() {
  if (previewMode) {
    const params = new URLSearchParams(location.search)
    // A scene has already stored the employee it belongs to (`setPreviewSelection` in the fixture bridge).
    if (params.get('preset') === 'message-links') return 'agent-codex'
    if (params.get('agent') && !params.has('scene')) return params.get('agent')
  }
  try { return localStorage.getItem('retinue.selectedAgentId') } catch { return null }
}

function writeStoredAgentId(id: string | null) {
  try {
    if (id) localStorage.setItem('retinue.selectedAgentId', id)
    else localStorage.removeItem('retinue.selectedAgentId')
  } catch { /* A blocked Storage API must not break in-memory selection. */ }
}

function isUserMessage(message: Record<string, unknown> | undefined) {
  return String(message?.role ?? message?.kind ?? 'assistant').toLowerCase() === 'user'
}

function isPreviousItemNonMessageOrUser(items: GroupedConversationItem[], index: number) {
  const previous = items[index - 1]
  // A notice (shown, or folded into a divider) breaks the run, so the reply after it names who is speaking.
  return previous?.kind !== 'message' || isUserMessage(previous.value) || previous.value?.role === 'notice'
}

function focusSidebarSession(sessionId: string) {
  window.setTimeout(() => {
    const row = [...document.querySelectorAll<HTMLElement>('[data-session-id]')].find((item) => item.dataset.sessionId === sessionId)
    ;(row ?? document.querySelector<HTMLElement>('.bot-row[aria-current="true"]'))?.focus()
  }, 0)
}

function focusSidebarBlob() {
  window.setTimeout(() => document.querySelector<HTMLElement>('.bot-row[aria-current="true"]')?.focus(), 0)
}

/** A fresh snapshot has no queues and no background work; keep what the daemon already told us about, and never lose the last quota readings to a snapshot that carries none. */
function carryQueues(next: Snapshot, previous: Snapshot | null | undefined): Snapshot {
  if (!previous) return next
  const quotas = next.quotas?.length ? next.quotas : previous.quotas?.length ? previous.quotas : next.quotas
  return {
    ...next,
    ...(previous.queues ? { queues: { ...previous.queues, ...next.queues } } : {}),
    ...(previous.background && !next.background ? { background: previous.background } : {}),
    ...(quotas && quotas !== next.quotas ? { quotas } : {}),
  }
}

/** Merge quota rows by provider and account, keeping the newer reading when both name the same one. */
function mergeQuotas(current: Record<string, unknown>[] | undefined, incoming: Record<string, unknown>[]): Record<string, unknown>[] {
  if (!incoming.length) return current?.length ? current : incoming
  const key = (row: Record<string, unknown>) => `${String(row.provider ?? '')}:${String(row.accountId ?? '')}`
  const stamp = (row: Record<string, unknown>) => {
    const raw = row.lastAttemptAt ?? row.fetchedAt
    return typeof raw === 'string' ? Date.parse(raw) || 0 : 0
  }
  const rows = new Map<string, Record<string, unknown>>()
  for (const row of current ?? []) rows.set(key(row), row)
  for (const row of incoming) {
    const existing = rows.get(key(row))
    if (!existing || stamp(row) >= stamp(existing)) rows.set(key(row), row)
  }
  return [...rows.values()]
}

/**
 * The one selection to make after a conversation disappears: the same blob's
 * next conversation, else the next visible blob's, else the first visible blob.
 * A blob with no conversation at all is still returned, with a null session.
 */
function nextSelectionAfterRemoval(sessions: readonly Session[], agents: readonly Agent[], ownerId: string | null): { agentId: string; sessionId: string | null } | null {
  const active = activeAgents(agents)
  if (!active.length) return null
  const owner = ownerId ? active.find((agent) => agent.id === ownerId) ?? null : null
  if (owner) {
    const same = mainSessionFor(sessions, owner.id)
    if (same) return { agentId: owner.id, sessionId: same.id }
  }
  const start = owner ? active.findIndex((agent) => agent.id === owner.id) : -1
  const ordered = start >= 0 ? [...active.slice(start + 1), ...active.slice(0, start + 1)] : active
  for (const agent of ordered) {
    if (owner && agent.id === owner.id) continue
    const session = mainSessionFor(sessions, agent.id)
    if (session) return { agentId: agent.id, sessionId: session.id }
  }
  const fallback = owner ?? ordered[0]
  return fallback ? { agentId: fallback.id, sessionId: null } : null
}

function preserveDeletedSessions(snapshot: Snapshot, deletedIds: string[]): Snapshot {
  const deletedSessionIds = [...new Set([...(snapshot.deletedSessionIds ?? []), ...deletedIds])]
  if (!deletedSessionIds.length) return snapshot
  const deleted = new Set(deletedSessionIds)
  return { ...snapshot, deletedSessionIds, sessions: (snapshot.sessions ?? []).filter((session) => !deleted.has(session.id)) }
}

function mergeHydratedSession(snapshot: Snapshot, id: string, fullSession: Session): Snapshot {
  if (snapshot.deletedSessionIds?.includes(id)) return snapshot
  const sessions = snapshot.sessions ?? []
  if (fullSession.archived) return { ...snapshot, sessions: sessions.filter((session) => session.id !== id) }
  const existing = sessions.find((session) => session.id === id)
  if (!existing) return snapshot
  // History already loaded above the page: what is left to load is what the window knew, not what the page says.
  const holdsMore = holdsMoreThan(existing, fullSession)
  const merged = {
    ...fullSession,
    ...existing,
    messages: mergeSessionMessages(existing.messages, fullSession.messages, 'newest') ?? existing.messages,
    turns: mergeSessionRows(existing.turns, fullSession.turns, 'newest', 'createdAt') ?? existing.turns,
    tools: mergeSessionRows(existing.tools, fullSession.tools, 'newest', 'startedAt') ?? existing.tools,
    files: mergeSessionRows(existing.files, fullSession.files, 'newest', 'createdAt') ?? existing.files,
    // A bounded page says how much older history is left; a read of the whole
    // transcript (or a live turn) clears it. A row without messages leaves it alone.
    messagesTruncated: holdsMore ? existing.messagesTruncated : fullSession.messagesTruncated === true ? true : Array.isArray(fullSession.messages) ? undefined : existing.messagesTruncated,
    messagesCursor: holdsMore ? existing.messagesCursor : fullSession.messagesTruncated === true ? fullSession.messagesCursor : Array.isArray(fullSession.messages) ? undefined : existing.messagesCursor,
    modelLock: fullSession.modelLock === undefined ? existing.modelLock : fullSession.modelLock,
    contextUsed: fullSession.contextUsed === undefined ? existing.contextUsed : fullSession.contextUsed,
    contextSize: fullSession.contextSize === undefined ? existing.contextSize : fullSession.contextSize,
    contextModel: fullSession.contextModel === undefined ? existing.contextModel : fullSession.contextModel,
    contextEstimated: fullSession.contextEstimated === undefined ? existing.contextEstimated : fullSession.contextEstimated,
    contextCategories: fullSession.contextUsed === undefined ? existing.contextCategories : fullSession.contextCategories,
    // A full load replaces a lazy snapshot's partial copy.
    partial: fullSession.partial === true ? existing.partial : undefined,
  }
  return { ...snapshot, sessions: [...sessions.filter((session) => session.id !== id), merged] }
}

function ActivityItem({ ways, item, onDiff, runtime, onSignedIn, onRetry, onTroubleshoot, sessionId, ceoConversation }: { ways?: FailureWays; item: ConversationItem; onDiff?: (path: string, content: string) => void; runtime?: Runtime | null; onSignedIn?: () => void; onRetry?: () => void; onTroubleshoot?: (choice: { runtimeId?: string; fallback?: boolean }) => void; sessionId?: string | null; ceoConversation?: boolean }) {
  const activity = item.activity ?? {}
  const [previewing, setPreviewing] = useState(false)
  const previewPath = item.activityKind === 'file' && typeof activity.path === 'string' && isPreviewablePath(activity.path) ? activity.path : null
  const file = item.activityKind === 'file'
  const failed = ['error', 'failed', 'rejected'].includes(String(activity.state ?? activity.status ?? '').toLowerCase()) || item.activityKind === 'turn'
  const friendly = item.activityKind === 'turn' ? turnStopCopy(activity) : null
  const title = friendly ? friendly.title : file ? labelize(activity.operation, 'File change') : formatUnknownSafe(activity.title, formatUnknownSafe(activity.kind, 'Agent activity'))
  const detail = file ? String(activity.path ?? 'Changed file') : String(activity.command ?? activity.summary ?? activity.detail ?? activity.output ?? '')
  const timeValue = activity.completedAt ?? activity.startedAt ?? activity.createdAt
  const time = typeof timeValue === 'string' ? new Date(timeValue) : null
  // Owner, 29 December 2026: a failed turn is one line with icon buttons at its end, not a card.
  if (item.activityKind === 'turn' && friendly) {
    return <FailureLine id={item.id} activity={activity} friendly={friendly} time={time} runtime={runtime} sessionId={sessionId} turnId={typeof activity.id === 'string' ? activity.id : null} onSignedIn={onSignedIn} onRetry={onRetry} onTroubleshoot={onTroubleshoot} providerLabel={runtime?.displayName ?? runtime?.provider ?? null} ceoConversation={ceoConversation} ways={ways} />
  }
  return <article className={`activity-card timeline-activity ${failed ? 'error' : ''}`}>
    <div className="activity-heading">{file ? <FileText size={15} /> : <Terminal size={15} />}<strong>{title}</strong><span>{labelize(activity.state ?? activity.status, file ? 'Reported' : 'Activity')}</span>{time && !Number.isNaN(time.valueOf()) && <time>{time.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}</time>}</div>
    {detail && <p>{detail}</p>}
    {typeof activity.exitCode === 'number' && <small>Exit code {activity.exitCode}</small>}
    {previewPath && <button type="button" className="ghost-button small activity-diff-button" aria-expanded={previewing} onClick={() => setPreviewing((value) => !value)}>{previewing ? 'Hide preview' : 'Preview file'}</button>}
    {previewing && previewPath && <MediaPreview path={previewPath} />}
    {typeof activity.diff === 'string' && <button type="button" className="ghost-button small activity-diff-button" onClick={() => onDiff?.(String(activity.path ?? activity.filePath ?? activity.title ?? 'Reported change'), activity.diff as string)}>View reported diff</button>}
    {typeof activity.output === 'string' && activity.output !== detail && <details className="activity-detail"><summary>Output</summary><pre>{activity.output}</pre></details>}
  </article>
}

function SafeMessageText({ text }: { text: string }) {
  return <SafeMarkdown text={text} onOpenLink={(url) => void openSafeLink(url)} />
}

function DiffViewer({ path, content, onClose }: { path: string; content: string; onClose: () => void }) {
  const { ref: dialogRef, close } = useDialogAccessibility(onClose)
  const parsed = parseUnifiedDiff(content)
  const [mode, setMode] = useDiffMode()
  return <div className="sheet-backdrop diff-backdrop" onMouseDown={(event) => { if (event.target === event.currentTarget) close() }}><section ref={dialogRef} className="diff-sheet" role="dialog" aria-modal="true" aria-labelledby="diff-title"><header><div className="diff-file-heading"><p className="eyebrow">FILE CHANGE</p><h2 id="diff-title">{fileNameForPath(path)}</h2><small className="path-tail" title={path}><bdi dir="ltr">{path}</bdi></small></div><span className="diff-counts"><em>+{parsed.additions}</em><i>−{parsed.deletions}</i></span>{!parsed.empty && !parsed.binary && <DiffModeSwitch mode={mode} onChange={setMode} />}<button className="icon-button" data-dialog-initial-focus aria-label="Close diff" onClick={close}><X size={17} /></button></header>
    <div className="diff-content" role="region" aria-label={`Diff for ${path}`} tabIndex={0}><DiffBody content={content} mode={mode} path={path} /></div>
  </section></div>
}

function fileNameForPath(path: string) { return path.split('\\').pop()?.split('/').pop() ?? path }

/** The user-facing sentence for a message the daemon refused, never a raw code. */
const AMBIGUOUS_SEND_COPY = 'Retinue could not confirm the employee received this. It may already have reached it, so check the conversation before sending it again.'
/** How long a burst of `replay.gap` events waits before it becomes one reload. */
const GAP_RELOAD_DELAY_MS = 250

function refusalText(reason: unknown) {
  return friendlyErrorText(reason instanceof Error ? reason.message : typeof reason === 'string' ? reason : 'The local daemon request failed.')
}



