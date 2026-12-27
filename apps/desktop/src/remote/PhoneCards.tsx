// What the phone shows above its composer: a question from an employee, a request it may not answer, and the running
// turn. Answering goes through `permission.reply`, and a CEO's proposal through `proposal.decide`; the host allows both
// for "Chat and approve" devices only while approvals from devices are on, and every other device is told where to
// answer (docs/remote/THREAT_MODEL.md, T2 and T5). Discarding a task's work is never offered here (section 14.1).
import { useState } from 'react'
import { MessageCircleQuestion, RotateCw, ShieldAlert, Square } from 'lucide-react'
import type { Agent, ChatMessage, PermissionRequest, Session, UserQuestion } from '../types'
import type { RemoteTier } from './remoteContract'
import { sessionSteps } from '../ui/CompanionTeam'
import { openSafeLink } from '../ui/openSafeLink'
import { providerBrand } from '../ui/providerBrand'
import { SafeMarkdown } from '../ui/SafeMarkdown'
import { elapsedLabel } from '../ui/taskModel'
import { useClock } from '../ui/useClock'
import { workingSince } from '../ui/workTimer'

const questionsOf = (card: PermissionRequest) => (card.questions ?? []).filter((item): item is UserQuestion => !!item && typeof item.question === 'string')

/** Where to answer when this device may not. */
export function answerElsewhere(tier: RemoteTier, hostName: string): string {
  return tier === 'operator' ? `Answering from devices is off on ${hostName}. Answer it there.` : `Answer it on ${hostName}. To answer from here, give this device “Chat and approve” in Settings › Remote.`
}

/** `note` replaces the answer controls: the question can be read, and the note says where to answer it. */
export function PhoneQuestion({ card, name, note, onAnswer }: { card: PermissionRequest; name: string; note: string | null; onAnswer: (answers: Record<string, string[]> | null) => Promise<void> }) {
  const questions = questionsOf(card)
  const [picked, setPicked] = useState<Record<string, string[]>>({})
  const [typed, setTyped] = useState<Record<string, string>>({})
  const [sending, setSending] = useState(false)
  const answers = Object.fromEntries(questions.map((item) => { const own = (typed[item.id] ?? '').trim(); return [item.id, own ? [...(item.multiSelect ? picked[item.id] ?? [] : []), own] : picked[item.id] ?? []] }))
  const given = questions.filter((item) => answers[item.id].length > 0).length
  const send = async (value: Record<string, string[]> | null) => { if (sending) return; setSending(true); try { await onAnswer(value) } finally { setSending(false) } }
  const choose = (item: UserQuestion, label: string) => {
    setTyped((now) => ({ ...now, [item.id]: '' }))
    setPicked((now) => { const before = now[item.id] ?? []; return { ...now, [item.id]: item.multiSelect ? before.includes(label) ? before.filter((one) => one !== label) : [...before, label] : [label] } })
  }
  return <section className="rm-question" aria-label={`Question from ${name}`} aria-busy={sending || undefined}>
    <header><MessageCircleQuestion size={18} aria-hidden="true" /><strong>{name} asked a question</strong></header>
    {!questions.length && <p>{card.title ?? 'Open it on the computer to read it.'}</p>}
    {questions.map((item) => <fieldset key={item.id} disabled={sending}>
      <legend>{item.question}</legend>
      {item.options.length > 0 && (note
        ? <ul>{item.options.map((option) => <li key={option.label}>{option.label}</li>)}</ul>
        : <div className="rm-question-options" role={item.multiSelect ? 'group' : 'radiogroup'} aria-label={item.question}>{item.options.map((option) => { const on = (picked[item.id] ?? []).includes(option.label); return <button key={option.label} type="button" role={item.multiSelect ? 'checkbox' : 'radio'} aria-checked={on} onClick={() => choose(item, option.label)}><strong>{option.label}</strong>{option.description && <small>{option.description}</small>}</button> })}</div>)}
      {!note && item.allowOther !== false && <input dir="auto" value={typed[item.id] ?? ''} placeholder="Or type your own answer" aria-label={`Your own answer to: ${item.question}`} onChange={(event) => { const value = event.target.value; setTyped((now) => ({ ...now, [item.id]: value })); if (value.trim() && !item.multiSelect) setPicked((now) => ({ ...now, [item.id]: [] })) }} />}
    </fieldset>)}
    {note ? <p className="rm-question-note">{note}</p>
      : <footer>{given > 0 && given < questions.length && <span className="rm-question-note" role="status">The agent decides the rest</span>}<button type="button" className="rm-secondary" disabled={sending} onClick={() => void send(null)}>Dismiss</button><button type="button" className="rm-primary" disabled={!given || sending} onClick={() => void send(answers)}>{sending ? 'Sending…' : 'Send answer'}</button></footer>}
  </section>
}

