import { useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent, type KeyboardEvent as ReactKeyboardEvent } from 'react'
import { Brain, Check, ChevronDown, Flame, Gauge, LoaderCircle, RotateCw, Search, Signal, SignalHigh, SignalLow, SignalMedium, SignalZero, Zap, type LucideIcon } from 'lucide-react'
import type { Agent, ModelChangePlan, Session, SessionModelLock } from '../types'
import { rpc } from '../tauri'
import { modelCue, parseModelCatalog, type CatalogModel, type ModelCatalog, type ServiceTierOption } from '../executionContract'
import { ConfirmDialog } from './ConfirmDialog'
import { fetchCached, useCachedRpc } from './catalogCache'
import { LOCKED_CONTROL_TOOLTIP, moveMenuFocus, usePopoverDismiss } from './ComposerControls'
import { ProviderLogo, providerBrand } from './providerBrand'
import { positionFromPointer, type EffortMeterStyle } from './SessionEffortMeter'
import { EffortSparks, EffortTrack } from './EffortTrack'
import { createPortal } from 'react-dom'
import { Tip } from './Tip'
import { labelizeEffort, effortIconName, type EffortIconName } from './effortLabels'
import { concreteModelForSelection } from './modelPreferences'
import { modelsByGeneration } from './modelGenerations'
import { presentedModelName } from './modelPresentation'
import { EXECUTION_PICKER_EVENT } from './slashCommands'
import { isDraftSession } from './teamSelectors'
import { Skeleton } from './Skeleton'
import { HiddenModelsNotice } from './HiddenModelsNotice'
import { modelsNeedUpdateLine } from './ModelsNeedUpdateNotice'
import { isModelHidden, MODEL_SEARCH_THRESHOLD, modelsForPicker, modelVisibilityLabel, useModelVisibility } from './modelVisibility'
export { MODEL_SEARCH_THRESHOLD } from './modelVisibility'
export { labelizeEffort } from './effortLabels'

type Lock = SessionModelLock
type PendingModel = { sessionId: string; model: string | null; plan: ModelChangePlan | null }
type EffortDraft = { sessionId: string; model: string | null; value: string | null }

/** The label and greying reason while the conversation has no model yet. */
export const MODEL_FIRST_REASON = 'Available after you pick a model'
export const PICK_MODEL_LABEL = 'Pick a model'

/**
 * A model change starts a new provider session, which only costs the user
 * something when the conversation already has user turns or a provider context.
 * A first model choice, or a conversation nothing has been said in, is free, so
 * it is applied without a dialog.
 */
export function modelChangeNeedsWarning(session: Pick<Session, 'messages' | 'contextUsed' | 'contextModel'>, nextModel: string | null, currentModel: string | null): boolean {
  if (!nextModel || nextModel === currentModel) return false
  const messages = Array.isArray(session.messages) ? session.messages : []
  if (messages.some((message) => message.role === 'user')) return true
  if (typeof session.contextUsed === 'number' && session.contextUsed > 0) return true
  return typeof session.contextModel === 'string' && session.contextModel.length > 0
}

/** Whether a daemon failure is its own "confirm the model change" answer. */
export function confirmationRequired(reason: unknown): boolean {
  const text = typeof reason === 'string' ? reason
    : reason && typeof reason === 'object' ? String((reason as { code?: unknown }).code ?? (reason as { message?: unknown }).message ?? '')
      : ''
  return text === 'confirmation_required' || text.startsWith('confirmation_required:')
}

/** Why the model pill cannot be used while a turn runs, in words the owner can act on. */
export const MODEL_BUSY_REASON = 'The model can change once this turn ends. Your message and the queue are not affected.'

/**
 * Asks the daemon what a model change would do. It is the daemon's answer, not a guess: it knows
 * whether this provider carries the chat over to the new model. `null` means the daemon could not
 * say (an older daemon, or a failed call), and the caller falls back to the cautious local rule.
 */
export async function planModelChange(sessionId: string, model: string): Promise<ModelChangePlan | null> {
  try {
    const plan = await rpc<Partial<ModelChangePlan>>('session.model.plan', { sessionId, model })
    if (!plan || typeof plan !== 'object' || typeof plan.reason !== 'string' || !['kept', 'recap', 'none'].includes(String(plan.continuity))) return null
    return { modelChanged: plan.modelChanged !== false, busy: plan.busy === true, locked: plan.locked === true, contextAtRisk: plan.contextAtRisk === true, continuity: plan.continuity as ModelChangePlan['continuity'], reason: plan.reason }
  } catch { return null }
}

/** Whether the owner must agree first: the daemon's plan when there is one, else the cautious local rule. */
export function modelChangeNeedsConfirmation(plan: ModelChangePlan | null, session: Pick<Session, 'messages' | 'contextUsed' | 'contextModel'>, nextModel: string | null, currentModel: string | null): boolean {
  if (!nextModel || nextModel === currentModel) return false
  if (plan) return plan.continuity === 'recap' && plan.contextAtRisk
  return modelChangeNeedsWarning(session, nextModel, currentModel)
}

/** The text under the confirmation title: what the daemon said will happen, then what stays. */
export function modelChangeBody(plan: ModelChangePlan | null, brand: string): string {
  const what = plan?.reason || `${brand || 'The new model'} starts a new provider session without the working memory of this chat, so its replies can drift until it catches up.`
  return `${what} Your saved messages, drafts, attachments and project stay as they are.`
}

