// Team surfaces inside a conversation: delegation chips, relayed replies,
// side-conversation header, proposed plans, inline questions and @mentions.
import { usePeerIdentity } from './peerIdentity'
import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import { useDialogAccessibility, useDialogEntered } from './dialogFocus'
import { ArrowLeftRight, ArrowUpRight, Check, ChevronDown, ClipboardList, Hourglass, Hash, RotateCw, Send, X } from 'lucide-react'
import type { Agent, PermissionRequest, Project, UserQuestion } from '../types'
import { agentLook } from '../blob/look'
import { BlobCanvas } from '../blob/BlobCanvas'
import { agentColorHex } from './agentColor'
import { providerBrand } from './providerBrand'
import { projectMatches, sideTitle } from './teamSelectors'
import { useEntityNoun } from './vocabulary'
import { FileMentionOptions, type FileMatch } from './ProjectSearch'
import { ProjectIcon } from './ProjectIcon'
import { useThemePacks } from './themePacks'
import { QuestionStepper, stepperCanAsk } from './QuestionStepper'
import { limitResetTime, withLocalTimes } from './usageLimitSend'
import { forgetQuestionDraft, keepQuestionDraft, questionDraft } from './questionDrafts'

export function MiniBlob({ agent, name, size = 18 }: { agent: Agent | null | undefined; name: string; size?: number }) {
  const who = usePeerIdentity(agent, name)
  if (who.professional) return <>{who.logo(size)}</>
  return agent
    ? <BlobCanvas decorative color={agentColorHex(agent.color)} size={size} mood="idle" look={agentLook(agent)} label={name} />
    : <span className="team-chip-dot" aria-hidden="true">{name.slice(0, 1)}</span>
}

const accentOf = (agent: Agent | null | undefined) => agent ? { ['--chip-accent' as string]: agentColorHex(agent.color) } : undefined

/** "Messaged Codex" in the sender's conversation; opens the conversation between the two. */
export function DelegationChip({ peer, name, topic, failed, detail, text, onOpenConversation }: { peer: Agent | null | undefined; name: string; topic?: string; failed?: boolean; detail?: string; text?: string; onOpenConversation?: () => void }) {
  return <TeamChatChip kind="outgoing" peer={peer} name={name} topic={topic} failed={failed} text={text ?? detail} onOpenConversation={onOpenConversation} />
}

/** A relayed reply ("Message from Codex"); opens the conversation between the two. */
export function ReplyChip({ from, name, text, onOpenConversation }: { from: Agent | null | undefined; name: string; text?: string; onOpenConversation?: () => void }) {
  return <TeamChatChip kind="incoming" peer={from} name={name} text={text} onOpenConversation={onOpenConversation} />
}

/** A teammate is waiting for the owner's approval or answer. The chip only opens that teammate's request; it decides nothing. */
export function UpdateChip({ from, name: employee, kind, title, onOpenConversation }: { from: Agent | null | undefined; name: string; kind: 'approval' | 'question'; title?: string; onOpenConversation?: () => void }) {
  const name = usePeerIdentity(from, employee).name
  return <div className="team-chip-row">
    <button type="button" className="team-chip update" style={accentOf(from)} disabled={!onOpenConversation} aria-label={`${name} is waiting for you to ${kind === 'question' ? 'answer a question' : 'approve a request'}${title ? `: ${title}` : ''}. Open the request.`} onClick={onOpenConversation}>
      <span>{kind === 'question' ? 'Question' : 'Approval'}</span><MiniBlob agent={from} name={name} /><b>{name}</b>{title && <em className="team-chip-topic">{title}</em>}
      {onOpenConversation && <ArrowUpRight size={12} className="team-chip-caret" aria-hidden="true" />}
    </button>
  </div>
}