const said = (value: unknown) => typeof value === 'string' ? value.trim() : ''

const PERMISSION_WORD: Record<string, string> = { auto: 'Auto-approve', ask: 'Ask first' }
const FIELD_WORD: Record<string, string> = { name: 'New name', description: 'What it is for', role: 'Role', instructions: 'Instructions', model: 'Model', thinking: 'Effort', approvalMode: 'Permission', tags: 'Tags', look: 'Look' }

/** One field of a proposal in words; a value this cannot word is written as it came, never left out. */
function field(key: string, value: unknown): string {
  const label = FIELD_WORD[key] ?? key
  if (Array.isArray(value)) return `${label}: ${value.join(', ') || 'none'}`
  if (key === 'look') return `${label}: ${said((value as { shape?: unknown } | null)?.shape) || 'the default look'}`
  if (typeof value === 'string' || value === null) {
    const text = said(value)
    return `${label}:${key === 'instructions' && text ? '\n' : ' '}${key === 'approvalMode' ? PERMISSION_WORD[text] ?? text : text || (key === 'model' || key === 'thinking' ? 'the coding agent’s own' : 'empty')}`
  }
  return `${label}: ${JSON.stringify(value)}`
}

const fields = (payload: Record<string, unknown>, keys: readonly string[]) => keys.filter((key) => said(payload[key]) || (Array.isArray(payload[key]) && (payload[key] as unknown[]).length > 0) || (key === 'look' && !!payload[key])).map((key) => field(key, payload[key]))

/**
 * A card this device could answer, with the words to show, or null when it waits for the computer. A CEO's proposal runs
 * as it stands when approved, so the phone states every kind in full and offers no editing (owner, 26 December 2026; two
 * days earlier it took only the short ones). What needs a folder or a project chosen first can be read and turned down
 * here. Two still wait for the computer: a permanent deletion (`agent_call`), which no device may make, and a kind this
 * version does not know, because it could not say what is approved.
 */
