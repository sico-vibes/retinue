// Settings > Coding agents > an open row: who that agent is signed in as, extra accounts in their
// own config folders, and models a catalog doesn't list (a page of its own until 22 December 2026). Retinue reads a name from the agent's
// own command, never a token, and the owner signs in with the agent's own command, which the
// daemon runs with the account's folder and no window (owner, 4 December 2026).
import { useCallback, useEffect, useState } from 'react'
import { PrivateEmail } from './PrivateEmail'
import { Check, Copy, LogIn, MoreHorizontal, Pencil, Plus, RefreshCw, Trash2, X } from 'lucide-react'
import type { Runtime } from '../types'
import { inDesktop, rpc, runtimeTerminal } from '../tauri'
import { ConfirmDialog } from './ConfirmDialog'
import { providerBrand } from './providerBrand'
import { SettingsRow } from './SettingsParts'
import { CardMenu } from './CardMenu'
import { Button, LoadError } from './parts'
import { needsSignIn } from './SignInHelp'
import { useEntityNoun } from './vocabulary'
import './accounts.css'
import { reasonText } from './errorCopy'
import { ProviderSignIn, inAppSignInProvider } from './ProviderSignIn'


export type RuntimeAccount = { label: string | null; plan: string | null; source: string | null }
export type Account = { id: string; provider: string; name: string; signedIn: boolean; label: string | null; plan: string | null; bots: number }
export type CustomModel = { id: string; provider: string; modelId: string; label: string; efforts: string[] }

/** One line for who's signed in. An unknown name stays unknown. */
export function accountLine(account: Pick<RuntimeAccount, 'label' | 'plan'> | null | undefined, signedIn = true): string {
  if (!signedIn) return 'Not signed in'
  const parts = [account?.label || 'Signed in', account?.plan].filter(Boolean)
  return parts.join(' · ')
}

function AccountLine({ account, signedIn = true }: { account: Pick<RuntimeAccount, 'label' | 'plan'> | null | undefined; signedIn?: boolean }) {
  if (!signedIn) return <>Not signed in</>
  return <><PrivateEmail text={account?.label || 'Signed in'} />{account?.plan ? ` · ${account.plan}` : ''}</>
}

/** Why this custom model can't be saved, or null. The daemon checks again. */
export function customModelProblem(modelId: string, label: string, efforts: string): string | null {
  const id = modelId.trim()
  if (!id) return 'Enter the model id.'
  if (id.length > 200 || /\s/.test(id)) return 'A model id has no spaces and is at most 200 characters.'
  if (label.trim().length > 80) return 'Keep the name to 80 characters.'
  const list = parseEfforts(efforts)
  if (list.length > 8) return 'List at most 8 effort levels.'
  if (list.some((item) => item.length > 24)) return 'An effort level is at most 24 characters.'
  return null
}

export const parseEfforts = (text: string) => [...new Set(text.split(',').map((item) => item.trim()).filter(Boolean))]

function CopyCommand({ command }: { command: string }) {
  const [copied, setCopied] = useState(false)
  return <div className="account-command">
    <code>{command}</code>
    <button type="button" className="icon-button" aria-label="Copy the command" title="Copy" onClick={() => { void navigator.clipboard.writeText(command).then(() => { setCopied(true); window.setTimeout(() => setCopied(false), 1500) }).catch(() => undefined) }}>{copied ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}</button>
  </div>
}

