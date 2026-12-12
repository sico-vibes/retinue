import { useEffect, useRef, useState } from 'react'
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
import { modelsForPicker, modelVisibilityLabel, useModelVisibility } from './modelVisibility'
import { LookPicker } from './LookPicker'
import { LookPreview } from './LookPreview'
import { LookEditor } from './LookEditor'
import { Skeleton } from './Skeleton'
import { HelpTip } from './SettingsParts'
import { setThemeStyle } from '../blob/retinue'
import { draftLook } from '../blob/look'
import { agentColorHex, previewHex } from './agentColor'
import { createDraft, type AgentDraft } from './agentForm'
import { useEntityNoun } from './vocabulary'
import type { ThemeStyle } from './appearance'

const ONBOARDING_PROVIDERS = ['claude', 'codex', 'opencode', 'antigravity', 'grok'] as const satisfies readonly (typeof INSTALL_PROVIDERS)[number][]

/** Phase 4: a second machine starts from a template of the first. Sign-ins and secrets never travel in it. */
export function ImportTemplate({ onImported }: { onImported: () => void }) {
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
  return <div className="onboarding-template">
    {!preview && <p>Already use Retinue on another computer? <button type="button" className="link-btn" disabled={busy} onClick={() => void choose()}>{busy ? 'Reading…' : 'Bring your ' + nouns + ' from a template'}</button></p>}
    {preview && <>
      <p>This template holds {statsSentence(preview.counts, [noun, nouns])}. Schedules come in paused, and sign-ins and secrets aren't in it.</p>
      {preview.warnings.map((warning) => <p key={warning} className="onboarding-notice">{warning}</p>)}
      <div className="onboarding-actions split"><button type="button" className="ghost-button" disabled={busy} onClick={() => setPreview(null)}>Cancel</button><button type="button" className="primary-button" disabled={busy} onClick={() => void restore()}>{busy ? 'Bringing them in…' : 'Bring them in'}</button></div>
    </>}
    {problem && <p role="alert" className="onboarding-error">{problem}</p>}
  </div>
}