export function phoneRequest(card: PermissionRequest, agents: readonly Pick<Agent, 'id' | 'name'>[] = []): PermissionRequest | null {
  if (card.kind !== 'proposal') return card
  const payload = (card.proposal?.payload ?? {}) as Record<string, unknown>
  const says = (...lines: (string | false | null | undefined)[]): PermissionRequest => ({ ...card, detail: lines.filter(Boolean).join('\n') })
  const first = (what: string, ...lines: (string | false)[]): PermissionRequest => ({ ...says(...lines, `${what} on the computer first. Here you can only reject it.`), choices: (card.choices ?? []).filter((choice) => choice !== 'approve') })
  switch (card.proposal?.kind) {
    case 'merge': case 'permission': return card
    case 'hire': return says(said(card.detail), said(payload.model) && `Model: ${said(payload.model)}`, said(payload.firstTask) && `First task: ${said(payload.firstTask)}`)
    case 'group': {
      if (payload.action === 'archive') return says(said(card.detail), 'The thread and every member’s own conversation stay. Nobody can post in it again.')
      if (payload.action === 'remove_member') return says(said(card.detail), said(payload.mode) === 'stop' ? 'Their running group turn stops.' : 'A running group turn finishes first.')
      if (payload.action !== 'create') return card
      const members = (Array.isArray(payload.memberIds) ? payload.memberIds : []).map((id) => (agents.find((agent) => agent.id === id)?.name ?? 'An employee') + (id === payload.leadId ? ' (lead)' : ''))
      const who = `Members: ${members.join(', ') || 'nobody yet'}`
      return said(payload.projectId) ? says(`Project: ${said(payload.projectName) || 'the one named'}`, who) : first('Choose its project', who)
    }
    case 'task': {
      if (payload.action === 'open') return says(`Conversation: ${said(payload.title) || said(payload.conversation)}`)
      if (payload.action === 'issue') return says(`Title: ${said(payload.title)}`, said(payload.body), 'It is posted to GitHub with the computer’s sign-in, exactly as shown.')
      if (payload.action) return null
      return says(said(payload.brief), said(payload.doneGoal) && `Done when: ${said(payload.doneGoal)}`, said(payload.reportBack) && `Report back: ${said(payload.reportBack)}`, said(payload.projectName) && `Project: ${said(payload.projectName)}`, said(payload.topic) && `Topic: ${said(payload.topic)}`)
    }
    case 'bot': case 'project': {
      if (payload.action === 'update') return says(`${card.proposal.kind === 'bot' ? 'Employee' : 'Project'}: ${said(payload.targetName) || 'the one named'}`, ...Object.entries(payload).filter(([key]) => !['action', 'blob', 'project', 'targetName'].includes(key)).map(([key, value]) => field(key, value)))
      if (payload.action) return null
      if (card.proposal.kind === 'bot') return says(...fields(payload, ['role', 'description']), said(payload.provider) && `Coding agent: ${providerBrand(said(payload.provider)).name}`, said(payload.project) && `Project: ${said(payload.projectName) || said(payload.project)}`, ...fields(payload, ['model', 'thinking', 'approvalMode', 'tags', 'look', 'instructions']))
      const folder = said((payload.folder as { path?: unknown } | null | undefined)?.path)
      return folder ? says(said(payload.description), `Folder: ${folder}`, ...fields(payload, ['tags'])) : first('Choose its folder', said(payload.description), ...fields(payload, ['tags']))
    }
    case 'playbook': return says(said(payload.reason), 'The whole new text:', said(payload.text))
    case 'profile': return says(`About: ${[said(payload.category), said(payload.key)].filter(Boolean).join(' · ')}`, payload.op === 'forget' ? 'It is forgotten.' : `New value: ${said(payload.value)}`)
    default: return null
  }
}

const FIRST_LINES = 6

/** The lines a waiting edit takes away and adds: the first of them, and the rest behind a tap (owner, 26 December 2026). */
export function PhoneChange({ text }: { text: string }) {
  const [open, setOpen] = useState(false)
  const lines = text.split('\n')
  // A tap that shows two more lines is not worth the row it takes.
  const more = lines.length > FIRST_LINES + 2 ? lines.length - FIRST_LINES : 0
  return <div className="rm-change">
    <pre className="diff permission-step-diff" tabIndex={0} aria-label="The change waiting for approval">{(more && !open ? lines.slice(0, FIRST_LINES) : lines).map((line, index) => {
      const file = /^@@ (?!-\d)(.+)$/.exec(line)?.[1]
      return <span key={index} className={file ? 'diff-head' : line.startsWith('@@') ? 'diff-hunk' : line.startsWith('+') ? 'diff-added' : line.startsWith('-') ? 'diff-removed' : undefined}>{file ?? (line === '@@' ? '…' : line || ' ')}</span>
    })}</pre>
    {more > 0 && <button type="button" className="rm-change-more" aria-expanded={open} onClick={() => setOpen((now) => !now)}>{open ? 'Show less' : `Show ${more} more lines`}</button>}
  </div>
}