/** "Created Dex (Engineer) in crewspan": the new bot's face and colour, like a delegation chip. */
export function CreatedBotChip({ agent, name, detail, onOpen }: { agent: Agent | null | undefined; name: string; detail?: string; onOpen?: () => void }) {
  const noun = useEntityNoun()
  return <div className="team-chip-row">
    <button type="button" className="team-chip created" style={accentOf(agent)} disabled={!onOpen} aria-label={`Created ${noun} ${name}${detail ? `, ${detail}` : ''}${onOpen ? `. Open ${name}` : ''}`} onClick={onOpen}>
      <span>Created</span><MiniBlob agent={agent} name={name} /><b>{name}</b>{detail && <em className="team-chip-topic">{detail}</em>}
      {onOpen && <ArrowUpRight size={12} className="team-chip-caret" aria-hidden="true" />}
    </button>
  </div>
}

/** A delegation or relayed-reply chip: a link to the conversation between the two bots. The message shows on hover. */
function TeamChatChip({ kind, peer, name: employee, topic, failed, text, onOpenConversation }: {
  kind: 'outgoing' | 'incoming'
  peer: Agent | null | undefined
  name: string
  topic?: string
  failed?: boolean
  text?: string
  onOpenConversation?: () => void
}) {
  const who = usePeerIdentity(peer, employee)
  const name = who.name
  const body = typeof text === 'string' ? text.trim() : ''
  const label = kind === 'outgoing'
    ? failed
      ? `${name} could not start${body ? `: ${body}` : ''}`
      : `Messaged ${name}${topic ? ` about ${topic}` : ''}. Open the conversation`
    : `Message from ${name}. Open the conversation`
  return <div className="team-chip-row">
    <button type="button" className={`team-chip ${kind === 'incoming' ? 'incoming' : ''} ${failed ? 'failed' : ''}`} style={accentOf(peer)} disabled={!onOpenConversation}
      aria-label={label} title={body ? (body.length > 280 ? `${body.slice(0, 279)}…` : body) : undefined}
      onClick={onOpenConversation}>
      <span>{kind === 'incoming' ? who.professional ? 'Reply from' : 'Message from' : failed ? 'Could not reach' : who.professional ? 'Subagent' : 'Messaged'}</span><MiniBlob agent={peer} name={name} /><b>{name}</b>{topic && !failed && <em className="team-chip-topic">{topic}</em>}
      {onOpenConversation && <ArrowUpRight size={12} className="team-chip-caret" aria-hidden="true" />}
    </button>
  </div>
}

/**
 * Choose which blob continues this conversation. The daemon only drafts the message; nothing is sent.
 * `limitedProvider` is set when a usage limit stopped the conversation. The limit belongs to the source employee's
 * account, so everyone on another coding agent, or on another account of the same one, is listed first.
 */
export function HandoffDialog({ agents, sourceAgentId, busy, error, onPick, onClose, providerOf, limitedProvider }: {
  agents: readonly Agent[]
  sourceAgentId: string | null
  busy: boolean
  error: string | null
  onPick: (agent: Agent) => void
  onClose: () => void
  providerOf?: (agent: Agent) => string | null
  limitedProvider?: string | null
}) {
  const entered = useDialogEntered()
  const noun = useEntityNoun()
  const { ref, close } = useDialogAccessibility(onClose, () => !busy)
  // No account means the coding agent's own default one.
  const limitedAccount = agents.find((agent) => agent.id === sourceAgentId)?.accountId || null
  const sameProvider = (agent: Agent) => !!limitedProvider && providerOf?.(agent) === limitedProvider
  const sameLimit = (agent: Agent) => sameProvider(agent) && (agent.accountId || null) === limitedAccount
  const choices = agents.filter((agent) => !agent.archived && !agent.hidden && agent.id !== sourceAgentId)
    .map((agent, index) => ({ agent, index })).sort((a, b) => Number(sameLimit(a.agent)) - Number(sameLimit(b.agent)) || a.index - b.index).map(({ agent }) => agent)
  const limitedName = limitedProvider ? providerBrand(limitedProvider).name : null
  const otherAccount = choices.some((agent) => sameProvider(agent) && !sameLimit(agent))
  return <div className={`sheet-backdrop blob-dialog-backdrop ${entered ? 'is-entered' : ''}`}>
    <section ref={ref} className="blob-dialog handoff-dialog" role="dialog" aria-modal="true" aria-labelledby="handoff-title" tabIndex={-1}>
      <h2 id="handoff-title">Continue in another {noun}</h2>
      <p>{limitedName ? `${limitedName} reached its usage limit. Pick an ${noun} on another coding agent${otherAccount ? ' or account' : ''} to pick this up. ` : 'Pick who should pick this up. '}Retinue puts a short summary and the latest messages in their composer. Nothing is sent until you send it.</p>
      {choices.length === 0 && <p className="blob-muted">There is no other {noun} to hand this to.</p>}
      <ul className="handoff-list">
        {choices.map((agent, index) => {
          const provider = providerOf?.(agent) ?? null
          const detail = [agent.role?.trim(), provider ? providerBrand(provider).name : null, sameLimit(agent) ? 'same limit' : sameProvider(agent) ? 'another account' : null].filter(Boolean).join(' · ')
          return <li key={agent.id}>
            <button type="button" className="handoff-choice" data-dialog-initial-focus={index === 0 ? '' : undefined} disabled={busy} onClick={() => onPick(agent)}>
              <MiniBlob agent={agent} name={agent.name} size={26} />
              <span><strong>{agent.name}</strong>{detail ? <small>{detail}</small> : null}</span>
            </button>
          </li>
        })}
      </ul>
      {error && <p className="schedules-problem" role="alert">{error}</p>}
      <div className="blob-dialog-actions"><button type="button" className="secondary-button" disabled={busy} onClick={close}>Cancel</button></div>
    </section>
  </div>
}