export function FirstRunOnboarding({ runtimes, scanning, error, onScan, onCreate, onFinish, onSaveName, initialStep }: {
  runtimes: Runtime[]; scanning: boolean; error: string | null; onScan: () => void; onCreate: (draft: AgentDraft) => Promise<Agent | null>; onFinish: () => void; onSaveName: (name: string) => void; initialStep?: 0 | 1 | 2
}) {
  // -1 is the look step; the three steps after it keep their old numbers.
  const [step, setStep] = useState<number>(initialStep ?? -1)
  const [pickedLook, setPickedLook] = useState<ThemeStyle | null>(null)
  const [name, setName] = useState('')
  const [installing, setInstalling] = useState<(typeof ONBOARDING_PROVIDERS)[number] | null>(null)
  const availableRuntimes = runtimes.filter((runtime) => !runtime.disabled)
  // The first bot is a full draft, so its look, colour, role and description are chosen here, not later.
  // Onboarding sets up the CEO: the one bot that runs the team.
  const [draft, setDraft] = useState<AgentDraft>(() => ({ ...createDraft(availableRuntimes, null), name: 'CEO', color: 'violet', approvalMode: 'auto' }))
  const [modelList, setModelList] = useState<{ runtimeId: string; models: CatalogModel[] } | null>(null)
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
  const finish = () => { onFinish(); }
  const continueName = (skip = false) => { onSaveName(skip ? '' : name.trim().slice(0, 40)); setStep(1) }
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
      setModelList({ runtimeId: selectedRuntime.id, models: catalog.models })
    }).catch(() => {
      if (!cancelled) setModelError('Could not verify available models. Scan again or choose another coding agent.')
    }).finally(() => { if (!cancelled) setModelLoading(false) })
    return () => { cancelled = true }
  }, [draft.runtimeId, selectedRuntime?.id, selectedRuntime?.provider, step])
  const ready = !!selectedRuntime && !!draft.name.trim() && !!draft.model && !modelLoading && !modelError
  const create = async () => {
    if (!ready || creating) return
    setCreating(true)
    const result = await onCreate({ ...draft, name: draft.name.trim(), role: draft.role.trim(), description: draft.description.trim() })
    setCreating(false)
    if (result) {
      setCelebrated(true)
      if (celebrationTimer.current !== null) window.clearTimeout(celebrationTimer.current)
      celebrationTimer.current = window.setTimeout(() => { celebrationTimer.current = null; finish() }, window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 650)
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
  return <main className="onboarding-screen" aria-labelledby="onboarding-title"><section className={`onboarding-content${step === 2 ? ' wide' : ''}`}>
    {step >= 0 && step < 2 && <div className="onboarding-character"><BlobCanvas color={colorHex} size={112} mood={step === 1 ? (scanning ? 'tool_activity' : 'thinking') : 'idle'} label="Retinue onboarding companion" /></div>}
    <div className="onboarding-progress" role="group" aria-label={'Step ' + (step + 2) + ' of 4'}>{[-1, 0, 1, 2].map((index) => <span key={index} className={index === step ? 'active' : index < step ? 'done' : ''} />)}</div>
    {step === -1 && <section className="onboarding-step look-step"><h1 id="onboarding-title" tabIndex={-1} ref={headingRef}>Choose your look</h1><p>Pick how Retinue looks and feels. You can switch any time in Settings.</p><LookPicker value={pickedLook} onChange={chooseLook} label="App look" /><LookPreview look={pickedLook} /><div className="onboarding-actions"><button className="primary-button" disabled={!pickedLook} onClick={() => setStep(0)}>Continue</button></div></section>}
    {step === 0 && <section className="onboarding-step"><h1 id="onboarding-title" tabIndex={-1} ref={headingRef}>What should we call you?</h1><p>This name stays on this device.</p><label className="onboarding-field">Your name<input ref={nameRef} className="text-input" value={name} maxLength={40} onChange={(event) => setName(event.target.value)} onKeyDown={(event) => { if (event.key === 'Enter' && name.trim()) continueName() }} /></label><div className="onboarding-actions"><button className="ghost-button" onClick={() => setStep(-1)}>Back</button><button className="ghost-button" onClick={() => continueName(true)}>Skip</button><button className="primary-button" disabled={!name.trim()} onClick={() => continueName()}>Continue</button></div></section>}
    {step === 1 && <section className="onboarding-step"><h1 id="onboarding-title" tabIndex={-1} ref={headingRef}>Coding agents</h1><p>Retinue checks which coding agents are installed on this device.</p><div className="onboarding-runtimes" aria-live="polite" aria-busy={scanning || undefined}>{scanning && runtimes.length === 0 ? <Skeleton variant="row" lines={5} /> : ONBOARDING_PROVIDERS.map((provider) => {
      const guide = provider === 'antigravity' ? null : PROVIDER_GUIDES[provider]
      const providerName = provider === 'grok' ? 'Grok Build' : providerBrand(provider).name
      const matches = runtimes.filter((runtime) => runtime.provider.toLowerCase() === provider)
      const found = matches.length > 0
      const disabled = found && matches.every((runtime) => runtime.disabled)
      const notSignedIn = !disabled && matches.some((runtime) => runtimeAuthSummary(runtime).state === 'unauthenticated')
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
          {found ? <span className={`onboarding-runtime-state ${notSignedIn ? 'warn' : 'ok'}`}>{disabled ? 'Off in Settings' : notSignedIn ? 'Sign-in needed' : <><Check size={12} aria-hidden="true" />Ready</>}</span> : <button type="button" className="secondary-button small onboarding-install" aria-label={`Install ${providerName}`} disabled={scanning} onClick={() => setInstalling(provider)}><Download size={14} aria-hidden="true" />Install…</button>}
        </div>
        {notSignedIn && <SignInHelp provider={provider} runtimeId={matches[0]?.id} onChecked={onScan} />}
        {notSignedIn && guide && <div className="onboarding-guide-block"><small>{guide.signInSummary}</small><div className="onboarding-command"><span>Sign in</span><code>{guide.signInCommand}</code>{copyButton(guide.signInCommand, 'Copy ' + providerName + ' sign-in command')}<a className="onboarding-doc-link" href={guide.signInDocsUrl}>Docs</a></div></div>}
      </article>
    })}</div>{copyNotice && <p role="status" className="onboarding-notice">{copyNotice}</p>}{friendlyScanError && <p role="alert">{friendlyScanError.title}{friendlyScanError.detail ? ' ' + friendlyScanError.detail : ''}</p>}<div className="onboarding-actions split"><button className="ghost-button" onClick={() => setStep(0)}>Back</button><button className="secondary-button" onClick={onScan} disabled={scanning}><Search size={14} />{scanning ? 'Scanning…' : 'Scan again'}</button>{availableRuntimes.length ? <button className="primary-button" onClick={() => setStep(2)}>Continue</button> : <button className="primary-button" onClick={finish}>Continue without an agent</button>}</div></section>}
    {step === 2 && <section className="onboarding-step onboarding-bot-step"><h1 id="onboarding-title" tabIndex={-1} ref={headingRef}>Meet your CEO</h1><p>It plans the work with you and asks before it creates anything. You can change all of this later.</p>
      <div className="onboarding-bot-layout">
        <div className="onboarding-bot-look">
          <LookEditor look={look} runtimeId={draft.runtimeId} color={draft.color} colorHex={colorHex} name={draft.name.trim() || 'CEO'} role="CEO" onLookChange={(next, color) => setDraft({ ...draft, look: next, color: color ?? draft.color })} onColorChange={(next) => setDraft({ ...draft, color: next })} />
        </div>
        <div className="onboarding-bot-fields">
          <label className="onboarding-field">Name<input className="text-input" value={draft.name} maxLength={40} onChange={(event) => setDraft({ ...draft, name: event.target.value })} onKeyDown={(event) => { if (event.key === 'Enter' && ready) { event.preventDefault(); void create() } }} /></label>
          <label className="onboarding-field">Coding agent<Select ariaLabel="Coding agent" variant="field" value={draft.runtimeId} onChange={(value) => setDraft({ ...draft, runtimeId: value, model: null })} options={availableRuntimes.map((runtime) => ({ value: runtime.id, label: providerBrand(runtime.provider).name, provider: runtime.provider }))} /></label>
          <label className="onboarding-field">Model{modelLoading
            ? <div className="onboarding-model-loading" role="status" aria-busy="true" aria-label="Loading models"><Skeleton variant="row" lines={1} /><span className="sr-only">Loading verified models…</span></div>
            : <Select ariaLabel="Model" variant="field" searchable={8} searchPlaceholder="Search models" placeholder="Choose a model" value={draft.model ?? ''} disabled={!!modelError || picker.choices.length === 0} onChange={(value) => setDraft({ ...draft, model: value || null })} options={picker.choices.map((model, index) => ({ value: model.id, label: modelVisibilityLabel(model.displayName, model, provider, hidden), ...(model.group && model.group !== picker.choices[index - 1]?.group ? { group: model.group } : {}) }))} />}</label>
          {picker.allHidden && selectedRuntime && <HiddenModelsNotice runtimeId={selectedRuntime.id} />}
          <p>Starts with Full access on this device. Team changes still need your approval; automations use safe actions only.</p>
          {modelError && <p role="alert" className="onboarding-error">{modelError}</p>}
        </div>
      </div>
      {error && <p role="alert" className="onboarding-error">{error}</p>}
      <ImportTemplate onImported={finish} />
      <div className="onboarding-actions split"><button className="ghost-button" disabled={creating} onClick={() => setStep(1)}>Back</button><button className="primary-button" onClick={() => void create()} disabled={creating || !ready}>{creating ? 'Setting up…' : celebrated ? 'Ready' : 'Create CEO'}</button></div>
    </section>}
  </section>{installing && <AgentInstallDialog provider={installing} found={false} onClose={() => setInstalling(null)} onChanged={onScan} />}</main>
}
