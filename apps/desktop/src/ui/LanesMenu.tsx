// The Lanes menu (owner, 28 November 2026): in the CEO's conversations, one button beside Attach that says who does
// each kind of work ("frontend → Claude · Opus", "backend → Ada"), so the CEO assigns without asking. Three layers,
// newest wins: this chat, this project, everywhere. The daemon owns the list and its checks (`orchestrator.lanes.*`,
// `session.orchestrator.assignments.set`); this menu shows the daemon's answer, never its own draft.
import { useEffect, useMemo, useRef, useState } from 'react'
import { GitFork, Plus, X } from 'lucide-react'
import { rpc, runtimeModels } from '../tauri'
import type { Agent, Runtime } from '../types'
import type { CatalogModel } from '../executionContract'
import { usePopoverDismiss } from './ComposerControls'
import { RuntimeMark } from './providerBrand'
import { runtimeUsable } from './rosterSelectors'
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

function LaneForm({ agents, runtimes, hasProject, onCancel, onSave }: { agents: readonly Agent[]; runtimes: readonly Runtime[]; hasProject: boolean; onCancel: () => void; onSave: (row: LaneRow, scope: LaneScope) => Promise<void> }) {
  const usable = runtimes.filter((runtime) => runtimeUsable(runtime))
  const [label, setLabel] = useState('')
  const [who, setWho] = useState<string>(usable[0] ? `runtime:${usable[0].id}` : agents[0] ? `agent:${agents[0].id}` : '')
  const [models, setModels] = useState<CatalogModel[]>([])
  const [model, setModel] = useState('')
  const [thinking, setThinking] = useState('')
  const [scope, setScope] = useState<LaneScope>('global')
  const [saving, setSaving] = useState(false)
  const runtimeId = who.startsWith('runtime:') ? who.slice(8) : null
  useEffect(() => {
    setModels([]); setModel(''); setThinking('')
    if (!runtimeId) return
    let live = true
    void runtimeModels(runtimeId).then((catalog) => { if (!live || !catalog) return; setModels(catalog.models); const first = catalog.models.find((entry) => entry.isDefault) ?? catalog.models[0]; if (first) setModel(first.id) }).catch(() => undefined)
    return () => { live = false }
  }, [runtimeId])
  const efforts = models.find((entry) => entry.id === model)?.supportedThinking ?? []
  const runtime = usable.find((entry) => entry.id === runtimeId)
  const ready = !!label.trim() && !!who && (!runtimeId || !!model)
  const save = async () => {
    setSaving(true)
    try {
      const base = { id: laneId(label), label: label.trim(), source: scope, usable: true, described: null, unusableReason: null, thinking: null }
      await onSave(runtimeId ? { ...base, agentId: null, runtimeId, provider: runtime?.provider ?? null, model, thinking: thinking || null } : { ...base, agentId: who.slice(6), runtimeId: null, provider: null, model: null }, scope)
    } finally { setSaving(false) }
  }
  return <div className="lanes-form" role="group" aria-label="Add a lane">
    <label className="lanes-field"><span>Work</span><input value={label} maxLength={60} placeholder="Frontend" onChange={(event) => setLabel(event.target.value)} autoFocus /></label>
    <div className="lanes-suggest">{LANE_SUGGESTIONS.map((word) => <button key={word} type="button" className={label === word ? 'on' : ''} onClick={() => setLabel(word)}>{word}</button>)}</div>
    <label className="lanes-field"><span>Done by</span><select value={who} onChange={(event) => setWho(event.target.value)}>
      {usable.length > 0 && <optgroup label="A coding agent">{usable.map((entry) => <option key={entry.id} value={`runtime:${entry.id}`}>{entry.displayName ?? entry.provider}</option>)}</optgroup>}
      {agents.length > 0 && <optgroup label="Someone on the team">{agents.map((agent) => <option key={agent.id} value={`agent:${agent.id}`}>{agent.name}</option>)}</optgroup>}
    </select></label>
    {runtimeId && <label className="lanes-field"><span>Model</span><select value={model} disabled={!models.length} onChange={(event) => { setModel(event.target.value); setThinking('') }}>{models.length ? models.map((entry) => <option key={entry.id} value={entry.id}>{entry.displayName || entry.id}</option>) : <option value="">Reading models…</option>}</select></label>}
    {runtimeId && efforts.length > 0 && <label className="lanes-field"><span>Effort</span><select value={thinking} onChange={(event) => setThinking(event.target.value)}><option value="">Its default</option>{efforts.map((effort) => <option key={effort} value={effort}>{effort}</option>)}</select></label>}
    <label className="lanes-field"><span>Applies to</span><select value={scope} onChange={(event) => setScope(event.target.value as LaneScope)}><option value="global">Every conversation</option>{hasProject && <option value="project">This project</option>}<option value="chat">This chat only</option></select></label>
    <div className="lanes-form-actions"><button type="button" className="lanes-button" onClick={onCancel}>Cancel</button><button type="button" className="lanes-button primary" disabled={!ready || saving} onClick={() => void save()}>{saving ? 'Saving…' : 'Add lane'}</button></div>
  </div>
}

export function LanesMenu({ sessionId, projectId, agents, runtimes, disabled, professional }: { sessionId: string; projectId: string | null; agents: readonly Agent[]; runtimes: readonly Runtime[]; disabled?: boolean; professional?: boolean }) {
  const [open, setOpen] = useState(false)
  const [rows, setRows] = useState<LaneRow[] | null>(null)
  const [adding, setAdding] = useState(false)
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
      {count > 0 && <ul className="lanes-list">{rows!.map((row) => <li key={`${row.source}:${row.id}`} className={row.usable ? '' : 'unusable'}>
        <span className="lanes-label">{row.label}</span>
        <span className="lanes-who" title={row.unusableReason ?? row.described ?? undefined}>{row.provider && <RuntimeMark provider={row.provider} size={13} />}{row.usable ? row.described ?? row.model ?? '' : `Unavailable: ${row.unusableReason ?? 'not set up here'}`}</span>
        <span className="lanes-source">{SCOPE_WORD[row.source]}</span>
        <button type="button" className="lanes-remove" aria-label={`Remove the ${row.label} lane (${SCOPE_WORD[row.source].toLowerCase()})`} onClick={() => void change(row.source, (layer) => layer.filter((entry) => entry.id !== row.id))}><X size={12} aria-hidden="true" /></button>
      </li>)}</ul>}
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
