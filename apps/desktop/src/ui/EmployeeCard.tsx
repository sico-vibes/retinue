// The employee you are talking to, as their company ID card, at the top of the details panel (owner, 24 December 2026:
// the approved Onyx screen). The same object as the badge in the Look editor, with what matters while you work: whether
// they need you, what they run on, what they may do and where. Facts come from the conversation; nothing is guessed.
// A theme's kit asks for it, as a card or as a portrait (`EMPLOYEE_FORMS`); Haze and Stone keep the plain heading.
import type { CSSProperties } from 'react'
import { ListChecks, MessageCirclePlus, Pencil } from 'lucide-react'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentLook } from '../blob/look'
import { profilePhotoUrl } from '../blob/photos'
import mark from '../assets/brand/retinue-mark-white.png'
import type { Agent, Session } from '../types'
import { agentColorHex } from './agentColor'
import { APPROVAL_MODE_COPY, sessionApprovalMode } from './ComposerControls'
import { dayLabel, useEmployeeWeek, workTime, type EmployeeWeek } from './employeeWeek'
import { StatusWord, employeeStatus } from './parts'
import { sessionIsLimited } from './teamSelectors'
import { providerBrand } from './providerBrand'
import { presentedModelName } from './modelPresentation'
import './employeeCard.css'
import './employeePortrait.css'

/** The model as the composer names it, from its id alone: "claude-opus-5-6" is Opus 5.6. */
function modelName(provider: string, id: string): string {
  const family = /^(?:.*\/)?claude-(opus|sonnet|haiku|fable)\b/i.exec(id)?.[1]
  return presentedModelName(provider, { id, displayName: family ?? id })
}

interface EmployeeFacts {
  agent: Agent
  session: Session
  provider?: string | null
  model?: string | null
  /** The project as the conversation's header names it. */
  placeName?: string | null
  needsYou?: boolean
}

/** What both forms say about an employee, in the same words. */
function factsOf({ agent, session, provider, model, placeName, needsYou = false }: EmployeeFacts) {
  const state = session.state ?? ''
  return {
    status: employeeStatus({ needsYou: needsYou || state === 'waiting_permission', working: state === 'working' || state === 'starting', limited: sessionIsLimited(session) }),
    photo: profilePhotoUrl(agent.look),
    runsOn: [provider ? providerBrand(provider).name : null, model ? modelName(provider ?? '', model) : null].filter(Boolean).join(', '),
    access: APPROVAL_MODE_COPY[sessionApprovalMode(session, agent).mode],
    project: placeName?.trim() || session.projectName?.trim() || session.workspaceLabel?.trim() || 'No project',
    role: agent.systemRole === 'manager' ? 'CEO' : agent.role?.trim() || 'Employee',
  }
}

export function EmployeeCard({ onOpen, ...facts }: EmployeeFacts & {
  /** Opens the employee's own page. */
  onOpen?: () => void
}) {
  const { agent } = facts
  const { status, photo, runsOn, access, project, role } = factsOf(facts)
  return <section className="employee-card" style={{ '--who': agentColorHex(agent.color) } as CSSProperties} aria-label={`${agent.name}, ${role}`}>
    <span className="employee-card-slot" aria-hidden="true" />
    <img className="employee-card-mark" src={mark} alt="" />
    <div className="employee-card-top">
      <span className="employee-card-photo" aria-hidden="true">{photo ? <img src={photo} alt="" /> : <BlobCanvas decorative color={agentColorHex(agent.color)} size={84} mood="idle" look={agentLook(agent)} label={agent.name} />}</span>
      <div className="employee-card-id">
        <h2>{onOpen ? <button type="button" onClick={onOpen} title={`Open ${agent.name}'s page`}>{agent.name}</button> : agent.name}</h2>
        <p title={role}>{role}</p>
        <StatusWord status={status} />
      </div>
    </div>
    <dl className="employee-card-facts">
      <div><dt>Runs on</dt><dd title={runsOn || undefined}>{runsOn || 'Not known yet'}</dd></div>
      <div><dt>Access</dt><dd title={access.detail}>{access.label}</dd></div>
      <div><dt>Project</dt><dd title={project}>{project}</dd></div>
    </dl>
  </section>
}

/** What the owner can do with this employee from their portrait. A missing action is a button that is not there. */
export interface EmployeeActions { onNewChat?: () => void; canNewChat?: boolean; onGiveTask?: () => void; onEdit?: () => void }