function AccountRow({ account, onChanged, onProblem }: { account: Account; onChanged: () => void; onProblem: (message: string | null) => void }) {
  const noun = useEntityNoun()
  const nouns = useEntityNoun({ plural: true })
  const [command, setCommand] = useState<string | null>(null)
  const [renaming, setRenaming] = useState(false)
  const [draft, setDraft] = useState(account.name)
  const [deleting, setDeleting] = useState(false)
  const act = async (method: string, params: Record<string, unknown>, fallback: string) => {
    onProblem(null)
    try { await rpc(method, { id: account.id, ...params }); onChanged() } catch (reason) { onProblem(reasonText(reason, fallback)) }
  }
  const save = () => { const name = draft.trim(); setRenaming(false); if (name && name !== account.name) void act('account.rename', { name }, 'That name could not be saved.') }
  /** The provider's own sign-in was opened in a terminal for this account. */
  const [opened, setOpened] = useState(false)
  const showCommand = async () => {
    onProblem(null)
    try { setCommand((await rpc<{ command: string }>('account.signIn', { id: account.id })).command) } catch (reason) { onProblem(reasonText(reason, 'The sign-in command could not be made.')) }
  }
  /** The in-app sign-in for this account is open (the daemon runs the agent's own login with the account's folder). */
  const [signingIn, setSigningIn] = useState(false)
  const inApp = inAppSignInProvider(account.provider)
  // The coding agent's own sign-in runs pointed at this account's folder; Retinue never sees the credential.
  // A coding agent with no in-app sign-in opens a terminal there, and where no terminal can be opened the command to copy is shown instead.
  const signIn = async () => {
    onProblem(null)
    if (inApp) { setSigningIn(true); setOpened(false); setCommand(null); return }
    await openTerminal()
  }
  const openTerminal = async () => {
    onProblem(null)
    if (!inDesktop || !TERMINAL_SIGN_IN.includes(account.provider)) { await showCommand(); return }
    try { await runtimeTerminal(account.provider as 'claude' | 'codex' | 'opencode', 'login', account.id); setOpened(true); setCommand(null) }
    catch (reason) { setOpened(false); onProblem(reasonText(reason, 'The sign-in window could not be opened. Run the command below instead.')); await showCommand().catch(() => undefined) }
  }
  const checkAfterSignIn = async () => { await act('account.check', {}, 'That account could not be checked.'); setOpened(false) }
  return <div className="account-row">
    <div className="account-row-main">
      <span className="account-row-copy">
        {renaming
          ? <input className="remote-rename" aria-label={`Name for ${account.name}`} value={draft} maxLength={60} autoFocus onChange={(event) => setDraft(event.target.value)} onBlur={save} onKeyDown={(event) => { if (event.key === 'Enter') save(); if (event.key === 'Escape') { setDraft(account.name); setRenaming(false) } }} />
          : <strong>{account.name}</strong>}
        <small><AccountLine account={account} signedIn={account.signedIn} /> · {account.bots === 1 ? `1 ${noun}` : `${account.bots} ${nouns}`}</small>
      </span>
      {!account.signedIn && <Button size="s" onClick={() => void signIn()}>Sign in</Button>}
      <CardMenu label={`More for ${account.name}`} className="icon-button" icon={<MoreHorizontal size={16} aria-hidden="true" />}>{(close) => <>
        {account.signedIn && <button type="button" role="menuitem" className="menu-item" onClick={() => { close(); void signIn() }}><LogIn size={14} aria-hidden="true" /><span>Sign in again</span></button>}
        <button type="button" role="menuitem" className="menu-item" onClick={() => { close(); void act('account.check', {}, 'That account could not be checked.') }}><RefreshCw size={14} aria-hidden="true" /><span>Check now</span></button>
        <button type="button" role="menuitem" className="menu-item" onClick={() => { close(); setDraft(account.name); setRenaming(true) }}><Pencil size={14} aria-hidden="true" /><span>Rename</span></button>
        <button type="button" role="menuitem" className="menu-item danger" onClick={() => { close(); setDeleting(true) }}><Trash2 size={14} aria-hidden="true" /><span>Delete account…</span></button>
      </>}</CardMenu>
    </div>
    {signingIn && inApp && <div className="account-sign-in in-app">
      <ProviderSignIn provider={inApp} accountId={account.id} compact onSignedIn={() => { setSigningIn(false); onChanged() }} />
      <button type="button" className="icon-button" aria-label="Close sign-in" onClick={() => setSigningIn(false)}><X size={14} aria-hidden="true" /></button>
      <span className="account-sign-in-actions">
        {account.provider === 'opencode' && <button type="button" className="queue-link" onClick={() => { setSigningIn(false); void openTerminal() }}>Use an API key in a terminal</button>}
        <button type="button" className="queue-link" onClick={() => { setSigningIn(false); void showCommand() }}>Show the command instead</button>
      </span>
    </div>}
    {opened && <div className="account-sign-in opened" role="status">
      <small>Finish signing in in the terminal window that opened, then check.</small>
      <span className="account-sign-in-actions">
        <button type="button" className="secondary-button small" onClick={() => void checkAfterSignIn()}>Check now</button>
        <button type="button" className="queue-link" onClick={() => { setOpened(false); void showCommand() }}>Show the command instead</button>
      </span>
    </div>}
    {command && <div className="account-sign-in">
      <small>Run this in a terminal, then check again.</small>
      <CopyCommand command={command} />
      <button type="button" className="icon-button" aria-label="Hide the command" onClick={() => setCommand(null)}><X size={14} aria-hidden="true" /></button>
    </div>}
    {deleting && <ConfirmDialog title={`Delete ${account.name}?`} body={`Its sign-in is deleted from this computer.${account.bots ? ` ${account.bots === 1 ? `1 ${noun} goes` : `${account.bots} ${nouns} go`} back to the default account.` : ''}`} confirmLabel="Delete" cancelLabel="Keep it" tone="warning"
      onConfirm={() => { setDeleting(false); void act('account.delete', { confirm: true }, 'That account could not be deleted.') }} onCancel={() => setDeleting(false)} />}
  </div>
}

/** Coding agents whose own sign-in the app can open in a terminal for a named account. */
const TERMINAL_SIGN_IN = ['claude', 'codex', 'opencode']