/** A hairline divider where the provider's context changed (compaction, fresh session or restart). `lost` means the agent can no longer see earlier turns. */
export function ContextResetDivider({ id, text, lost }: { id?: string; text: string; lost?: boolean }) {
  return <div id={id} className={`context-divider${lost ? ' lost' : ''}`} role="separator" aria-label={text}><span>{text}</span></div>
}

/** Owner, 14 December 2026: status notes and recovered errors folded into one thin divider that opens to show them. */
export function NoticeRunDivider({ label, open, errors, onToggle }: { label: string; open: boolean; errors: boolean; onToggle: () => void }) {
  return <div className={`context-divider notice-run${errors ? ' has-errors' : ''}`} role="separator" aria-label={label}>
    <button type="button" className="notice-run-toggle" aria-expanded={open} onClick={onToggle}>
      <span>{label}</span><span className="notice-run-action">{open ? 'Hide' : 'Show'}<ChevronDown size={12} aria-hidden="true" /></span>
    </button>
  </div>
}

/** The daemon's automatic-retry decision: scheduled (cancellable), declined or cancelled. */
export function AutoRetryNotice({ id, text, status, onCancel }: { id?: string; text: string; status: string; onCancel?: () => void }) {
  return <div id={id} className={`team-chip-row auto-retry ${status}`} role="status">
    <span className="team-notice"><RotateCw size={11} aria-hidden="true" />{text}{status === 'scheduled' && onCancel && <button type="button" className="queue-link auto-retry-cancel" onClick={onCancel}>Cancel</button>}</span>
  </div>
}

/** The record of a usage limit in the transcript. While the conversation waits, the line above the message box shows the
 *  time, the countdown and the switch (LimitLine.tsx), and this record stays out of the way (conversation.ts). */
export function UsageLimitNotice({ id, text, resetAt, guessed }: { id?: string; text: string; resetAt?: unknown; guessed?: unknown }) {
  // A guessed time is only when Retinue looks again, so it is never given as the reset.
  const reset = typeof resetAt === 'string' && guessed !== true ? Date.parse(resetAt) : NaN
  const at = Number.isFinite(reset) ? limitResetTime(resetAt as string) : null
  return <div id={id} className="team-chip-row usage-limit">
    <span className="team-notice"><Hourglass size={12} aria-hidden="true" />{at ? `Usage limit reached. It ${reset > Date.now() ? 'resets' : 'reset'} at ${at}.` : withLocalTimes(text)}</span>
  </div>
}

