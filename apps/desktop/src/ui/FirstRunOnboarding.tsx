import { useEffect, useRef, useState, type ReactNode } from 'react'
import { platform as hostPlatform } from '../transport/platform'
import { thisDevice } from './platformCopy'
import { Check, Copy, Download, Search } from 'lucide-react'
import { BlobCanvas } from '../blob/BlobCanvas'
import type { Agent, Runtime } from '../types'
import { Select } from './Select'
import { PROVIDER_GUIDES } from './providerGuides'
import { ProviderLogo, providerBrand } from './providerBrand'
import { runtimeAuthSummary } from './launchChecks'
import { runtimeUsable } from './rosterSelectors'
import { AgentInstallDialog, INSTALL_PROVIDERS } from './AgentInstall'
import { SignInHelp } from './SignInHelp'
import { friendlyError, reasonText } from './errorCopy'
import { previewBackupImport, rpc, selectBackupImportPath } from '../tauri'
import { importResolutions, statsSentence, type BackupPreview } from './BackupPage'
import './machines.css'
import { parseModelCatalog, type CatalogModel } from '../executionContract'
import { preferredConcreteModel } from './modelPreferences'
import { HiddenModelsNotice } from './HiddenModelsNotice'
import { ModelsNeedUpdateNotice } from './ModelsNeedUpdateNotice'
import { modelsForPicker, modelVisibilityLabel, useModelVisibility } from './modelVisibility'
import { LookPicker } from './LookPicker'
import { LookEditor } from './LookEditor'
import { Skeleton } from './Skeleton'
import { HelpTip } from './SettingsParts'
import { PROFILE_PHOTOS } from '../blob/photos'
import { setThemeStyle } from '../blob/retinue'
import { draftLook } from '../blob/look'
import { agentColorHex, previewHex } from './agentColor'
import { createDraft, type AgentDraft } from './agentForm'
import { useEntityNoun } from './vocabulary'
import type { ThemeStyle } from './appearance'
import { Button } from './parts'
import './firstRun.css'
import { reducedMotion } from './reducedMotion'

const ONBOARDING_PROVIDERS = ['claude', 'codex', 'opencode', 'antigravity', 'grok'] as const satisfies readonly (typeof INSTALL_PROVIDERS)[number][]

/** Phase 4: a second machine starts from a template of the first. Sign-ins and secrets never travel in it. */
export function ImportTemplate({ onImported, onReview }: { onImported: () => void; /** The step's own buttons: while a template is being looked at, these take the place of the step's. `null` gives them back. */ onReview: (actions: ReactNode | null) => void }) {
  const noun = useEntityNoun()
  const nouns = useEntityNoun({ plural: true })
  const [preview, setPreview] = useState<BackupPreview | null>(null)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const choose = async () => {
    setProblem(null)
    const token = await selectBackupImportPath().catch((reason) => { setProblem(reasonText(reason, 'The file dialog could not open.')); return null })
    if (!token) return
    setBusy(true)
    try { setPreview(await previewBackupImport(token)) } catch (reason) { setProblem(reasonText(reason, 'That file could not be read as a Retinue template.')) } finally { setBusy(false) }
  }
  const restore = async () => {
    if (!preview) return
    setBusy(true); setProblem(null)
    try {
      await rpc('backup.import', { previewId: preview.previewId, resolutions: importResolutions({}, {}) })
      onImported()
    } catch (reason) { setProblem(reasonText(reason, 'The template could not be brought in.')); setBusy(false) }
  }
  const reviewing = !!preview
  useEffect(() => {
    onReview(reviewing ? <><Button size="l" tone="quiet" disabled={busy} onClick={() => setPreview(null)}>Cancel</Button><span className="first-run-gap" /><Button size="l" tone="primary" busy={busy} onClick={() => void restore()}>{busy ? 'Bringing them in…' : 'Bring them in'}</Button></> : null)
    // `restore` reads only the preview these depend on.
  }, [reviewing, busy])
  return <div className="onboarding-template">
    {!preview && <p>Already use Retinue on another computer? <button type="button" className="link-btn" disabled={busy} onClick={() => void choose()}>{busy ? 'Reading…' : 'Bring your ' + nouns + ' from a template'}</button></p>}
    {preview && <>
      <p>This template holds {statsSentence(preview.counts, [noun, nouns])}. Schedules come in paused, and sign-ins and secrets aren't in it.</p>
      {preview.warnings.map((warning) => <p key={warning} className="onboarding-notice">{warning}</p>)}
    </>}
    {problem && <p role="alert" className="onboarding-error">{problem}</p>}
  </div>
}