/** One quiet row that turns into the field when it is wanted. */
function AddAccount({ provider, onAdded, onProblem }: { provider: string; onAdded: () => void; onProblem: (message: string | null) => void }) {
  const [open, setOpen] = useState(false)
  const [name, setName] = useState('')
  const [busy, setBusy] = useState(false)
  const add = async () => {
    const trimmed = name.trim()
    if (!trimmed) return
    setBusy(true); onProblem(null)
    try { await rpc('account.create', { provider, name: trimmed }); setName(''); setOpen(false); onAdded() } catch (reason) { onProblem(reasonText(reason, 'That account could not be added.')) } finally { setBusy(false) }
  }
  if (!open) return <button type="button" className="settings-add-row" data-setting="accounts" onClick={() => setOpen(true)}><Plus size={14} aria-hidden="true" />Add an account</button>
  return <form className="account-add" data-setting="accounts" onSubmit={(event) => { event.preventDefault(); void add() }} onKeyDown={(event) => { if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); setOpen(false) } }}>
    <input className="text-input" value={name} maxLength={60} autoFocus placeholder="Work account" aria-label={`Name for a new ${providerBrand(provider).name} account`} onChange={(event) => setName(event.target.value)} />
    <Button tone="quiet" onClick={() => setOpen(false)}>Cancel</Button>
    <Button type="submit" busy={busy} disabled={!name.trim()}>Add account</Button>
  </form>
}

/** Models the agent's own list leaves out. Retinue passes the id on as it is; if the agent refuses it, the turn says why. */
export function CustomModels({ provider }: { provider: string }) {
  const [open, setOpen] = useState(false)
  const [models, setModels] = useState<CustomModel[]>([])
  const [modelId, setModelId] = useState('')
  const [label, setLabel] = useState('')
  const [efforts, setEfforts] = useState('')
  const [problem, setProblem] = useState<string | null>(null)
  const load = useCallback(() => { void rpc<{ models?: CustomModel[] }>('model.custom.list', { provider }).then((reply) => setModels(reply?.models ?? [])).catch(() => undefined) }, [provider])
  useEffect(load, [load])
  const local = modelId.trim() ? customModelProblem(modelId, label, efforts) : null
  const save = async () => {
    const reason = customModelProblem(modelId, label, efforts)
    if (reason) { setProblem(reason); return }
    setProblem(null)
    try {
      await rpc('model.custom.save', { id: null, provider, modelId: modelId.trim(), label: label.trim() || modelId.trim(), efforts: parseEfforts(efforts) })
      setModelId(''); setLabel(''); setEfforts(''); setOpen(false); load()
    } catch (error) { setProblem(reasonText(error, 'That model could not be saved.')) }
  }
  return <div className="custom-models" data-setting="models.custom">
    {models.map((model) => <div key={model.id} className="custom-model">
      <span><strong>{model.label || model.modelId}</strong><small><code>{model.modelId}</code>{model.efforts.length ? ` · ${model.efforts.join(', ')}` : ''}</small></span>
      <button type="button" className="icon-button" aria-label={`Remove ${model.label || model.modelId}`} title="Remove" onClick={() => { void rpc('model.custom.delete', { id: model.id }).then(load).catch((error) => setProblem(reasonText(error, 'That model could not be removed.'))) }}><X size={14} aria-hidden="true" /></button>
    </div>)}
    {!open && <button type="button" className="settings-add-row" onClick={() => setOpen(true)}><Plus size={14} aria-hidden="true" />Add a model that isn’t listed</button>}
    {open && <form className="custom-model-form" onSubmit={(event) => { event.preventDefault(); void save() }}>
      <input className="text-input" value={modelId} spellCheck={false} autoFocus placeholder="Model id" aria-label="Model id" aria-invalid={!!local} onChange={(event) => setModelId(event.target.value)} />
      <input className="text-input" value={label} maxLength={80} placeholder="Name (optional)" aria-label="Model name" onChange={(event) => setLabel(event.target.value)} />
      <input className="text-input" value={efforts} spellCheck={false} placeholder="Effort levels (low, high)" aria-label="Effort levels, separated by commas" onChange={(event) => setEfforts(event.target.value)} />
      <button type="submit" className="secondary-button small" disabled={!modelId.trim() || !!local}>Add</button>
    </form>}
    {(local || problem) && <p className="new-project-error" role="alert">{local ?? problem}</p>}
  </div>
}

/** The accounts of one coding agent: its own sign-in first, then the extra ones employees can be given. */
export function AgentAccounts({ runtime }: { runtime: Runtime }) {
  const provider = runtime.provider ?? ''
  const [accounts, setAccounts] = useState<Account[]>([])
  const [failed, setFailed] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const load = useCallback(() => { void rpc<{ accounts?: Account[] }>('account.list', {}).then((reply) => { setAccounts(reply?.accounts ?? []); setFailed(false) }).catch(() => setFailed(true)) }, [])
  useEffect(load, [load])
  return <div className="agent-accounts">
    <SettingsRow label="Default account" hint="The agent's own sign-in on this computer. Give an employee another one in its settings.">
      <span className="account-default"><AccountLine account={runtime.account as RuntimeAccount | null | undefined} signedIn={!needsSignIn(runtime)} /></span>
    </SettingsRow>
    {failed ? <LoadError title="The other accounts did not load" onRetry={load} /> : accounts.filter((item) => item.provider === provider).map((item) => <AccountRow key={item.id} account={item} onChanged={load} onProblem={setProblem} />)}
    <AddAccount provider={provider} onAdded={load} onProblem={setProblem} />
    {problem && <p className="settings-row-problem" role="alert">{problem}</p>}
  </div>
}