/** Work a finished turn left running, in words: never the command line an older daemon put in the notice. */
export function backgroundWorkText(meta: unknown, text: string): string {
  const steps = (meta as { steps?: unknown } | null)?.steps
  const count = Array.isArray(steps) ? steps.length : typeof steps === 'number' ? steps : Number(/while (\d+) steps? w/.exec(text)?.[1] ?? 0)
  if ((meta as { state?: unknown } | null)?.state === 'done') return 'The background steps finished.'
  return count > 0 ? `${count} ${count === 1 ? 'step was' : 'steps were'} still running when this turn ended.` : withLocalTimes(text)
}

/** Header for a side conversation between two blobs: a centred pill with both blobs and its topic. */
export function SideConversationHeader({ peer, peerName: peerEmployee, target, targetName: targetEmployee, topic, permission }: { peer: Agent | null | undefined; peerName: string; target: Agent | null | undefined; targetName: string; topic?: string | null;  permission?: ReactNode }) {
  const peerName = usePeerIdentity(peer, peerEmployee).name
  const targetName = usePeerIdentity(target, targetEmployee).name
  return <div className="side-header" aria-label={`Side conversation between ${peerName} and ${targetName}${topic ? `: ${topic}` : ''}`}>
    <span className="side-header-pill">
      <span className="side-header-pair"><MiniBlob agent={peer} name={peerName} size={20} /><b style={accentOf(peer)}>{peerName}</b><ArrowLeftRight size={13} aria-hidden="true" /><MiniBlob agent={target} name={targetName} size={20} /><b style={accentOf(target)}>{targetName}</b></span>
      {topic && <span className="side-header-topic" title={topic}>{topic}</span>}
    </span>
    {permission}
  </div>
}

/** `#` in the composer names a project (owner decision, 1 November 2026). What a
 * bot should work on is a project, not a side conversation: the tag vocabulary
 * already existed for routing and had no way to be typed. Until that date this
 * slot held `ConversationPicker`, which listed side conversations; a message's
 * own menu still restores `conversationRefs`, so nothing was lost. */
export function ProjectPicker({ projects, query, activeIndex, onPick, onHover }: { projects: readonly Project[]; query: string; activeIndex: number; onPick: (project: Project) => void; onHover: (index: number) => void }) {
  const matches = projectMatches(projects, query)
  if (!matches.length) return null
  return <div className="mention-picker conversation-picker" role="listbox" aria-label="Which project this is for">
    <div className="mention-picker-heading"><Hash size={12} aria-hidden="true" />Project</div>
    {matches.map((project, index) => <button key={project.id} type="button" role="option" aria-selected={index === activeIndex} className={`mention-option side-option ${index === activeIndex ? 'active' : ''}`} onMouseDown={(event) => { event.preventDefault(); onPick(project) }} onMouseEnter={() => onHover(index)}>
      <span className="project-option-icon" aria-hidden="true"><ProjectIcon project={project} size={14} /></span><span className="discover-name"><strong>{project.name}</strong><small>{project.tags?.length ? project.tags.join(', ') : project.path ?? 'No folder'}</small></span>
    </button>)}
  </div>
}

export { sideTitle }

export function PlanCard({ text, renderText, canApprove, onApprove, onRevise, steps = [], progress = [] }: { text: string; renderText: (text: string) => ReactNode; canApprove: boolean; onApprove: () => void; onRevise: () => void; steps?: readonly string[]; progress?: readonly number[] }) {
  const done = progress.filter(Boolean).length
  // Once the bot has carried out some steps the plan reads as a checklist.
  const checklist = steps.length > 0 && done > 0
  return <article className="plan-card" aria-label="Proposed plan">
    <header><ClipboardList size={15} aria-hidden="true" /><strong>Proposed plan</strong>{checklist && <span className="plan-card-count" aria-label={done + ' of ' + steps.length + ' steps done'}>{done} / {steps.length}</span>}</header>
    {checklist && <i className="plan-card-meter" aria-hidden="true"><b style={{ width: Math.round((done / steps.length) * 100) + '%' }} /></i>}
    {checklist
      ? <ol className="plan-card-steps">{steps.map((step, index) => <li key={index} className={progress[index] ? 'done' : ''}><span className="plan-card-tick" aria-hidden="true">{progress[index] ? <Check size={11} /> : null}</span><span>{step}</span><span className="sr-only">{progress[index] ? ', done' : ', not done yet'}</span></li>)}</ol>
      : <div className="plan-card-body">{renderText(text)}</div>}
    {canApprove && <footer>
      <button type="button" className="secondary-button small" onClick={onRevise}>Keep planning</button>
      <button type="button" className="primary-button small" onClick={onApprove}><Check size={14} aria-hidden="true" />Approve &amp; build</button>
    </footer>}
  </article>
}