/** The order the steps come in (22 December 2026): something that works first, then a name and a look. */
const STEPS = [1, 2, 0, -1] as const
type Step = (typeof STEPS)[number]

/** Nothing on this computer says it cannot draw glass, so Haze, the look Retinue is made in, is the one shown first. */
function lookForSystem(): ThemeStyle {
  return window.matchMedia?.('(prefers-reduced-transparency: reduce)').matches ? 'stone' : 'haze'
}

const anyPhoto = () => PROFILE_PHOTOS[Math.floor(Math.random() * PROFILE_PHOTOS.length)]?.id

export function FirstRunOnboarding({ runtimes, scanning, error, onScan, onCreate, onFinish, onSaveName, initialStep }: {
  runtimes: Runtime[]; scanning: boolean; error: string | null; onScan: () => void; onCreate: (draft: AgentDraft) => Promise<Agent | null>; onFinish: () => void; onSaveName: (name: string) => void; initialStep?: 0 | 1 | 2
}) {
  // 1 coding agents, 2 the CEO, 0 the owner's name, -1 the look.
  const [step, setStep] = useState<Step>(initialStep ?? STEPS[0])
  /** Steps already shown: a step makes its entrance once. */
  const [shown, setShown] = useState<readonly Step[]>([])
  const go = (next: Step) => { setShown((list) => list.includes(step) ? list : [...list, step]); setStep(next) }
  const [pickedLook, setPickedLook] = useState<ThemeStyle>(lookForSystem)
  /** The CEO exists (made here or brought in by a template), so the way back never makes a second one. */
  const [hasCeo, setHasCeo] = useState(false)
  const [changingLook, setChangingLook] = useState(false)
  const [reviewActions, setReviewActions] = useState<ReactNode | null>(null)
  const [name, setName] = useState('')
  const [installing, setInstalling] = useState<(typeof ONBOARDING_PROVIDERS)[number] | null>(null)
  const availableRuntimes = runtimes.filter((runtime) => !runtime.disabled)
  // The first bot is a full draft, so its look, colour, role and description are chosen here, not later.
  // Onboarding sets up the CEO: the one bot that runs the team.
  const [draft, setDraft] = useState<AgentDraft>(() => { const fresh = createDraft(availableRuntimes, null), photo = anyPhoto(); return { ...fresh, look: photo ? { ...draftLook(fresh, null), photo } : fresh.look, name: 'CEO', color: 'violet', approvalMode: 'auto' } })
  const [modelList, setModelList] = useState<{ runtimeId: string; models: CatalogModel[]; needsUpdate: string[] } | null>(null)
  const [modelLoading, setModelLoading] = useState(false)
  const [modelError, setModelError] = useState<string | null>(null)
  const [creating, setCreating] = useState(false)
  const [celebrated, setCelebrated] = useState(false)
  const [copyNotice, setCopyNotice] = useState('')
  const nameRef = useRef<HTMLInputElement>(null)
  const headingRef = useRef<HTMLHeadingElement>(null)
  const celebrationTimer = useRef<number | null>(null)
  useEffect(() => { if (step === 0) nameRef.current?.focus(); else headingRef.current?.focus() }, [step])
  const chooseLook = (look: ThemeStyle) => {
    setPickedLook(look)
    setThemeStyle(look)
    void Promise.resolve().then(() => rpc('settings.set', { key: 'appearance.style', value: look })).catch(() => undefined)
  }
  useEffect(() => () => {
    if (celebrationTimer.current !== null) window.clearTimeout(celebrationTimer.current)
    celebrationTimer.current = null
  }, [step])
  const selectedRuntime = availableRuntimes.find((runtime) => runtime.id === draft.runtimeId)
  const runtimeId = selectedRuntime?.id ?? availableRuntimes.find(runtimeUsable)?.id ?? availableRuntimes[0]?.id ?? ''
  useEffect(() => {
    if (draft.runtimeId !== runtimeId) {
      setDraft((current) => ({ ...current, runtimeId, model: null }))
    }
  }, [draft.runtimeId, runtimeId])
  const continueName = (skip = false) => { onSaveName(skip ? '' : name.trim().slice(0, 40)); go(-1) }
  // The look on screen is the one that is saved, whether it was picked or left as it came.
  const finish = () => { if (step === -1) chooseLook(pickedLook); onFinish() }
  const afterCeo = () => { setHasCeo(true); setReviewActions(null); go(0) }
  const { hidden, ready: visibilityReady } = useModelVisibility()
  const provider = selectedRuntime?.provider ?? ''
  const models = modelList?.runtimeId === selectedRuntime?.id ? modelList?.models ?? [] : []
  const picker = modelsForPicker(models, provider, hidden, draft.model)
  const preferred = visibilityReady ? preferredConcreteModel(provider, picker.shown)?.id : undefined
  useEffect(() => {
    if (preferred) setDraft((current) => current.model ? current : { ...current, model: preferred })
  }, [preferred])
  useEffect(() => {
    if (step !== 2 || !selectedRuntime) { setModelList(null); setModelLoading(false); setModelError(null); return }
    let cancelled = false
    setModelLoading(true)
    setModelList(null)
    setDraft((current) => ({ ...current, model: null }))
    setModelError(null)
    rpc('runtime.models', { runtimeId: selectedRuntime.id }).then((raw) => {
      if (cancelled) return
      const catalog = parseModelCatalog(raw)
      if (!catalog || !catalog.validated || catalog.fallback) {
        setModelError('A verified model list is unavailable. Scan again or choose another coding agent.')
        return
      }
      setModelList({ runtimeId: selectedRuntime.id, models: catalog.models, needsUpdate: catalog.needsUpdate })
    }).catch(() => {
      if (!cancelled) setModelError('Could not verify available models. Scan again or choose another coding agent.')
    }).finally(() => { if (!cancelled) setModelLoading(false) })
    return () => { cancelled = true }
    // The version is here because an updated coding agent can offer newer models.
  }, [draft.runtimeId, selectedRuntime?.id, selectedRuntime?.provider, selectedRuntime?.version, step])
  const ready = !!selectedRuntime && !!draft.name.trim() && !!draft.model && !modelLoading && !modelError
  const create = async () => {
    if (!ready || creating || celebrated) return
    setCreating(true)
    const result = await onCreate({ ...draft, name: draft.name.trim(), role: draft.role.trim(), description: draft.description.trim() })
    setCreating(false)
    if (result) {
      setCelebrated(true)
      if (celebrationTimer.current !== null) window.clearTimeout(celebrationTimer.current)
      celebrationTimer.current = window.setTimeout(() => { celebrationTimer.current = null; afterCeo() }, reducedMotion() ? 0 : 650)
    }
  }
  const copy = async (value: string) => {
    if (!navigator.clipboard?.writeText) { setCopyNotice('Clipboard is unavailable.'); return }
    try { await navigator.clipboard.writeText(value); setCopyNotice('Command copied.') }
    catch { setCopyNotice('Could not copy the command.') }
  }
  const copyButton = (command: string, label: string) => <button type="button" className="icon-button tiny onboarding-copy" aria-label={label} title="Copy" onClick={() => void copy(command)}><Copy size={13} aria-hidden="true" /></button>
  const friendlyScanError = error ? friendlyError(error) : null
  const look = draftLook(draft, null)
  const colorHex = previewHex(draft.color, agentColorHex('violet'))
  const at = STEPS.indexOf(step)
  const looking = look.photo ? 'Change look' : 'Choose a look'
  const actions: Record<Step, ReactNode> = {
    1: <><span className="first-run-gap" /><Button size="l" tone="quiet" icon={<Search size={14} aria-hidden="true" />} onClick={onScan} disabled={scanning}>{scanning ? 'Scanning…' : 'Scan again'}</Button>
      {availableRuntimes.length ? <Button size="l" tone="primary" onClick={() => go(2)}>Continue</Button> : <Button size="l" tone="primary" onClick={() => go(0)}>Continue without an agent</Button>}</>,
    2: <><Button size="l" tone="quiet" disabled={creating || celebrated} onClick={() => go(1)}>Back</Button><span className="first-run-gap" /><Button size="l" tone="primary" onClick={() => void create()} disabled={!ready || celebrated} busy={creating}>{creating ? 'Setting up…' : celebrated ? 'Ready' : 'Create CEO'}</Button></>,
    0: <>{!hasCeo && <Button size="l" tone="quiet" onClick={() => go(1)}>Back</Button>}<span className="first-run-gap" /><Button size="l" tone="quiet" onClick={() => continueName(true)}>Skip</Button><Button size="l" tone="primary" disabled={!name.trim()} onClick={() => continueName()}>Continue</Button></>,
    [-1]: <><Button size="l" tone="quiet" onClick={() => go(0)}>Back</Button><span className="first-run-gap" /><Button size="l" tone="primary" onClick={finish}>Start using Retinue</Button></>,
  }
  return <main className="onboarding-screen" aria-labelledby="onboarding-title"><div className="first-run">
    <div className="first-run-scroll" key={step}><section className={`first-run-step${shown.includes(step) ? '' : ' entering'}`} data-step={step}>
    {step === 1 && <><header><h1 id="onboarding-title" tabIndex={-1} ref={headingRef}>Coding agents</h1><p>Your employees work through a coding agent on this device. One is enough to start.</p></header><div className="onboarding-runtimes" aria-live="polite" aria-busy={scanning || undefined}>{scanning && runtimes.length === 0 ? <Skeleton variant="row" lines={5} /> : ONBOARDING_PROVIDERS.map((provider) => {
      const guide = provider === 'antigravity' ? null : PROVIDER_GUIDES[provider]
      const providerName = provider === 'grok' ? 'Grok Build' : providerBrand(provider).name
      const matches = runtimes.filter((runtime) => runtime.provider.toLowerCase() === provider)
      const found = matches.length > 0
      const disabled = found && matches.every((runtime) => runtime.disabled)
      const notSignedIn = !disabled && matches.some((runtime) => runtimeAuthSummary(runtime).state === 'unauthenticated')
      // Ready is a promise: only an agent known to be signed in gets it.
      const signedIn = matches.some((runtime) => !runtime.disabled && runtimeAuthSummary(runtime).state === 'authenticated')
      const status = found ? matches.map((runtime) => [runtime.version ?? 'Version unavailable', runtimeAuthSummary(runtime).label].join(' · ')).join(', ') : `Not found on ${thisDevice(hostPlatform().os)}`
      return <article key={provider} className={`onboarding-runtime ${found ? 'found' : 'missing'}`} data-provider={provider}>
        <div className="onboarding-runtime-row">
          <ProviderLogo provider={provider} size={22} />
          <div className="onboarding-runtime-copy">
            <strong>{providerName}</strong>
            <small>{status}{found && guide && (guide.versionCheckCommand
              ? <HelpTip align="start" text={<>To check the version yourself, run <code>{guide.versionCheckCommand}</code>. <a className="onboarding-doc-link" href={guide.versionDocsUrl ?? guide.docsUrl}>Version docs</a></>} />
              : <HelpTip align="start" text={<span className="onboarding-version-note" role="note">Version check command not confirmed; see <a className="onboarding-doc-link" href={guide.docsUrl}>the official docs</a>.</span>} />)}</small>
          </div>
          {found ? <span className={`onboarding-runtime-state ${notSignedIn ? 'warn' : signedIn ? 'ok' : ''}`}>{disabled ? 'Off in Settings' : notSignedIn ? 'Sign-in needed' : signedIn ? <><Check size={12} aria-hidden="true" />Ready</> : 'Installed'}</span> : <button type="button" className="secondary-button small onboarding-install" aria-label={`Install ${providerName}`} disabled={scanning} onClick={() => setInstalling(provider)}><Download size={14} aria-hidden="true" />Install…</button>}
        </div>
        {notSignedIn && <SignInHelp provider={provider} runtimeId={matches[0]?.id} onChecked={onScan} />}
        {notSignedIn && guide && <div className="onboarding-guide-block"><small>{guide.signInSummary}</small><div className="onboarding-command"><span>Sign in</span><code>{guide.signInCommand}</code>{copyButton(guide.signInCommand, 'Copy ' + providerName + ' sign-in command')}<a className="onboarding-doc-link" href={guide.signInDocsUrl}>Docs</a></div></div>}
      </article>
    })}</div>{copyNotice && <p role="status" className="onboarding-notice">{copyNotice}</p>}{friendlyScanError && <p role="alert">{friendlyScanError.title}{friendlyScanError.detail ? ' ' + friendlyScanError.detail : ''}</p>}</>}
    {step === 2 && <><header><h1 id="onboarding-title" tabIndex={-1} ref={headingRef}>Meet your CEO</h1><p>It plans the work with you and asks before it creates anything. You can change all of this later.</p></header>
      <div className="first-run-ceo">
        <BlobCanvas color={colorHex} size={72} look={look} mood="idle" label={draft.name.trim() || 'CEO'} />
          <label className="onboarding-field">Name<input className="text-input" value={draft.name} maxLength={40} onChange={(event) => setDraft({ ...draft, name: event.target.value })} onKeyDown={(event) => { if (event.key === 'Enter' && ready) { event.preventDefault(); void create() } }} /></label>
        <Button size="l" aria-expanded={changingLook} onClick={() => setChangingLook(!changingLook)}>{changingLook ? 'Done' : looking}</Button>
      </div>
      {changingLook && <div className="onboarding-bot-look">
        <LookEditor look={look} runtimeId={draft.runtimeId} color={draft.color} colorHex={colorHex} name={draft.name.trim() || 'CEO'} role="CEO" onLookChange={(next, color) => setDraft({ ...draft, look: next, color: color ?? draft.color })} onColorChange={(next) => setDraft({ ...draft, color: next })} />
      </div>}
      <div className="first-run-fields">
        <label className="onboarding-field">Coding agent<Select ariaLabel="Coding agent" variant="field" value={draft.runtimeId} onChange={(value) => setDraft({ ...draft, runtimeId: value, model: null })} options={availableRuntimes.map((runtime) => ({ value: runtime.id, label: providerBrand(runtime.provider).name, provider: runtime.provider }))} /></label>
        <label className="onboarding-field">Model{modelLoading
            ? <div className="onboarding-model-loading" role="status" aria-busy="true" aria-label="Loading models"><Skeleton variant="row" lines={1} /><span className="sr-only">Loading verified models…</span></div>
            : <Select ariaLabel="Model" variant="field" searchable={8} searchPlaceholder="Search models" placeholder="Choose a model" value={draft.model ?? ''} disabled={!!modelError || picker.choices.length === 0} onChange={(value) => setDraft({ ...draft, model: value || null })} options={picker.choices.map((model, index) => ({ value: model.id, label: modelVisibilityLabel(model.displayName, model, provider, hidden), ...(model.group && model.group !== picker.choices[index - 1]?.group ? { group: model.group } : {}) }))} />}</label>
        {picker.allHidden && selectedRuntime && <HiddenModelsNotice runtimeId={selectedRuntime.id} />}
        {selectedRuntime && modelList?.runtimeId === selectedRuntime.id && <ModelsNeedUpdateNotice provider={provider} models={modelList.needsUpdate} onUpdated={onScan} />}
        {modelError && <p role="alert" className="onboarding-error">{modelError}</p>}
      </div>
      <p>Starts on Auto-approve: work goes ahead, and it asks you before deleting, touching secret files, leaving the project or publishing. Changes to your team always need your approval.</p>
      {error && <p role="alert" className="onboarding-error">{error}</p>}
      <ImportTemplate onImported={afterCeo} onReview={setReviewActions} />
    </>}
    {step === 0 && <><div className="first-run-character"><BlobCanvas color={colorHex} size={96} mood="idle" label="Retinue onboarding companion" /></div><header><h1 id="onboarding-title" tabIndex={-1} ref={headingRef}>What should we call you?</h1><p>This name stays on this device.</p></header><label className="onboarding-field">Your name<input ref={nameRef} className="text-input" value={name} maxLength={40} onChange={(event) => setName(event.target.value)} onKeyDown={(event) => { if (event.key === 'Enter' && name.trim()) continueName() }} /></label></>}
    {step === -1 && <><header><h1 id="onboarding-title" tabIndex={-1} ref={headingRef}>Choose your look</h1><p>Pick how Retinue looks and feels. You can switch any time in Settings.</p></header><LookPicker value={pickedLook} onChange={chooseLook} label="App look" /></>}
    </section></div>
    <footer className="first-run-bar"><div className="first-run-actions" role="group" aria-label="This step">{(step === 2 && reviewActions) || actions[step]}</div>
      <div className="first-run-progress" role="group" aria-label={`Step ${at + 1} of ${STEPS.length}`}>{STEPS.map((item, index) => <span key={item} className={index === at ? 'active' : index < at ? 'done' : ''} />)}</div></footer>
  </div>{installing && <AgentInstallDialog provider={installing} found={false} onClose={() => setInstalling(null)} onChanged={onScan} />}</main>
}