export function SessionExecutionControls({ session, agent, provider, locked = false, onSessionUpdated, onAgentUpdated, onError }: {
  session: Session
  agent: Agent
  provider?: string
  /** FIX39 item 13: a locked bot greys out every composer execution control. */
  locked?: boolean
  onSessionUpdated: (session: Session) => void
  onAgentUpdated?: (agent: Agent) => void
  onError: (reason: unknown) => void
}) {
  const { hidden } = useModelVisibility()
  const [pendingModel, setPendingModel] = useState<PendingModel | null>(null)
  const [effortDraft, setEffortDraft] = useState<EffortDraft | null>(null)
  const [savingSessionIds, setSavingSessionIds] = useState<Set<string>>(() => new Set())
  const savingRef = useRef(new Set<string>())
  const sessionGeneration = useRef(0)
  const currentSessionId = useRef(session.id)
  currentSessionId.current = session.id
  const mounted = useRef(false)
  const rawSessionLock = (session.modelLock && typeof session.modelLock === 'object' ? session.modelLock : {}) as Lock
  const model = rawSessionLock.model === undefined ? agent.model : rawSessionLock.model
  const thinking = rawSessionLock.thinking === undefined ? agent.thinking : rawSessionLock.thinking
  const serviceTier = rawSessionLock.serviceTier === undefined ? agent.serviceTier : rawSessionLock.serviceTier
  useEffect(() => { mounted.current = true; return () => { mounted.current = false } }, [])

  // FIX39 item 16: a bot's first conversation is a local draft with no daemon
  // row, so its composer writes the bot itself. A real conversation keeps
  // today's per-conversation call (which also updates the provider session).
  const draftTarget = isDraftSession(session)
  // The catalog comes from the shared cache: the runtime-wide list (warmed at
  // boot) shows at once, and this conversation's own list replaces it when it
  // arrives. A model or workflows change refreshes it in the background. A
  // draft id is never sent to the daemon.
  const modelsQuery = useCachedRpc('runtime.models', draftTarget ? { runtimeId: session.runtimeId } : { runtimeId: session.runtimeId, sessionId: session.id }, { fallback: { runtimeId: session.runtimeId }, revalidate: [model, rawSessionLock.enableWorkflows] })
  const catalog = useMemo<ModelCatalog | null>(() => modelsQuery.value === undefined ? null : parseModelCatalog(modelsQuery.value), [modelsQuery.value])
  const catalogUnavailable = (modelsQuery.value === undefined && !!modelsQuery.error) || (modelsQuery.value !== undefined && (!catalog || catalog.models.length === 0))

  // When the daemon says effort cannot be chosen (this model has no levels, or
  // the runtime does not allow it) the pill is shown greyed out with the reason
  // instead of failing on use. The answer is per model for OpenCode.
  const capsQuery = useCachedRpc<{ settings?: { thinking?: { supported?: boolean; enabled?: boolean; reason?: string } } }>('runtime.capabilities', draftTarget ? { runtimeId: session.runtimeId, ...(model ? { model } : {}) } : { runtimeId: session.runtimeId, sessionId: session.id, ...(model ? { model } : {}) }, { fallback: { runtimeId: session.runtimeId } })
  const thinkingGate = capsQuery.value?.settings?.thinking
  const thinkingLocked: 'unsupported' | 'gated' | 'no-levels' | null = !thinkingGate ? null
    : thinkingGate.supported === false ? (thinkingGate.reason === 'model_has_no_effort_levels' ? 'no-levels' : 'unsupported')
      : thinkingGate.enabled === false ? 'gated' : null

  useEffect(() => {
    sessionGeneration.current += 1
    setPendingModel(null)
    setEffortDraft(null)
  }, [session.id])

  const selectedModel = useMemo(() => catalog ? concreteModelForSelection(catalog.provider, catalog.models, model) : null, [catalog, model])
  const efforts = selectedModel?.supportedThinking ?? []
  const activeDraft = effortDraft?.sessionId === session.id && effortDraft.model === model ? effortDraft.value : undefined
  const saving = savingSessionIds.has(session.id)
  const sessionBusy = ['starting', 'working', 'cancelling', 'waiting_permission'].includes(String(session.state ?? '').toLowerCase())
  const controlsDisabled = saving || sessionBusy || locked

  const save = async (sessionId: string, nextModel: string | null, nextThinking: string | null, confirmModelChange = false): Promise<boolean> => {
    if (savingRef.current.has(sessionId)) return false
    savingRef.current.add(sessionId)
    const generation = sessionGeneration.current
    setSavingSessionIds((current) => new Set(current).add(sessionId))
    // FIX39 item 16: the composer always writes the bot, so the choice holds
    // for every later conversation.
    const writeBot = async () => {
      const bot = await rpc<{ agent?: Agent }>('agent.update', { agentId: agent.id, model: nextModel, thinking: nextThinking })
      if (bot.agent?.id) onAgentUpdated?.(bot.agent)
    }
    let askedToConfirm = false
    let botWriteFailed = false
    try {
      if (isDraftSession(session)) {
        await writeBot()
        return mounted.current && currentSessionId.current === sessionId && sessionGeneration.current === generation
      }
      // A model change is written to the conversation first: the daemon refuses
      // an unconfirmed change before it stores anything, so a cancel leaves both
      // the conversation and the bot untouched. Effort and speed write both at
      // once, below.
      const modelChanging = nextModel !== (model ?? null)
      let result: { session?: Session }
      if (modelChanging) {
        // `expectedModel` makes the daemon refuse a choice made against a model this view no longer shows.
        result = await rpc<{ session?: Session }>('session.model.update', { sessionId, model: nextModel, thinking: nextThinking, confirmModelChange, expectedModel: model ?? null })
        const applied = currentSessionId.current === sessionId && sessionGeneration.current === generation && result.session?.id === sessionId
        // The conversation has the new model by now, so show that first. Saving it as the bot's default for
        // new conversations is a second step, and its failure must not turn this success into an error.
        if (applied && mounted.current) onSessionUpdated(result.session!)
        try { await writeBot() } catch { if (applied && mounted.current) onError('The model changed for this conversation, but Retinue could not save it as the default for new ones.') }
        return applied
      } else {
        // Effort and speed write two rows: the conversation's own lock and the
        // bot's default for new conversations. Neither orders the other, so they
        // run together and the save takes one round trip instead of two. A model
        // change above stays conversation-first, so a cancelled one still leaves
        // both untouched.
        const [botWrite, sessionWrite] = await Promise.allSettled([
          writeBot(),
          rpc<{ session?: Session }>('session.model.update', { sessionId, model: nextModel, thinking: nextThinking, confirmModelChange }),
        ])
        if (sessionWrite.status === 'rejected') throw sessionWrite.reason
        result = sessionWrite.value
        if (botWrite.status === 'rejected') botWriteFailed = true
      }
      const current = currentSessionId.current === sessionId && sessionGeneration.current === generation && result.session?.id === sessionId
      if (current && mounted.current) onSessionUpdated(result.session!)
      // The conversation has the value; only the bot's default failed.
      if (botWriteFailed && mounted.current && currentSessionId.current === sessionId) onError('The setting changed for this conversation, but Retinue could not save it as the default for its new ones.')
      return current
    } catch (reason) {
      // The daemon saw context this view had not: ask before retrying with the
      // confirmation it requires, instead of reporting a failure.
      if (confirmationRequired(reason) && !confirmModelChange) {
        askedToConfirm = true
        setPendingModel({ sessionId, model: nextModel, plan: null })
        return false
      }
      if (mounted.current && currentSessionId.current === sessionId && sessionGeneration.current === generation) onError(reason)
      return false
    } finally {
      savingRef.current.delete(sessionId)
      if (mounted.current) setSavingSessionIds((current) => { const next = new Set(current); next.delete(sessionId); return next })
      if (!askedToConfirm) setPendingModel((current) => current?.sessionId === sessionId && currentSessionId.current === sessionId && sessionGeneration.current === generation ? null : current)
    }
  }

  const requestEffort = async (next: string | null) => {
    if (next === thinking) { setEffortDraft(null); return true }
    // Owner-visible from the moment of commit: the pill and the meter show the
    // chosen level while the save runs, instead of falling back to the old one
    // until the reply lands (2026-11-01). If the daemon refuses, it returns to
    // the saved value and `onError` has already said why. On success the
    // conversation's own update keeps the new value.
    setEffortDraft({ sessionId: session.id, model: model ?? null, value: next })
    let saved = false
    try {
      saved = await save(session.id, model ?? null, next, false)
    } finally {
      if (mounted.current) setEffortDraft((current) => current && current.sessionId === session.id && current.model === model ? null : current)
    }
    return saved
  }
  const providerStyle = resolveProviderStyle(catalog?.provider ?? '', selectedModel?.providerId, selectedModel?.id ?? model, selectedModel?.displayName)
  const pendingForSession = pendingModel?.sessionId === session.id ? pendingModel : null
  const catalogProvider = catalog?.provider || provider || ''
  const modelLabel = model ? presentedModelName(catalogProvider, selectedModel ?? { id: model, displayName: model }) : PICK_MODEL_LABEL
  const pickerLabel = model ? modelVisibilityLabel(modelLabel, selectedModel ?? { id: model }, catalogProvider, hidden) : modelLabel
  const fastTier = fastTierFor(selectedModel)
  const fastOn = !!fastTier && serviceTier === fastTier.id
  const retryCatalog = () => {
    const params = draftTarget ? { runtimeId: session.runtimeId } : { runtimeId: session.runtimeId, sessionId: session.id }
    void fetchCached('runtime.models', params, { force: true }).catch(() => undefined)
  }
  // Picking a model first asks the daemon what the change would do, so the owner is only asked to
  // agree to a context loss that really happens for this provider. The pill shows its busy spinner meanwhile.
  const chooseModel = async (next: string) => {
    if (next === model) return
    setEffortDraft(null)
    const sessionId = session.id
    if (draftTarget) { void save(sessionId, next, null, false); return }
    if (savingRef.current.has(sessionId)) return
    savingRef.current.add(sessionId)
    setSavingSessionIds((current) => new Set(current).add(sessionId))
    let plan: ModelChangePlan | null = null
    try { plan = await planModelChange(sessionId, next) } finally {
      savingRef.current.delete(sessionId)
      if (mounted.current) setSavingSessionIds((current) => { const copy = new Set(current); copy.delete(sessionId); return copy })
    }
    if (!mounted.current || currentSessionId.current !== sessionId) return
    if (plan?.locked) { onError(LOCKED_CONTROL_TOOLTIP); return }
    if (plan?.busy) { onError(MODEL_BUSY_REASON); return }
    if (modelChangeNeedsConfirmation(plan, session, next, model ?? null)) setPendingModel({ sessionId, model: next, plan })
    else void save(sessionId, next, null, false)
  }
  const setFast = async (enabled: boolean) => {
    if (!fastTier || savingRef.current.has(session.id)) return
    const sessionId = session.id
    savingRef.current.add(sessionId)
    setSavingSessionIds((current) => new Set(current).add(sessionId))
    try {
      const bot = await rpc<{ agent?: Agent }>('agent.update', { agentId: agent.id, serviceTier: enabled ? fastTier.id : null })
      if (bot.agent?.id) onAgentUpdated?.(bot.agent)
      if (!isDraftSession(session)) {
        const result = await rpc<{ session?: Session }>('session.model.update', { sessionId, serviceTier: enabled ? fastTier.id : null })
        if (mounted.current && currentSessionId.current === sessionId && result.session?.id === sessionId) onSessionUpdated(result.session)
      }
    } catch (reason) { if (mounted.current && currentSessionId.current === sessionId) onError(reason) } finally {
      savingRef.current.delete(sessionId)
      if (mounted.current) setSavingSessionIds((current) => { const next = new Set(current); next.delete(sessionId); return next })
    }
  }

  return <div className="session-execution-controls" aria-label="Conversation model controls">
    {catalog && catalog.models.length > 0
      ? <ModelMenu runtimeId={session.runtimeId} provider={catalogProvider} models={catalog.models} needsUpdate={catalog.needsUpdate} model={model ?? null} label={pickerLabel} fastTier={fastTier} fastOn={fastOn} locked={locked} disabled={sessionBusy || locked} busyReason={sessionBusy && !locked ? MODEL_BUSY_REASON : null} botName={agent.name} effortLabel={model && thinking ? labelizeEffort(thinking, catalog.provider) : null} saving={saving} onSelect={(next) => void chooseModel(next)} onFast={(enabled) => void setFast(enabled)} />
      : catalogUnavailable
        ? <span className="model-pill-unavailable"><button type="button" className="composer-pill model-pill unavailable" aria-label={`Conversation model, ${pickerLabel}; the model list is unavailable`} title="The runtime has not reported its models yet, so the model cannot be changed from here." disabled><span>{pickerLabel}</span></button><button type="button" className="composer-icon-button model-retry" aria-label="Try loading the model list again" title="Try loading the model list again" onClick={retryCatalog}><RotateCw size={13} aria-hidden="true" /></button></span>
        : <span className="model-pill-loading" role="status" aria-busy="true" aria-label="Loading models"><Skeleton variant="pill" /><span className="sr-only">Loading models…</span></span>}
    <EffortControl
      provider={catalog?.provider ?? ''}
      key={`${session.id}:${model ?? 'unselected'}:${pendingForSession?.model ?? 'no-pending-model'}`}
      providerStyle={providerStyle}
      modelName={modelLabel}
      efforts={efforts}
      defaultThinking={selectedModel?.defaultThinking ?? null}
      unavailableReason={catalogUnavailable ? 'Runtime model capabilities are unavailable. Retinue cannot verify or change effort levels without a validated catalog.' : selectedModel ? null : catalog ? 'The selected model is not in the validated runtime catalog. Retinue cannot verify selectable effort levels.' : 'Runtime model capabilities are still unavailable.'}
      lockedReason={!model ? MODEL_FIRST_REASON : thinkingLocked === 'no-levels' ? `${selectedModel?.displayName ?? 'This model'} has no effort levels, so it always runs at its own default.` : thinkingLocked ? `${providerBrand(catalog?.provider ?? "").name || "This runtime"} doesn't let Retinue pick an effort level yet, so it uses the model's own default.` : null}
      locked={locked}
      workflowEnabled={rawSessionLock.enableWorkflows === true}
      value={thinking}
      draftValue={activeDraft}
      disabled={controlsDisabled}
      onPreview={(value) => setEffortDraft({ sessionId:session.id, model:model ?? null, value })}
      onCancel={() => setEffortDraft(null)}
      onCommit={requestEffort}
    />
    {pendingForSession && !draftTarget && <ConfirmDialog title="Switch model and start fresh?" body={modelChangeBody(pendingForSession.plan, providerBrand(catalog?.provider ?? '').name)} confirmLabel="Switch model" cancelLabel="Keep current model" confirmDisabled={controlsDisabled} onConfirm={() => { void save(session.id, pendingForSession.model, pendingForSession.model === model ? thinking ?? null : null, true) }} onCancel={() => setPendingModel(null)} />}
  </div>
}

