// The Lanes menu (owner, 28 November 2026): in the CEO's conversations, one button beside Attach that says who does
// each kind of work ("frontend → Claude · Opus", "backend → Ada"), so the CEO assigns without asking. Three layers,
// newest wins: this chat, this project, everywhere. The daemon owns the list and its checks (`orchestrator.lanes.*`,
// `session.orchestrator.assignments.set`); this menu shows the daemon's answer, never its own draft.
import { useEffect, useMemo, useRef, useState } from 'react'
import { ChevronRight, GitFork, Plus, X } from 'lucide-react'
import { rpc, runtimeModels } from '../tauri'
import type { Agent, Runtime } from '../types'
import type { CatalogModel } from '../executionContract'
import { usePopoverDismiss } from './ComposerControls'
import { RuntimeMark, providerBrand } from './providerBrand'
import { runtimeUsable } from './rosterSelectors'
import { Select } from './Select'
import { HiddenModelsNotice } from './HiddenModelsNotice'
import { modelsForPicker, modelVisibilityLabel, useModelVisibility } from './modelVisibility'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentLook } from '../blob/look'
import { agentColorHex } from './agentColor'
import { useWorkMode } from './workMode'
import './lanesMenu.css'

export type LaneScope = 'chat' | 'project' | 'global'
export type LaneRow = { id: string; label: string; source: LaneScope; usable: boolean; described: string | null; unusableReason: string | null; agentId: string | null; runtimeId: string | null; provider: string | null; model: string | null; thinking: string | null }
type LaneInput = { id: string; label: string; agentId?: string; runtimeId?: string; provider?: string; model?: string; thinking?: string }

const SCOPE_WORD: Record<LaneScope, string> = { chat: 'This chat', project: 'This project', global: 'Everywhere' }
/** The kinds of work the owner named (28 November 2026); any other label works too. */
export const LANE_SUGGESTIONS = ['Frontend', 'Backend', 'Research', 'Testing', 'Implementation', 'Docs'] as const

/** A lane id from its label: lower-case letters, digits and hyphens, as the daemon requires. */
export function laneId(label: string): string {
  return label.toLowerCase().normalize('NFKD').replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 40) || 'lane'
}

const text = (value: unknown) => typeof value === 'string' && value ? value : null
export function normalizeLanes(raw: unknown): LaneRow[] {
  const rows = raw && typeof raw === 'object' && Array.isArray((raw as { lanes?: unknown }).lanes) ? (raw as { lanes: unknown[] }).lanes : []
  return rows.flatMap((row) => {
    if (!row || typeof row !== 'object') return []
    const value = row as Record<string, unknown>
    const id = text(value.id)
    if (!id) return []
    const source: LaneScope = value.source === 'chat' || value.source === 'project' ? value.source : 'global'
    return [{ id, label: text(value.label) ?? id, source, usable: value.usable !== false, described: text(value.described), unusableReason: text(value.unusableReason), agentId: text(value.agentId), runtimeId: text(value.runtimeId), provider: text(value.provider), model: text(value.model), thinking: text(value.thinking) }]
  })
}

/** One layer as the daemon stores it, from the rows of that layer. */
function layerOf(rows: readonly LaneRow[]): { version: 1; lanes: LaneInput[] } {
  return { version: 1, lanes: rows.map((row) => row.agentId ? { id: row.id, label: row.label, agentId: row.agentId } : { id: row.id, label: row.label, runtimeId: row.runtimeId ?? undefined, provider: row.provider ?? undefined, model: row.model ?? undefined, ...(row.thinking ? { thinking: row.thinking } : {}) }) }
}

async function readLayer(scope: LaneScope, sessionId: string, projectId: string | null): Promise<LaneRow[]> {
  const params = scope === 'chat' ? { sessionId } : scope === 'project' ? { projectId } : {}
  return normalizeLanes(await rpc('orchestrator.lanes.get', params)).filter((row) => row.source === scope)
}

async function writeLayer(scope: LaneScope, rows: readonly LaneRow[], sessionId: string, projectId: string | null): Promise<void> {
  const lanes = rows.length ? layerOf(rows) : null
  if (scope === 'chat') await rpc('session.orchestrator.assignments.set', { sessionId, lanes })
  else await rpc('orchestrator.lanes.set', scope === 'project' ? { projectId, lanes, sessionId } : { lanes, sessionId })
}

/** Who does a lane, in the open mode's terms: an employee with their face in Employees mode, a coding agent's logo in
 * Professional mode (owner, 29 November 2026). The lane itself is unchanged; only how it reads follows the mode. */