/** The Portrait theme's form (owner, 25 December 2026): the picture first and large, a ring for what they are doing. */
export function EmployeePortrait({ actions = {}, ...facts }: EmployeeFacts & { actions?: EmployeeActions }) {
  const { agent } = facts
  const { status, photo, runsOn, access, project, role } = factsOf(facts)
  const { onNewChat, canNewChat = true, onGiveTask, onEdit } = actions
  return <section className="employee-portrait" aria-label={`${agent.name}, ${role}`}>
    <span className="employee-portrait-light" aria-hidden="true" />
    <span className="employee-portrait-photo" data-status={status} aria-hidden="true">{photo ? <img src={photo} alt="" /> : <BlobCanvas decorative color={agentColorHex(agent.color)} size={128} mood="idle" look={agentLook(agent)} label={agent.name} />}</span>
    <h2 title={agent.name}>{agent.name}</h2>
    <p title={role}>{role}</p>
    <StatusWord status={status} />
    {(onNewChat || onGiveTask || onEdit) && <div className="employee-portrait-actions" role="group" aria-label={`Work with ${agent.name}`}>
      {onNewChat && <button type="button" disabled={!canNewChat} title={canNewChat ? `Start a new conversation with ${agent.name}` : 'This conversation is still empty, or a new one cannot start right now'} onClick={onNewChat}><MessageCirclePlus size={18} aria-hidden="true" />New chat</button>}
      {onGiveTask && <button type="button" title={`Write a task for ${agent.name}`} onClick={onGiveTask}><ListChecks size={18} aria-hidden="true" />Give a task</button>}
      {onEdit && <button type="button" title={`Open ${agent.name}'s page`} onClick={onEdit}><Pencil size={18} aria-hidden="true" />Edit</button>}
    </div>}
    <dl className="employee-portrait-facts">
      <div><dt>Runs on</dt><dd title={runsOn || undefined}>{runsOn || 'Not known yet'}</dd></div>
      <div><dt>Access</dt><dd title={access.detail}>{access.label}</dd></div>
      <div><dt>Project</dt><dd title={project}>{project}</dd></div>
    </dl>
  </section>
}

/** Seven columns, one per day: height is time worked, a red cap marks a day with a failed run. */
export function WeekStrip({ week }: { week: EmployeeWeek | 'failed' | null }) {
  const most = week && week !== 'failed' ? Math.max(...week.days.map((day) => day.ms), 1) : 1
  return <section className="employee-week" aria-labelledby="employee-week-title">
    <header><h3 id="employee-week-title">Last 7 days</h3><span>{week === 'failed' ? 'Could not be read' : week ? workTime(week.totalMs) : ''}</span></header>
    {week !== 'failed' && <ol aria-busy={week === null || undefined}>
      {week ? week.days.map((day) => <li key={day.key} className={day.today ? 'is-today' : undefined} title={dayLabel(day)}>
        <span className="sr-only">{dayLabel(day)}</span>
        <span className="employee-week-column" aria-hidden="true"><i data-failed={day.failed > 0 || undefined} data-empty={day.ms <= 0 || undefined} style={{ height: day.ms > 0 ? `${Math.max(8, Math.round((day.ms / most) * 100))}%` : undefined }} /></span>
        <small aria-hidden="true">{day.letter}</small>
      </li>) : Array.from({ length: 7 }, (_, index) => <li key={index} aria-hidden="true"><span className="employee-week-column"><i data-empty /></span><small>&nbsp;</small></li>)}
    </ol>}
  </section>
}

/** The employee and their week together, as the details panel shows them. The theme chooses the form. */
export function EmployeeSummary({ active, form = 'card', actions, ...facts }: EmployeeFacts & { active: boolean; form?: 'card' | 'portrait'; actions?: EmployeeActions }) {
  const busy = ['working', 'starting', 'waiting_permission'].includes(facts.session.state ?? '')
  // Reads again when a turn ends, not while one runs.
  const week = useEmployeeWeek(facts.agent.id, active, busy ? 'busy' : String(facts.session.turnId ?? facts.session.updatedAt ?? ''))
  return <>{form === 'portrait' ? <EmployeePortrait {...facts} actions={actions} /> : <EmployeeCard {...facts} />}<WeekStrip week={week} /></>
}