function EffortControl({ provider, providerStyle, modelName, efforts, defaultThinking, unavailableReason, lockedReason, locked = false, workflowEnabled, value, draftValue, disabled, onPreview, onCancel, onCommit }: {
  provider: string
  providerStyle: EffortMeterStyle
  modelName: string
  efforts: string[]
  defaultThinking: string | null
  unavailableReason: string | null
  /** Set when the runtime cannot change effort at all: the pill is greyed out with this tooltip. */
  lockedReason?: string | null
  /** FIX39 item 13: the bot is locked, so the disabled pill explains why. */
  locked?: boolean
  workflowEnabled: boolean
  value: string | null | undefined
  draftValue: string | null | undefined
  disabled: boolean
  onPreview: (value: string | null) => void
  onCancel: () => void
  onCommit: (value: string | null) => boolean | Promise<boolean>
}) {
  const [open, setOpen] = useState(false)
  const [composerBox, setComposerBox] = useState<Element | null>(null)
  useEffect(() => { setComposerBox(rootRef.current?.closest('.composer-box') ?? null) }, [])
  const [position, setPosition] = useState(0)
  /** 'drag': the knob follows the pointer exactly. 'settle': it glides to the released stop. */
  const [mode, setMode] = useState<'rest' | 'drag' | 'settle'>('rest')
  const rootRef = useRef<HTMLDivElement>(null)
  const trackRef = useRef<HTMLDivElement>(null)
  const gesture = useRef<{ kind: 'pointer' | 'keyboard'; pointerId?: number; left?: number; width?: number } | null>(null)
  const positionRef = useRef(0)
  const startIndex = useRef(-1)
  const settleTimer = useRef<number | null>(null)
  const currentValueIndex = value == null ? -1 : efforts.indexOf(value)
  const draftIndex = draftValue === undefined ? undefined : draftValue === null ? -1 : efforts.indexOf(draftValue)
  const visibleIndex = draftIndex ?? currentValueIndex
  // With no saved effort the knob rests on the provider's default level.
  const defaultIndex = defaultThinking ? efforts.indexOf(defaultThinking) : -1
  const restIndex = currentValueIndex >= 0 ? currentValueIndex : Math.max(0, defaultIndex)
  const displayedPosition = mode === 'rest' ? (visibleIndex < 0 ? restIndex : visibleIndex) : position
  const stop = Math.max(0, Math.min(efforts.length - 1, Math.round(displayedPosition)))
  const unlistedValue = value && !efforts.includes(value) ? value : null
  const visibleLabel = visibleIndex >= 0 && efforts[visibleIndex] ? labelizeEffort(efforts[visibleIndex], provider) : unlistedValue ? `Saved: ${labelizeEffort(unlistedValue, provider)}` : defaultThinking ? `Model default · ${labelizeEffort(defaultThinking, provider)}` : 'Model default'
  const lastIsUltra = isUltraEffort(efforts[efforts.length - 1])
  const atTop = efforts.length > 1 && stop === efforts.length - 1 && (visibleIndex >= 0 || mode !== 'rest')

  const clearSettle = () => { if (settleTimer.current !== null) window.clearTimeout(settleTimer.current); settleTimer.current = null }
  useEffect(() => () => { clearSettle(); gesture.current = null }, [])
  useEffect(() => {
    if (gesture.current) return
    positionRef.current = restIndex
    setPosition(restIndex)
  }, [currentValueIndex, restIndex, efforts.length])

  const cancelGesture = () => {
    clearSettle()
    gesture.current = null
    positionRef.current = startIndex.current < 0 ? restIndex : startIndex.current
    setPosition(positionRef.current)
    setMode('rest')
    onCancel()
  }
  const close = (restoreFocus = false) => {
    if (gesture.current) cancelGesture()
    setOpen(false)
    if (restoreFocus) rootRef.current?.querySelector<HTMLButtonElement>('.session-effort-trigger')?.focus()
  }
  const closeRef = useRef(close)
  closeRef.current = close
  useEffect(() => {
    if (!open) return
    const onPointerDown = (event: globalThis.PointerEvent) => { if (!rootRef.current?.contains(event.target as Node)) closeRef.current() }
    const onKeyDown = (event: globalThis.KeyboardEvent) => { if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); closeRef.current(true) } }
    const onWindowBlur = () => closeRef.current()
    document.addEventListener('pointerdown', onPointerDown, true)
    document.addEventListener('keydown', onKeyDown, true)
    window.addEventListener('blur', onWindowBlur)
    return () => { document.removeEventListener('pointerdown', onPointerDown, true); document.removeEventListener('keydown', onKeyDown, true); window.removeEventListener('blur', onWindowBlur) }
  }, [open])
  // `/effort` in the composer asks the effort popover to open.
  useEffect(() => {
    const openFor = (event: Event) => {
      if ((event as CustomEvent).detail !== 'effort' || disabled || lockedReason) return
      clearSettle()
      setMode('rest')
      positionRef.current = restIndex
      setPosition(restIndex)
      setOpen(true)
    }
    window.addEventListener(EXECUTION_PICKER_EVENT, openFor)
    return () => window.removeEventListener(EXECUTION_PICKER_EVENT, openFor)
  }, [disabled, lockedReason, restIndex])

  const move = (next: number) => {
    const safe = Math.max(0, Math.min(Math.max(0, efforts.length - 1), next))
    positionRef.current = safe
    setPosition(safe)
    onPreview(efforts[Math.round(safe)] ?? null)
  }
  /** Saves the stop and lets the knob glide there; the save happens once, on release. */
  const commit = (index: number) => {
    const target = Math.max(0, Math.min(efforts.length - 1, index))
    positionRef.current = target
    setPosition(target)
    clearSettle()
    setMode('settle')
    settleTimer.current = window.setTimeout(() => { settleTimer.current = null; setMode('rest') }, 260)
    void onCommit(efforts[target] ?? null)
  }
  const pointerPosition = (clientX: number) => {
    const g = gesture.current
    if (!g || g.left === undefined || g.width === undefined) return positionRef.current
    return positionFromPointer(clientX, g.left, g.width, efforts.length, 'neutral')
  }
  const beginPointer = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (disabled || (event.button !== undefined && event.button !== 0)) return
    event.preventDefault()
    clearSettle()
    const bounds = event.currentTarget.getBoundingClientRect()
    gesture.current = { kind: 'pointer', pointerId: event.pointerId, left: bounds.left, width: bounds.width }
    startIndex.current = currentValueIndex
    try { event.currentTarget.setPointerCapture(event.pointerId) } catch { /* capture may be unavailable */ }
    event.currentTarget.focus({ preventScroll: true })
    setMode('drag')
    move(pointerPosition(event.clientX))
  }
  const movePointer = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (gesture.current?.kind !== 'pointer' || gesture.current.pointerId !== event.pointerId) return
    move(pointerPosition(event.clientX))
  }
  const finishPointer = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (gesture.current?.kind !== 'pointer' || gesture.current.pointerId !== event.pointerId) return
    // A release reported outside the window can carry no coordinates; keep the last real position.
    if (event.clientX !== 0 || event.clientY !== 0) move(pointerPosition(event.clientX))
    gesture.current = null
    try { event.currentTarget.releasePointerCapture(event.pointerId) } catch { /* already released */ }
    commit(Math.round(positionRef.current))
  }
  const abandonPointer = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (gesture.current?.kind === 'pointer' && gesture.current.pointerId === event.pointerId) cancelGesture()
  }
  const keys = ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'PageUp', 'PageDown']
  const handleKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (disabled || !keys.includes(event.key)) return
    event.preventDefault()
    if (gesture.current?.kind !== 'keyboard') {
      clearSettle()
      gesture.current = { kind: 'keyboard' }
      startIndex.current = currentValueIndex
      positionRef.current = restIndex
      setMode('drag')
    }
    const current = Math.round(positionRef.current)
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? efforts.length - 1 : current + (['ArrowRight', 'ArrowUp', 'PageUp'].includes(event.key) ? 1 : -1)
    move(next)
  }
  const handleKeyUp = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (gesture.current?.kind !== 'keyboard' || !keys.includes(event.key)) return
    event.preventDefault()
    gesture.current = null
    commit(Math.round(positionRef.current))
  }
  const choose = (next: string | null) => { clearSettle(); setMode('rest'); onPreview(next); void onCommit(next); setOpen(false) }
  const toggle = () => {
    if (disabled || lockedReason) return
    if (open) close()
    else { clearSettle(); setMode('rest'); setPosition(restIndex); positionRef.current = restIndex; setOpen(true) }
  }

  // The pill wears the drafted level as soon as it is chosen, so a commit reads
  // as done before the daemon answers (2026-11-01). Without a draft this is the
  // saved value, exactly as before.
  const triggerLabel = lockedReason === MODEL_FIRST_REASON ? 'Effort'
    : visibleIndex >= 0 && efforts[visibleIndex] ? labelizeEffort(efforts[visibleIndex], provider)
      : unlistedValue ? labelizeEffort(unlistedValue, provider) : defaultThinking ? labelizeEffort(defaultThinking, provider) : 'Model default'
  const savedTop = efforts.length > 1 && value === efforts[efforts.length - 1]
  const trigger = <button type="button" className={`composer-pill session-effort-trigger ${savedTop ? 'highest' : ''} ${isTopTierEffort(value) ? 'max-tier' : ''} ${lockedReason ? 'locked' : ''}`} aria-haspopup="dialog" aria-expanded={open} aria-label={lockedReason ? `Effort: ${triggerLabel}. ${lockedReason}` : `Effort: ${triggerLabel}`} aria-disabled={lockedReason ? true : undefined} title={locked && !lockedReason ? LOCKED_CONTROL_TOOLTIP : undefined} disabled={disabled && !lockedReason} onClick={toggle}>
    {/* Owner, 28 October 2026: the thinking level wears one static brain; the menu still shows each level's bars. */}
    {savedTop && <EffortSparks on className="pill-sparks" />}
    <Brain size={14} aria-hidden="true" className="effort-icon" />
    <span>{triggerLabel}</span>
    <ChevronDown size={12} aria-hidden="true" className="composer-pill-chevron" />
  </button>
  // Owner, 14 November 2026: one effort control for every coding agent; at the highest level
  // sparks rise in the panel and behind the composer.
  const maxNow = efforts.length > 1 && (open ? atTop : savedTop)
  return <div ref={rootRef} className={`session-effort-control composer-popover-anchor unified${maxNow ? ' max' : ''}`}>
    {composerBox && createPortal(<EffortSparks on={maxNow} className="composer-sparks" />, composerBox)}
    {lockedReason ? <Tip text={lockedReason}>{trigger}</Tip> : trigger}
    {open && <div className={`session-effort-popover unified${lastIsUltra ? ' has-ultra' : ''}${atTop ? ' max' : ''}`} role="dialog" aria-label={`Effort for ${modelName}`}>
      <EffortSparks on={atTop} className="popover-sparks" />
      <div className="session-effort-popover-heading">
        <span className="session-effort-title">Effort</span>
        <span className={`session-effort-value ${isTopTierEffort(visibleIndex >= 0 ? efforts[visibleIndex] : null) ? 'ultra' : ''}`} aria-live="polite"><span key={visibleLabel} className="session-effort-value-in">{visibleLabel}</span></span>
      </div>
      {efforts.length > 0 ? <>
        <div className="session-effort-meter-frame">
          <div className="session-effort-caption"><span>Faster</span><span>Smarter</span></div>
          <EffortTrack trackRef={trackRef} count={efforts.length} position={displayedPosition} top={atTop} dragging={mode === 'drag'} valueText={mode === 'rest' && visibleIndex < 0 ? visibleLabel : labelizeEffort(efforts[stop] ?? '', provider)} disabled={disabled} onPointerDown={beginPointer} onPointerMove={movePointer} onPointerUp={finishPointer} onPointerCancel={abandonPointer} onLostPointerCapture={abandonPointer} onKeyDown={handleKeyDown} onKeyUp={handleKeyUp} />
          <div className="session-effort-labels" role="group" aria-label="Effort levels">{efforts.map((effort, index) => <button type="button" key={`${effort}-${index}`} className={`${visibleIndex === index ? 'selected' : ''} ${isTopTierEffort(effort) ? 'ultra' : ''}`} aria-pressed={visibleIndex === index} disabled={disabled} onClick={() => choose(effort)}><EffortIcon value={effort} size={12} /><span>{labelizeEffort(effort, provider)}</span></button>)}</div>
        </div>
        {provider.toLowerCase() === 'claude' && !efforts.includes('ultracode') && <p className="session-effort-note">{workflowEnabled ? 'Claude Code did not report Ultracode for this model. The model needs catalog-reported Extra high support; managed policy may also keep it unavailable.' : 'Ultracode needs a model with catalog-reported Extra high and Claude dynamic workflows. Retinue did not enable workflows for this conversation; its setting applies to new conversations. Claude config or managed policy may still provide it. Max remains separate.'}</p>}
        {lastIsUltra && atTop && <p className="session-effort-note">{providerStyle === 'claude' ? 'Claude Code reported Ultracode for this model. It runs at Extra high with dynamic workflows enabled for this session. Standard Max remains separate.' : 'Ultra is a separate catalog effort, distinct from Max.'}</p>}
        {unlistedValue && <div className="session-effort-recovery" role="alert"><span>Saved {labelizeEffort(unlistedValue, provider)} is not supported by {modelName}.</span><button type="button" className="ghost-button small" disabled={disabled} onClick={() => choose(defaultThinking ?? null)}>{defaultThinking ? `Use model default · ${labelizeEffort(defaultThinking, provider)}` : 'Reset to model default'}</button></div>}
      </> : <div className="session-effort-unavailable"><strong>{unlistedValue ? `Saved selection: ${labelizeEffort(unlistedValue, provider)}` : 'Model default'}</strong><p>{unavailableReason ?? 'This model does not report selectable effort levels. Retinue cannot change effort for it.'}</p>{unlistedValue && <button type="button" className="ghost-button small" disabled={disabled} onClick={() => choose(defaultThinking ?? null)}>Reset to model default</button>}{defaultThinking && <p>Model default: {labelizeEffort(defaultThinking, provider)}.</p>}</div>}
    </div>}
  </div>
}