function LaneWho({ row, team, runtimes, professional }: { row: LaneRow; team: readonly Agent[]; runtimes: readonly Runtime[]; professional: boolean }) {
  const lane = row as LaneRow & { agentId?: string | null; runtimeId?: string | null }
  const agent = lane.agentId ? team.find((item) => item.id === lane.agentId) : !professional && lane.runtimeId ? team.find((item) => item.runtimeId === lane.runtimeId) : undefined
  const provider = row.provider ?? runtimes.find((runtime) => runtime.id === (agent?.runtimeId ?? lane.runtimeId))?.provider ?? null
  const text = !row.usable ? `Unavailable: ${row.unusableReason ?? 'not set up here'}`
    : professional ? [provider ? providerBrand(provider).name : row.described, row.model].filter(Boolean).join(' · ')
    : agent ? agent.name : row.described ?? row.model ?? ''
  return <span className="lanes-who" title={row.unusableReason ?? row.described ?? undefined}>
    {!professional && agent ? <BlobCanvas decorative color={agentColorHex(agent.color)} size={16} mini mood="idle" look={agentLook(agent)} label={agent.name} /> : provider && <RuntimeMark provider={provider} size={13} />}
    <span className="lanes-who-text">{text}</span>
  </span>
}

function LaneForm({ agents, runtimes, hasProject, initial, onCancel, onSave }: { agents: readonly Agent[]; runtimes: readonly Runtime[]; hasProject: boolean; /** Editing an existing lane (owner, 29 November 2026: click a lane to open it). */ initial?: LaneRow; onCancel: () => void; onSave: (row: LaneRow, scope: LaneScope) => Promise<void> }) {
  const usable = runtimes.filter((runtime) => runtimeUsable(runtime))
  const [label, setLabel] = useState(initial?.label ?? '')
  // Each mode picks in its own terms (owner, 29 November 2026): Employees mode hands a lane to an employee, Professional
  // mode to a coding agent. A team with no employees yet can still pick a coding agent.
  const employeesOnly = useWorkMode() !== 'professional' && agents.length > 0 && !(initial?.runtimeId && !initial.agentId && !agents.some((agent) => agent.runtimeId === initial.runtimeId))
  // An existing lane opens in the mode's terms too: a coding agent's lane shows the employee who uses it in Employees mode,
  // and an employee's lane shows their coding agent in Professional mode.
  const modeIsPro = useWorkMode() === 'professional'
  const initialWho = !initial ? null
    : modeIsPro ? (initial.runtimeId ? `runtime:${initial.runtimeId}` : (() => { const runtimeOf = agents.find((agent) => agent.id === initial.agentId)?.runtimeId; return runtimeOf ? `runtime:${runtimeOf}` : null })())
    : initial.agentId ? `agent:${initial.agentId}` : (() => { const user = agents.find((agent) => agent.runtimeId === initial.runtimeId); return user ? `agent:${user.id}` : initial.runtimeId ? `runtime:${initial.runtimeId}` : null })()
  const [who, setWho] = useState<string>(initialWho ?? (employeesOnly ? `agent:${agents[0].id}` : usable[0] ? `runtime:${usable[0].id}` : agents[0] ? `agent:${agents[0].id}` : ''))
  const [models, setModels] = useState<CatalogModel[]>([])
  const [model, setModel] = useState('')
  const [thinking, setThinking] = useState('')
  const [scope, setScope] = useState<LaneScope>(initial?.source ?? 'global')
  const [saving, setSaving] = useState(false)
  // Professional mode never names an employee, so a lane there is done by a coding agent (owner, 29 November 2026).
  const professional = useWorkMode() === 'professional'
  const runtimeId = who.startsWith('runtime:') ? who.slice(8) : null
  const { hidden, ready: visibilityReady } = useModelVisibility()
  const runtime = usable.find((entry) => entry.id === runtimeId)
  const provider = runtime?.provider ?? ''
  const picker = modelsForPicker(models, provider, hidden, model)
  const preferred = visibilityReady ? (picker.shown.find((entry) => entry.isDefault) ?? picker.shown[0])?.id : undefined
  useEffect(() => {
    if (preferred) setModel((current) => current || preferred)
  }, [preferred])
  useEffect(() => {
    setModels([]); setModel(''); setThinking('')
    if (!runtimeId) return
    let live = true
    void runtimeModels(runtimeId).then((catalog) => { if (!live || !catalog) return; setModels(catalog.models); const kept = initial?.runtimeId === runtimeId ? initial.model : null; if (kept) setModel(kept); if (kept && initial?.thinking) setThinking(initial.thinking) }).catch(() => undefined)
    return () => { live = false }
  }, [runtimeId])
  const efforts = models.find((entry) => entry.id === model)?.supportedThinking ?? []
  const ready = !!label.trim() && !!who && (!runtimeId || !!model)
  const save = async () => {
    setSaving(true)
    try {
      const base = { id: laneId(label), label: label.trim(), source: scope, usable: true, described: null, unusableReason: null, thinking: null }
      await onSave(runtimeId ? { ...base, agentId: null, runtimeId, provider: runtime?.provider ?? null, model, thinking: thinking || null } : { ...base, agentId: who.slice(6), runtimeId: null, provider: null, model: null }, scope)
    } finally { setSaving(false) }
  }
  return <div className="lanes-form" role="group" aria-label={initial ? `Edit the ${initial.label} lane` : 'Add a lane'}>
    <label className="lanes-field"><span>Work</span><input value={label} maxLength={60} placeholder="Frontend" onChange={(event) => setLabel(event.target.value)} autoFocus /></label>
    <div className="lanes-suggest">{LANE_SUGGESTIONS.map((word) => <button key={word} type="button" className={label === word ? 'on' : ''} onClick={() => setLabel(word)}>{word}</button>)}</div>
    {/* The app's own dropdowns, with each coding agent's logo (owner, 29 November 2026: no native selects). */}
    <div className="lanes-field"><span id="lanes-who">Done by</span><Select ariaLabel="Done by" variant="field" align="left" value={who} onChange={setWho} options={[
      ...(employeesOnly ? [] : usable.map((entry) => ({ value: `runtime:${entry.id}`, label: entry.displayName ?? providerBrand(entry.provider).name, provider: entry.provider }))),
      ...(professional ? [] : agents.map((agent) => ({ value: `agent:${agent.id}`, label: agent.role ? `${agent.name} · ${agent.role}` : agent.name, provider: runtimes.find((runtime) => runtime.id === agent.runtimeId)?.provider }))),
    ]} /></div>
    {runtimeId && <div className="lanes-field"><span>Model</span><Select ariaLabel="Model" variant="field" align="left" disabled={picker.choices.length === 0 && !model} value={model} placeholder={picker.allHidden ? "Choose a model" : "Reading models…"} onChange={(value) => { setModel(value); setThinking('') }} options={[
      ...picker.choices.map((entry) => ({ value: entry.id, label: modelVisibilityLabel(entry.displayName || entry.id, entry, provider, hidden), provider })),
      ...(model && !models.some((entry) => entry.id === model) ? [{ value: model, label: modelVisibilityLabel(model, { id: model }, provider, hidden), provider }] : []),
    ]} /></div>}
    {runtimeId && picker.allHidden && <HiddenModelsNotice runtimeId={runtimeId} />}
    {runtimeId && efforts.length > 0 && <div className="lanes-field"><span>Effort</span><Select ariaLabel="Effort" variant="field" align="left" value={thinking} onChange={setThinking} options={[{ value: '', label: 'Its default' }, ...efforts.map((effort) => ({ value: effort, label: effort.charAt(0).toUpperCase() + effort.slice(1) }))]} /></div>}
    <div className="lanes-field"><span>Applies to</span><Select ariaLabel="Applies to" variant="field" align="left" value={scope} onChange={(value) => setScope(value as LaneScope)} options={[{ value: 'global', label: 'Every conversation' }, ...(hasProject ? [{ value: 'project', label: 'This project' }] : []), { value: 'chat', label: 'This chat only' }]} /></div>
    <div className="lanes-form-actions"><button type="button" className="lanes-button" onClick={onCancel}>Cancel</button><button type="button" className="lanes-button primary" disabled={!ready || saving} onClick={() => void save()}>{saving ? 'Saving…' : initial ? 'Save lane' : 'Add lane'}</button></div>
  </div>
}