/** Inline structured questions: lettered options plus a free-text answer. */
export function QuestionCard({ request, onAnswer, onDismiss }: { request: PermissionRequest; onAnswer: (answers: Record<string, string[]>) => Promise<unknown> | void; onDismiss: () => void }) {
  const questions = (request.questions ?? []).filter((question): question is UserQuestion => !!question && typeof question.question === 'string')
  // What was chosen and typed outlives the card (questionDrafts.ts).
  const [answers, setAnswers] = useState<Record<string, string[]>>(() => questionDraft(request.id).answers ?? {})
  const [other, setOther] = useState<Record<string, string>>(() => questionDraft(request.id).other ?? {})
  const [sending, setSending] = useState(false)
  const dismiss = () => { forgetQuestionDraft(request.id); onDismiss() }
  const rootRef = useRef<HTMLElement>(null)
  useEffect(() => { rootRef.current?.querySelector<HTMLButtonElement>('.question-option')?.focus({ preventScroll: true }) }, [request.id])
  const { active: themed } = useThemePacks()
  const single = questions.length === 1 && !questions[0].multiSelect
  if (themed && stepperCanAsk(questions)) return <QuestionStepper requestId={request.id} questions={questions} title={request.title} onAnswer={onAnswer} onDismiss={dismiss} />
  const submit = async (next: Record<string, string[]>) => {
    if (sending) return
    setSending(true)
    // The window reports an answer that did not arrive as false; those words are still needed.
    try { if (await onAnswer(next) !== false) forgetQuestionDraft(request.id) } finally { setSending(false) }
  }
  const choose = (question: UserQuestion, label: string) => {
    const current = answers[question.id] ?? []
    const value = question.multiSelect ? (current.includes(label) ? current.filter((item) => item !== label) : [...current, label]) : [label]
    const next = { ...answers, [question.id]: value }
    setAnswers(next)
    keepQuestionDraft(request.id, { answers: next })
    // A note typed first goes with the choice: "Option B, but keep the old name".
    if (single) { const note = (other[question.id] ?? '').trim(); void submit(note ? { ...next, [question.id]: [...value, note] } : next) }
  }
  const write = (question: UserQuestion, text: string) => {
    const next = { ...other, [question.id]: text }
    setOther(next)
    keepQuestionDraft(request.id, { other: next })
  }
  // One answer is enough to send; the agent decides what was left open, as with the one-at-a-time card a theme draws.
  const given = questions.filter((question) => (answers[question.id]?.length ?? 0) > 0 || (other[question.id] ?? '').trim()).length
  const finalAnswers = () => Object.fromEntries(questions.map((question) => [question.id, (other[question.id] ?? '').trim() ? [...(answers[question.id] ?? []), other[question.id].trim()] : answers[question.id] ?? []]))
  // The letter shown on a choice picks it, and so does its number, in the question that has the focus.
  const pickByKey = (event: KeyboardEvent<HTMLElement>) => {
    if (sending || event.ctrlKey || event.metaKey || event.altKey || event.key.length !== 1 || (event.target as Element).closest('input')) return
    const at = /[1-9]/.test(event.key) ? Number(event.key) - 1 : event.key.toUpperCase().charCodeAt(0) - 65
    const blocks = [...(rootRef.current?.querySelectorAll('.question-block') ?? [])]
    const question = questions[Math.max(0, blocks.findIndex((block) => block.contains(event.target as Node)))]
    const option = question?.options[at]
    if (!option) return
    event.preventDefault()
    choose(question, option.label)
  }
  return <article ref={rootRef} className="question-card" aria-label={request.title ?? 'Question'} aria-busy={sending || undefined} onKeyDown={pickByKey}>
    <button type="button" className="icon-button tiny question-dismiss" aria-label="Dismiss question" disabled={sending} onClick={dismiss}><X size={14} /></button>
    {questions.map((question) => <fieldset key={question.id} className="question-block" disabled={sending}>
      <legend>{question.question}</legend>
      {question.header && question.header !== question.question && <span className="question-header">{question.header}</span>}
      {question.multiSelect && <span className="question-header">Choose any</span>}
      <div className="question-options" role={question.multiSelect ? 'group' : 'radiogroup'} aria-label={question.question}>
        {question.options.map((option, index) => {
          const selected = (answers[question.id] ?? []).includes(option.label)
          return <button key={option.label} type="button" role={question.multiSelect ? 'checkbox' : 'radio'} aria-checked={selected} className={`question-option ${selected ? 'selected' : ''}`} onClick={() => choose(question, option.label)}>
            <kbd>{String.fromCharCode(65 + index)}</kbd>
            <span><strong>{option.label}</strong>{option.description && <small>{option.description}</small>}</span>
          </button>
        })}
      </div>
      {question.allowOther !== false && <form className="question-other" onSubmit={(event) => { event.preventDefault(); const text = (other[question.id] ?? '').trim(); if (!text) return; if (single) void submit({ [question.id]: [text] }) }}>
        <input dir="auto" value={other[question.id] ?? ''} placeholder={single && question.options.length > 0 ? 'Your own answer, or a note to go with a choice' : 'Type your own answer'} aria-label={`Your own answer to: ${question.question}`} onChange={(event) => write(question, event.target.value)} />
        {single && <button type="submit" className="icon-button tiny" aria-label="Send answer" disabled={!(other[question.id] ?? '').trim()}><Send size={14} /></button>}
      </form>}
    </fieldset>)}
    {!single && <footer>{given > 0 && given < questions.length && <span className="question-rest" role="status">The agent decides the rest</span>}<button type="button" className="primary-button small" disabled={!given || sending} onClick={() => void submit(finalAnswers())}>{questions.length === 1 ? 'Send answer' : 'Send answers'}</button></footer>}
  </article>
}