const EFFORT_ICONS: Record<EffortIconName, LucideIcon> = { 'signal-zero': SignalZero, 'signal-low': SignalLow, 'signal-medium': SignalMedium, 'signal-high': SignalHigh, signal: Signal, flame: Flame, gauge: Gauge }

/** The bars icon beside an effort level. */
export function EffortIcon({ value, size = 13 }: { value: string | null | undefined; size?: number }) {
  const Icon = EFFORT_ICONS[effortIconName(value)]
  return <Icon size={size} aria-hidden="true" className="effort-icon" />
}

function isUltraEffort(value: string | null | undefined) { return value === 'ultra' || value === 'ultracode' }
/** Max and the Ultra levels share one highlight, so Ultracode reads as the same tier as Max. */
function isTopTierEffort(value: string | null | undefined) { return value === 'max' || isUltraEffort(value) }

/** The catalog tier that means "fast": Claude reports `fast`, Codex names its priority tier Fast. */
export function fastTierFor(model: CatalogModel | null | undefined): ServiceTierOption | null {
  return model?.serviceTiers.find((tier) => /\bfast\b|priority/i.test(`${tier.id} ${tier.name}`)) ?? null
}

function ModelMenu({ runtimeId, provider, models, needsUpdate, model, label, fastTier, fastOn, locked = false, disabled, busyReason = null, botName = '', effortLabel = null, saving, onSelect, onFast }: {
  runtimeId: string
  provider: string
  models: CatalogModel[]
  needsUpdate: readonly string[]
  model: string | null
  label: string
  fastTier: ServiceTierOption | null
  fastOn: boolean
  /** FIX39 item 13: the bot is locked, so the disabled pill explains why. */
  locked?: boolean
  disabled: boolean
  /** Set while a turn runs: the pill stays focusable and says when the model can change. */
  busyReason?: string | null
  botName?: string
  /** The effort that applies with this model, shown in the pill's description. */
  effortLabel?: string | null
  saving: boolean
  onSelect: (model: string) => void
  onFast: (enabled: boolean) => void
}) {
  const [open, setOpen] = useState(false)
  const [query, setQuery] = useState('')
  const rootRef = useRef<HTMLDivElement>(null)
  const triggerRef = useRef<HTMLButtonElement>(null)
  const menuRef = useRef<HTMLDivElement>(null)
  const searchRef = useRef<HTMLInputElement>(null)
  const close = (restoreFocus: boolean) => { setOpen(false); setQuery(''); if (restoreFocus) requestAnimationFrame(() => triggerRef.current?.focus()) }
  usePopoverDismiss(open, rootRef, close)
  const brand = providerBrand(provider).name
  const { hidden } = useModelVisibility()
  const { choices, allHidden } = useMemo(() => modelsForPicker(models, provider, hidden, model), [models, provider, hidden, model])
  const missingSelected = model && !models.some((item) => item.id === model) ? model : null
  const hiddenMissing = missingSelected && isModelHidden({ id: missingSelected }, provider, hidden)
  const ordered = useMemo(() => modelsByGeneration(provider, choices), [provider, choices])
  // Long catalogs (OpenCode lists dozens) get a filter; short ones keep the plain list.
  const searchable = ordered.length > MODEL_SEARCH_THRESHOLD
  const visible = useMemo(() => filterModels(provider, ordered, query), [provider, ordered, query])
  useEffect(() => {
    if (!open) return
    requestAnimationFrame(() => {
      if (searchable) { searchRef.current?.focus(); return }
      const checked = menuRef.current?.querySelector<HTMLElement>('[role="menuitemradio"][aria-checked="true"]')
      ;(checked ?? menuRef.current?.querySelector<HTMLElement>('[role^="menuitem"]'))?.focus()
    })
  }, [open, searchable])
  useEffect(() => { if (disabled) setOpen(false) }, [disabled])
  // `/model` in the composer asks the model menu to open.
  useEffect(() => {
    const openFor = (event: Event) => { if ((event as CustomEvent).detail === 'model' && !disabled) setOpen(true) }
    window.addEventListener(EXECUTION_PICKER_EVENT, openFor)
    return () => window.removeEventListener(EXECUTION_PICKER_EVENT, openFor)
  }, [disabled])
  const choose = (next: string) => { close(true); onSelect(next) }
  // A running turn keeps the pill focusable (aria-disabled, not disabled) so it can say why it waits.
  const waiting = !!busyReason
  const description = locked ? LOCKED_CONTROL_TOOLTIP : busyReason ?? `${label}${effortLabel ? ` · ${effortLabel} effort` : ''}. Choose which model this conversation uses; it applies from your next message.`
  const trigger = <button ref={triggerRef} type="button" className={`composer-pill model-pill ${fastOn ? 'fast' : ''} ${waiting ? 'waiting' : ''}`} title={waiting ? undefined : description} aria-haspopup="menu" aria-expanded={open} aria-disabled={waiting ? true : undefined} aria-label={`Conversation model: ${label}${effortLabel ? `, ${effortLabel} effort` : ''}${fastOn ? ', fast mode on' : ''}${waiting ? `. ${busyReason}` : ''}`} disabled={(disabled && !waiting) || (saving && !open)} onClick={() => { if (!waiting) setOpen((value) => !value) }}>
    {saving ? <LoaderCircle size={13} className="spinning" aria-hidden="true" /> : fastOn ? <Zap size={13} aria-hidden="true" className="model-pill-fast" /> : null}
    <ProviderLogo provider={provider} size={16} />
    <i className="model-pill-divider" aria-hidden="true" />
    <span>{label}</span>
    <ChevronDown size={12} aria-hidden="true" className="composer-pill-chevron" />
  </button>
  return <div ref={rootRef} className="composer-popover-anchor">
    {waiting ? <Tip text={description}>{trigger}</Tip> : trigger}
    {open &&<div ref={menuRef} className="composer-menu model-menu align-right" role="menu" aria-label="Conversation model" onKeyDown={(event) => { if (moveMenuFocus(menuRef.current, event.key)) event.preventDefault() }}>
      {searchable
        ? <label className="composer-menu-search"><Search size={13} aria-hidden="true" /><input ref={searchRef} type="text" value={query} placeholder={`Search ${brand} models`} aria-label="Search models" spellCheck={false}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') { event.preventDefault(); const first = visible[0]; if (first && !saving) choose(first.id); return }
              if (event.key === 'ArrowDown') { event.preventDefault(); menuRef.current?.querySelector<HTMLElement>('[role^="menuitem"]')?.focus() }
            }} /></label>
        : <div className="composer-menu-heading">{brand} models</div>}
      <div className="composer-menu-scroll">
        {allHidden && <HiddenModelsNotice runtimeId={runtimeId} menu />}
        {hiddenMissing && <button type="button" role="menuitemradio" aria-checked="true" className="composer-menu-item" onClick={() => close(true)}>{label}<Check size={14} className="composer-menu-check" aria-hidden="true" /></button>}
        {missingSelected && !hiddenMissing && <p className="composer-menu-note" role="status">Saved model {model} is not currently offered. Choose an available model to continue.</p>}
        {!allHidden && visible.length === 0 && <p className="composer-menu-note" role="status">No models match “{query.trim()}”.</p>}
        {visible.map((item, index) => <div key={item.id} role="none">
          {item.group && item.group !== visible[index - 1]?.group && <div className="composer-menu-group" role="presentation">{item.group}</div>}
          <button type="button" role="menuitemradio" aria-checked={model === item.id} className="composer-menu-item" data-value={item.id} disabled={saving} onClick={() => choose(item.id)}>
            <span className="composer-menu-text"><strong>{modelVisibilityLabel(presentedModelName(provider, item), item, provider, hidden)}</strong><ModelCueLine model={item} /></span>
            {model === item.id && <Check size={14} className="composer-menu-check" aria-hidden="true" />}
          </button>
        </div>)}
      </div>
      {needsUpdate.length > 0 && <p className="composer-menu-note" role="status">{modelsNeedUpdateLine(provider, needsUpdate)} Update it in Settings, Coding agents.</p>}
      {botName && <p className="composer-menu-note model-menu-scope">For this conversation. New ones with {botName} start on the model you pick here.</p>}
      {fastTier && <>
        <div className="composer-menu-separator" role="separator" />
        <button type="button" role="menuitemcheckbox" aria-checked={fastOn} className="composer-menu-item toggle-row" disabled={saving} onClick={() => onFast(!fastOn)}>
          <span className="composer-menu-icon"><Zap size={15} aria-hidden="true" /></span>
          <span className="composer-menu-text"><strong>Fast mode</strong><small>Quicker replies; uses your plan faster</small></span>
          <span className={`toggle ${fastOn ? 'on' : ''}`} aria-hidden="true"><i /></span>
        </button>
      </>}
    </div>}
  </div>
}

