// The sidebar's Groups section and the "New group" dialog (owner, 14 December 2026). A group works in one project, has
// members you've hired and, usually, a lead who answers a message that mentions nobody.
import { useState, type RefObject } from 'react'
import { createPortal } from 'react-dom'
import { Check, Plus, Star, Users, X } from 'lucide-react'
import { rpcFailure } from '../../executionContract'
import { Select } from '../Select'
import { useDialogAccessibility } from '../dialogFocus'
import type { Agent, Project } from '../../types'
import { Face } from './GroupView'
import { memberBusy, type GroupSummary } from './groupTypes'
import { createGroup } from './useGroups'
import './groups.css'

export function GroupsSection({ groups, unread, agents, selectedId, disabled, onOpen, onNew }: { groups: GroupSummary[]; unread: Record<string, number>; agents: Agent[]; selectedId: string | null; disabled?: boolean; onOpen: (groupId: string) => void; onNew: () => void }) {
  const live = groups.filter((group) => !group.archived)
  return <section className="team-group group-section" aria-label="Groups">
    <div className="team-group-head static"><span className="team-group-title"><span>Groups</span></span><span className="team-group-actions"><button type="button" className="icon-button tiny" aria-label="New group" title="New group" disabled={disabled} onClick={onNew}><Plus size={13} /></button></span></div>
    {live.length === 0 ? <button type="button" className="team-hidden-toggle group-empty" disabled={disabled} onClick={onNew}>Start a group of employees</button>
      : <div className="team-group-rows">{live.map((group) => {
        const working = group.members.filter((member) => memberBusy(member) && member.state !== 'queued').length
        const count = unread[group.id] ?? 0
        const news = count === 0 ? '' : count < 0 ? ', new messages' : `, ${count} new`
        const selected = group.id === selectedId
        return <button key={group.id} type="button" className={`bot-row team-row group-row${selected ? ' selected' : ''}`} aria-current={selected ? 'page' : undefined} aria-label={`${group.name}, group of ${group.members.length}${working ? `, ${working} working` : ''}${news}`} onClick={() => onOpen(group.id)}>
          <span className="team-row-avatar"><span className="group-mark" aria-hidden="true">{group.members.slice(0, 3).map((member) => <Face key={member.agentId} agent={agents.find((agent) => agent.id === member.agentId)} size={22} ring />)}</span></span>
          <span className="bot-row-copy">
            <span className="bot-row-line"><span className="team-row-name"><strong>{group.name}</strong></span>{working > 0 ? <span className="group-working-dot" title={`${working} working`}>{working}</span> : count !== 0 && !selected ? <span className={`group-unread${count < 0 ? ' is-dot' : ''}`}>{count > 0 && count}</span> : null}</span>
            <span className="bot-row-line"><span className="bot-row-preview">{group.projectName ?? 'Project'} · {group.members.length} {group.members.length === 1 ? 'member' : 'members'}</span></span>
          </span>
        </button>
      })}</div>}
  </section>
}

export function CreateGroupDialog({ agents, projects, initialProjectId, onClose, onCreated }: { agents: Agent[]; projects: Project[]; initialProjectId?: string | null; onClose: () => void; onCreated: (group: GroupSummary) => void }) {
  const hired = agents.filter((agent) => !agent.archived)
  const withFolder = projects.filter((project) => typeof project.path === 'string' && project.path)
  const [name, setName] = useState('')
  const [projectId, setProjectId] = useState(initialProjectId && withFolder.some((project) => project.id === initialProjectId) ? initialProjectId : withFolder[0]?.id ?? '')
  const [members, setMembers] = useState<string[]>([])
  const [lead, setLead] = useState<string | null>(null)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  // Focus moves in and is trapped, Escape closes and focus returns where it was (Wolfie's 0.3.0 audit).
  const { ref, close } = useDialogAccessibility(onClose, () => !saving)
  const toggle = (id: string) => setMembers((current) => {
    const next = current.includes(id) ? current.filter((item) => item !== id) : [...current, id]
    setLead((value) => value && next.includes(value) ? value : next[0] ?? null)
    return next
  })
  const submit = async () => {
    setSaving(true); setError(null)
    try { onCreated(await createGroup({ name: name.trim(), projectId, memberIds: members, leadId: lead })) }
    catch (reason) { setError(rpcFailure(reason).message) }
    finally { setSaving(false) }
  }
  return createPortal(<div className="group-overlay" role="presentation" onMouseDown={(event) => { if (event.target === event.currentTarget) close() }}>
    <div ref={ref as RefObject<HTMLDivElement>} tabIndex={-1} className="group-dialog" role="dialog" aria-modal="true" aria-label="New group">
      <header className="group-dialog-head"><h2>New group</h2><button type="button" className="icon-button" onClick={close} aria-label="Close"><X size={15} /></button></header>
      <p className="group-note">Talk to several employees in one thread. @Name asks one, @everyone asks all (4 at a time), and a message that mentions nobody goes to the lead. Each member works in its own conversation, at Auto.</p>
      <div className="group-form-grid">
        <label className="group-field"><span>Name</span><input autoFocus value={name} maxLength={80} placeholder="Design" onChange={(event) => setName(event.target.value)} /></label>
        <div className="group-field"><span>Project</span><Select variant="field" align="left" ariaLabel="Project" value={projectId} searchable={8} options={withFolder.map((project) => ({ value: project.id, label: project.name }))} onChange={setProjectId} /><small>The group works only in this project's folder.</small></div>
      </div>
      <div className="group-field"><span>Members</span>
        <div className="group-member-picker">{hired.map((agent) => {
          const on = members.includes(agent.id)
          return <div key={agent.id} className={`group-pick-row${on ? ' on' : ''}`}>
            <button type="button" className="group-pick-main" onClick={() => toggle(agent.id)} aria-pressed={on}>
              <span className={`group-check${on ? ' on' : ''}`} aria-hidden="true">{on && <Check size={11} />}</span><Face agent={agent} size={24} /><b>{agent.name}</b><span>{agent.description || ''}</span>
            </button>
            {on && <button type="button" className={`group-lead-pick${lead === agent.id ? ' on' : ''}`} onClick={() => setLead(agent.id)} aria-pressed={lead === agent.id}><Star size={12} aria-hidden="true" />{lead === agent.id ? 'Lead' : 'Make lead'}</button>}
          </div>
        })}</div>
      </div>
      {withFolder.length === 0 && <p className="group-note warn">A group needs a project with a folder. Add one in Projects first.</p>}
      {error && <p className="group-note warn" role="alert">{error}</p>}
      <footer className="group-dialog-foot"><button type="button" className="group-button" onClick={close}>Cancel</button><button type="button" className="group-button primary" disabled={saving || !name.trim() || !projectId || members.length === 0} onClick={() => void submit()}><Users size={14} aria-hidden="true" />{saving ? 'Creating…' : 'Create group'}</button></footer>
    </div>
  </div>, document.body)
}