/** Autocomplete for @mentions in the composer. */
export function MentionPicker({ agents, query, activeIndex, onPick, onHover, files = [], onPickFile }: { agents: Agent[]; query: string; activeIndex: number; onPick: (agent: Agent) => void; onHover: (index: number) => void; files?: readonly FileMatch[]; onPickFile?: (file: FileMatch) => void }) {
  const matches = useMemo(() => mentionMatches(agents, query), [agents, query])
  const noun = useEntityNoun()
  if (!matches.length && !files.length) return null
  return <div className="mention-picker" role="listbox" aria-label={files.length ? `Mention an ${noun} or a file` : `Mention an ${noun}`}>
    {matches.map((agent, index) => <button key={agent.id} type="button" role="option" aria-selected={index === activeIndex} className={`mention-option ${index === activeIndex ? 'active' : ''}`} onMouseDown={(event) => { event.preventDefault(); onPick(agent) }} onMouseEnter={() => onHover(index)}>
      <MiniBlob agent={agent} name={agent.name} size={22} />
      <strong>{agent.name}</strong>
      {agent.role && <span className="role-chip">{agent.role}</span>}
    </button>)}
    {onPickFile && <FileMentionOptions files={files} firstIndex={matches.length} activeIndex={activeIndex} onPick={onPickFile} onHover={onHover} />}
  </div>
}

export function mentionMatches(agents: Agent[], query: string) {
  const needle = query.trim().toLowerCase()
  return agents.filter((agent) => !agent.archived && !agent.parentAgentId && (!needle || agent.name.toLowerCase().includes(needle) || (agent.role ?? '').toLowerCase().includes(needle))).slice(0, 6)
}