/** Models whose name, id or group contains every word of the query, in catalog order. */
export function filterModels(provider: string, models: readonly CatalogModel[], query: string): CatalogModel[] {
  const words = query.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean)
  if (!words.length) return [...models]
  return models.filter((item) => {
    const haystack = `${presentedModelName(provider, item)} ${item.id} ${item.group ?? ''}`.toLocaleLowerCase()
    return words.every((word) => haystack.includes(word))
  })
}

/** A model row's price, or its unattended pause (wave 2). An unknown price shows nothing, never $0. */
function ModelCueLine({ model }: { model: CatalogModel }) {
  const cue = modelCue(model)
  if (cue.paused) return <small className="model-cue paused" title={model.health?.reason ?? undefined}>{cue.paused}</small>
  if (cue.price) return <small className="model-cue" title={model.price?.checkedAt ? `Published price, checked ${model.price.checkedAt}` : 'Published price'}>{cue.price}</small>
  return null
}

function resolveProviderStyle(runtimeProvider: string, modelProvider: string | null | undefined, modelId: string | null | undefined, displayName?: string): EffortMeterStyle {
  const modelFamily = `${modelProvider ?? ''} ${modelId ?? ''} ${displayName ?? ''}`.toLowerCase()
  if (/claude|anthropic/.test(modelFamily) || runtimeProvider.toLowerCase() === 'claude') return 'claude'
  if (/codex|openai|\bgpt\b/.test(modelFamily) || runtimeProvider.toLowerCase() === 'codex') return 'magnetic'
  return 'neutral'
}