export function LanesMenu({ sessionId, projectId, agents, runtimes, disabled, professional }: { sessionId: string; projectId: string | null; agents: readonly Agent[]; runtimes: readonly Runtime[]; disabled?: boolean; professional?: boolean }) {
  const [open, setOpen] = useState(false)
  const [rows, setRows] = useState<LaneRow[] | null>(null)
  const [adding, setAdding] = useState(false)
  const [editing, setEditing] = useState<string | null>(null)
  const [problem, setProblem] = useState<string | null>(null)
  const rootRef = useRef<HTMLDivElement>(null)
  const triggerRef = useRef<HTMLButtonElement>(null)
  const close = (restoreFocus: boolean) => { setOpen(false); setAdding(false); if (restoreFocus) requestAnimationFrame(() => triggerRef.current?.focus()) }
  usePopoverDismiss(open, rootRef, close)
  const load = async () => { try { setRows(normalizeLanes(await rpc('orchestrator.lanes.get', { sessionId }))); setProblem(null) } catch (reason) { setProblem(reason instanceof Error ? reason.message : String(reason)) } }
  useEffect(() => { setRows(null); if (open) void load() }, [open, sessionId])
  const team = useMemo(() => agents.filter((agent) => !agent.archived && !agent.hidden && agent.systemRole !== 'manager'), [agents])
  const change = async (scope: LaneScope, edit: (layer: LaneRow[]) => LaneRow[]) => {
    setProblem(null)
    try { await writeLayer(scope, edit(await readLayer(scope, sessionId, projectId)), sessionId, projectId); await load() } catch (reason) { setProblem(reason instanceof Error ? reason.message : String(reason)) }
  }
  const count = rows?.length ?? 0
  return <div ref={rootRef} className="composer-popover-anchor">
    <button ref={triggerRef} type="button" className="composer-icon-button lanes-trigger" aria-haspopup="dialog" aria-expanded={open} title="Who does each kind of work" disabled={disabled} onClick={() => setOpen((value) => !value)}><GitFork size={15} aria-hidden="true" /><span>Lanes</span></button>
    {open && <div className="composer-menu lanes-menu align-left" role="dialog" aria-label="Lanes">
      <div className="composer-menu-heading">Lanes</div>
      <p className="lanes-intro">{professional ? 'The orchestrator' : 'The CEO'} hands each kind of work to who you pick here, without asking. Anything without a lane, it asks about once.</p>
      {rows === null && !problem && <p className="lanes-empty">Reading lanes…</p>}
      {rows !== null && !count && !adding && <p className="lanes-empty">No lanes yet.</p>}
      {count > 0 && <ul className="lanes-list">{rows!.map((row) => { const key = `${row.source}:${row.id}`; const open_ = editing === key; return <li key={key} className={`${row.usable ? '' : 'unusable'}${open_ ? ' open' : ''}`}>
        {/* A lane opens in place to show and change who does it, the model and where it applies (owner, 29 November 2026). */}
        <button type="button" className="lanes-row" aria-expanded={open_} onClick={() => { setAdding(false); setEditing(open_ ? null : key) }}>
          <ChevronRight size={12} aria-hidden="true" className={`lanes-chevron${open_ ? ' open' : ''}`} />
          <span className="lanes-label">{row.label}</span>
          <LaneWho row={row} team={team} runtimes={runtimes} professional={!!professional} />
          <span className="lanes-source">{SCOPE_WORD[row.source]}</span>
        </button>
        <button type="button" className="lanes-remove" aria-label={`Remove the ${row.label} lane (${SCOPE_WORD[row.source].toLowerCase()})`} onClick={() => void change(row.source, (layer) => layer.filter((entry) => entry.id !== row.id))}><X size={12} aria-hidden="true" /></button>
        {open_ && <LaneForm key={key} agents={team} runtimes={runtimes} hasProject={!!projectId} initial={row} onCancel={() => setEditing(null)} onSave={async (next, scope) => {
          if (scope !== row.source) await change(row.source, (layer) => layer.filter((entry) => entry.id !== row.id))
          await change(scope, (layer) => [...layer.filter((entry) => entry.id !== row.id && entry.id !== next.id), next])
          setEditing(null)
        }} />}
      </li> })}</ul>}
      {problem && <p className="lanes-error" role="alert">{problem}</p>}
      {adding
        ? <LaneForm agents={team} runtimes={runtimes} hasProject={!!projectId} onCancel={() => setAdding(false)} onSave={async (row, scope) => { await change(scope, (layer) => [...layer.filter((entry) => entry.id !== row.id), row]); setAdding(false) }} />
        : <div className="lanes-actions">
          <button type="button" className="lanes-button" onClick={() => setAdding(true)}><Plus size={13} aria-hidden="true" />Add a lane</button>
          {rows?.some((row) => row.source === 'chat') && <button type="button" className="lanes-button" title="Forget the answers this chat remembered, so it asks again" onClick={() => void change('chat', () => [])}>Ask me again next time</button>}
        </div>}
    </div>}
  </div>
}