/** A request this device may read but not answer: what it is for, then where to answer it. */
export function LockedRequest({ card, name, note }: { card: PermissionRequest; name: string; note: string }) {
  const command = typeof card.command === 'string' && card.command.trim() ? card.command.trim() : null
  const detail = [card.detail, card.description].find((value): value is string => typeof value === 'string' && !!value.trim())
  return <div className="rm-approval locked" role="status">
    <ShieldAlert size={18} aria-hidden="true" />
    <div><strong>{card.title ? `${name} ${card.kind === 'proposal' ? 'proposes' : 'is asking permission'}: ${card.title}` : `${name} is asking permission${card.tool ? ` to use ${card.tool}` : ''}`}</strong>{command && <code>{command}</code>}{detail && <p>{detail}</p>}<small>{note}</small></div>
  </div>
}

/** What the running turn is doing, as far as the host tells a device, how long it has taken, and a Stop. */
export function WorkingLine({ session, onStop }: { session: Session; onStop: (() => Promise<void>) | null }) {
  const now = useClock(15_000)
  const [stopping, setStopping] = useState(false)
  const note = session.workingNote?.text?.trim()
  // The host replaces a tool's real title with "Tool" for a device that may not see tool output.
  const step = sessionSteps(session).filter((item) => item.running).at(-1)?.title
  const line = ['Working', note || (step && step !== 'Tool' ? step : null), elapsedLabel(workingSince(session), null, now)].filter(Boolean).join(' · ')
  return <div className="rm-working" role="status"><i aria-hidden="true" /><span>{stopping || session.state === 'cancelling' ? 'Stopping…' : line}</span>
    {onStop && <button type="button" disabled={stopping || session.state === 'cancelling'} onClick={() => { setStopping(true); void onStop().finally(() => setStopping(false)) }}><Square size={13} aria-hidden="true" />Stop</button>}
  </div>
}

/** A restart cut this work off (`InterruptedStrip` on the computer). The host clears it once the work goes on. */
export function InterruptedLine({ onContinue }: { onContinue: (() => Promise<void>) | null }) {
  const [busy, setBusy] = useState(false)
  return <div className="rm-working rm-interrupted" role="status"><span>Retinue restarted before this work was finished.</span>
    {onContinue && <button type="button" disabled={busy} onClick={() => { setBusy(true); void onContinue().finally(() => setBusy(false)) }}><RotateCw size={14} aria-hidden="true" />{busy ? 'Continuing…' : 'Continue'}</button>}
  </div>
}

/** A teammate's message is a line that opens its words; only the owner's own messages sit on the right. */
export function PhoneMessage({ message, hostName }: { message: ChatMessage; hostName: string }) {
  const text = String(message.content)
  const cut = message.contentTruncated === true && <span className="rm-cut"> … The rest is on {hostName}.</span>
  const kind = String(message.meta?.kind ?? '')
  if (['blob_message', 'blob_reply', 'blob_update', 'group_turn'].includes(kind)) {
    const from = typeof message.meta?.fromName === 'string' && message.meta.fromName.trim() ? message.meta.fromName.trim() : 'a teammate'
    return <details className="rm-peer"><summary>{kind === 'blob_update' ? `${from} is waiting for you` : kind === 'group_turn' ? 'From a group conversation' : `Message from ${from}`}</summary><div className="rm-msg assistant"><SafeMarkdown text={text} onOpenLink={(url) => void openSafeLink(url)} />{cut}</div></details>
  }
  if (message.role === 'user') return <p className="rm-msg user">{text}{cut}</p>
  return <div className="rm-msg assistant"><SafeMarkdown text={text} onOpenLink={(url) => void openSafeLink(url)} />{cut}</div>
}
