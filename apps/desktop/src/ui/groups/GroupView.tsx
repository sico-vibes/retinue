// A group's page (owner, 14 December 2026; built from the preview mock, /groups-mock.html). The thread holds the owner's
// messages, each member's final reply and the daemon's system lines. Steps and thinking stay in each member's own
// conversation, opened from "See how X worked". The daemon decides who answers; the composer only shows who will.
import { Fragment, memo, useCallback, useEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from 'react'
import { createPortal } from 'react-dom'
import { Archive, ArrowDown, ArrowUp, AtSign, BookOpen, Check, CornerDownRight, FolderGit2, Hash, Megaphone, MoreHorizontal, Pencil, Plus, Star, UserPlus, X } from 'lucide-react'
import { BlobCanvas } from '../../blob/BlobCanvas'
import { agentLook } from '../../blob/look'
import { agentColorHex } from '../agentColor'
import { SafeMarkdown } from '../SafeMarkdown'
import { useDialogAccessibility } from '../dialogFocus'
import { rpcFailure } from '../../executionContract'
import type { Agent, Project, Session } from '../../types'
import { formatDay, formatTime } from '../clock'
import { workingLine } from '../doingNow'
import { MESSAGE_REACTIONS, MessageActions, messageExcerpt } from '../MessageActions'
import { Button } from '../parts'
import { ToneNote } from '../ToneNote'
import { WorkingMark } from '../WorkingMark'
import { workingSince } from '../workTimer'
import { audienceFor, doingAfterName, mentionRanges, presenceOf, reactionPills, receiptLine, retryText, type Audience, type GroupMember, type GroupMessage, type GroupSummary } from './groupTypes'
import { useGroupThread } from './useGroups'
import './groups.css'

export function Face({ agent, size = 24, ring, mood = 'idle' }: { agent: Agent | undefined; size?: number; ring?: boolean; mood?: 'idle' | 'working' }) {
  if (!agent) return <span className={`group-face empty${ring ? ' ring' : ''}`} style={{ width: size, height: size }} aria-hidden="true" />
  return <span className={`group-face${ring ? ' ring' : ''}`} style={{ width: size, height: size }}><BlobCanvas decorative color={agentColorHex(agent.color)} size={size} mini mood={mood} look={agentLook(agent)} label={agent.name} /></span>
}

/** The lead's star, in the lead's own colour: the one coloured mark beside a name. */
function LeadStar({ agent, size, className }: { agent: Agent | undefined; size: number; className?: string }) {
  return <Star className={className} size={size} fill="currentColor" style={agent ? { color: agentColorHex(agent.color) } : undefined} aria-label="Lead" />
}

export function Faces({ members, agents, max = 4 }: { members: GroupMember[]; agents: Agent[]; max?: number }) {
  return <span className="group-faces">{members.slice(0, max).map((member) => <span key={member.agentId} className="group-faces-item"><Face agent={agents.find((agent) => agent.id === member.agentId)} size={20} ring />{member.lead && <LeadStar agent={agents.find((agent) => agent.id === member.agentId)} size={9} className="group-lead-star" />}</span>)}{members.length > max && <span className="group-faces-more">+{members.length - max}</span>}</span>
}

function audienceLabel(audience: Audience, nameOf: (id: string) => string) {
  if (audience.kind === 'everyone') {
    const extra = [...(audience.outsiders ?? []).map((id) => `${nameOf(id)} not in this group`), ...(audience.unknown?.length ? [`no employee named ${audience.unknown.join(', ')}`] : [])]
    return <><Megaphone size={12} />Sends to {audience.ids.length} employees, at most 4 at once{extra.length ? ` · ${extra.join(' · ')}` : ''}</>
  }
  if (audience.kind === 'nolead') return <><Star size={12} />No lead: mention someone, or choose a lead</>
  if (audience.kind === 'lead') return <><Star size={12} />Goes to {nameOf(audience.ids[0]!)}, the lead</>
  const parts: string[] = []
  if (audience.outsiders.length) parts.push(`${audience.outsiders.map(nameOf).join(', ')} not in this group`)
  if (audience.unknown.length) parts.push(`no employee named ${audience.unknown.join(', ')}`)
  if (audience.archived?.length) parts.push(`${audience.archived.map(nameOf).join(', ')} ${audience.archived.length === 1 ? 'is' : 'are'} archived and can't reply`)
  return <><AtSign size={12} />{parts.join(' · ') || (audience.ids.length === 1 ? 'Only this member answers' : 'Only these members answer')}</>
}

function withMentions(text: string, names: string[]) {
  const ranges = mentionRanges(text, names)
  if (!ranges.length) return text
  const chars = [...text]
  const parts: ReactNode[] = []
  let at = 0
  for (const [start, end] of ranges) {
    if (start > at) parts.push(chars.slice(at, start).join(''))
    parts.push(<span key={start} className="group-mention">{chars.slice(start, end).join('')}</span>)
    at = end
  }
  if (at < chars.length) parts.push(chars.slice(at).join(''))
  return parts
}

/** Messages by one person close together read as one: a face and a name only on the first. */
const TOGETHER_MS = 5 * 60_000
/** Past this far from the end the thread offers a way back; as in a conversation. */
const FAR_PX = 360

/** A function whose identity never changes but which always runs the newest version, so memoised rows can keep still. */
function useSteady<A extends unknown[], R>(run: (...args: A) => R): (...args: A) => R {
  const latest = useRef(run)
  latest.current = run
  return useCallback((...args: A) => latest.current(...args), [])
}

export function GroupView({ groupId, agents, projects, sessions = [], newSince = null, connected, onOpenSession, onOpenLink, onClosed, onError }: {
  groupId: string
  agents: Agent[]
  projects: Project[]
  /** The window's conversations, for what each member is doing right now. */
  sessions?: readonly Session[]
  /** When the owner last had this group open: replies after it are marked as new. */
  newSince?: string | null
  connected: boolean
  onOpenSession: (sessionId: string) => void
  onOpenLink: (url: string) => void
  /** The group was archived from this page. */
  onClosed: () => void
  onError: (message: string) => void
}) {
  const { group, messages, hasMore, loadedSeq, error, send, react, loadOlder, call } = useGroupThread(groupId, connected)
  const [composer, setComposer] = useState('')
  const [sending, setSending] = useState(false)
  const [membersOpen, setMembersOpen] = useState(false)
  const [menuOpen, setMenuOpen] = useState(false)
  const menuRef = useRef<HTMLDivElement>(null)
  // The options menu closes on Escape and on a click outside it, not only when the pointer leaves (Wolfie's 0.3.0 audit).
  useEffect(() => {
    if (!menuOpen) return
    const onKey = (event: KeyboardEvent) => { if (event.key === 'Escape') setMenuOpen(false) }
    const onDown = (event: MouseEvent) => { const wrap = menuRef.current?.parentElement; if (wrap && !wrap.contains(event.target as Node)) setMenuOpen(false) }
    window.addEventListener('keydown', onKey)
    window.addEventListener('mousedown', onDown)
    return () => { window.removeEventListener('keydown', onKey); window.removeEventListener('mousedown', onDown) }
  }, [menuOpen])
  const [renaming, setRenaming] = useState<string | null>(null)
  const [confirmArchive, setConfirmArchive] = useState(false)
  const [mentionIndex, setMentionIndex] = useState(0)
  const listRef = useRef<HTMLDivElement>(null)
  const pinned = useRef(true)
  const inputRef = useRef<HTMLTextAreaElement>(null)
  const hired = useMemo(() => agents.map((agent) => ({ id: agent.id, name: agent.name })), [agents])
  const names = useMemo(() => hired.map((person) => person.name), [hired])
  const agentOf = (id: string | null | undefined) => agents.find((agent) => agent.id === id)
  const members = group?.members
  const nameOf = useCallback((id: string) => members?.find((member) => member.agentId === id)?.name ?? agents.find((agent) => agent.id === id)?.name ?? 'Someone', [members, agents])
  const [far, setFar] = useState(false)
  const openSession = useSteady(onOpenSession)
  const openLink = useSteady(onOpenLink)
  const fail = useSteady(onError)
  const ask = useSteady((text: string) => void submit(text))
  const toggleReaction = useSteady(async (messageId: string, emoji: string, on: boolean) => { try { await react(messageId, emoji, on) } catch (reason) { onError(rpcFailure(reason).message) } })
  const jumpTo = useCallback((messageId: string) => {
    const row = listRef.current?.querySelector<HTMLElement>(`[data-message="${CSS.escape(messageId)}"]`)
    row?.scrollIntoView({ block: 'center' }); row?.focus({ preventScroll: true })
  }, [])
  // Which question each reply answers, from the turn that wrote it.
  const askedBy = useMemo(() => {
    const byTurn = new Map<string, GroupMessage>()
    for (const message of messages) for (const receipt of message.receipts ?? []) if (receipt.turnId && receipt.state === 'replied') byTurn.set(receipt.turnId, message)
    return byTurn
  }, [messages])
  useEffect(() => { pinned.current = true; setFar(false); setComposer(''); setMembersOpen(false); setRenaming(null) }, [groupId])
  useEffect(() => { const list = listRef.current; if (list && pinned.current) list.scrollTop = list.scrollHeight }, [messages, group?.members])

  if (!group) return <section className="group-pane" aria-label="Group"><div className="group-loading">{error ?? 'Opening the group…'}</div></section>
  const project = projects.find((item) => item.id === group.projectId)
  const audience = audienceFor(composer, group, hired)
  const waitedFor = new Set(messages.flatMap((message) => (message.receipts ?? []).filter((receipt) => receipt.state === 'queued' || receipt.state === 'working').map((receipt) => receipt.agentId)))
  const presence = presenceOf(group.members, waitedFor)
  const firstWorking = presence.findIndex((item) => item.working)
  const newestAsked = messages.filter((message) => message.receipts?.length).at(-1)?.id
  const firstNew = newSince && loadedSeq !== null ? messages.find((message) => message.seq <= loadedSeq && message.authorKind === 'agent' && message.createdAt > newSince)?.id : undefined
  const canRetry = connected && !group.archived && !sending
  const named = 'ids' in audience && composer.trim() && audience.kind !== 'lead' ? audience.ids : []
  // The chips name everyone, so the line beside them only says what a chip cannot.
  const warns = audience.kind === 'nolead' || (audience.kind === 'mention' && (audience.outsiders.length > 0 || audience.unknown.length > 0 || !!audience.archived?.length))
  const mentionQuery = /(^|\s)@([\w-]*)$/.exec(composer)?.[2]
  const mentionOptions = mentionQuery === undefined ? [] : [
    { id: 'everyone', label: '@everyone', note: `Every member of ${group.name}`, outside: false },
    ...hired.filter((person) => person.name.toLowerCase().startsWith(mentionQuery.toLowerCase())).map((person) => {
      const member = group.members.find((item) => item.agentId === person.id && !item.archived)
      return { id: person.id, label: person.name, note: member ? (member.lead ? 'Lead' : member.role || 'Member') : 'Not in this group', outside: !member }
    }),
  ].filter((option) => option.id !== 'everyone' || 'everyone'.startsWith(mentionQuery.toLowerCase()))
  const pickMention = (label: string) => { setComposer(composer.replace(/@[\w-]*$/, `${label.startsWith('@') ? label : `@${label}`} `)); setMentionIndex(0); inputRef.current?.focus() }

  const submit = async (again?: string) => {
    const text = again ?? composer.trim()
    if (!text || sending || group.archived) return
    setSending(true)
    // The field empties at once: the message is already in the thread while its members' conversations open.
    if (again === undefined) setComposer('')
    try {
      pinned.current = true
      const result = await send(text)
      const failed = (result.woken ?? []).filter((item) => item.state === 'unavailable')
      if (failed.length) onError(failed.map((item) => `${item.name}: ${item.error ?? 'could not start'}`).join(' '))
    } catch (reason) {
      if (again === undefined) setComposer((draft) => draft || text)
      onError(rpcFailure(reason).message)
    } finally { setSending(false) }
  }
  const act = async (method: string, params: Record<string, unknown>) => {
    try { await call(method, params); return true } catch (reason) { onError(rpcFailure(reason).message); return false }
  }

  return <section className="group-pane" aria-label={`Group ${group.name}`}>
    <header className="group-header">
      <div className="group-title">
        <Hash size={18} aria-hidden="true" />
        {renaming !== null ? <form className="group-rename" onSubmit={(event) => { event.preventDefault(); const name = renaming.trim(); if (name && name !== group.name) void act('group.rename', { name }); setRenaming(null) }}>
          <input autoFocus value={renaming} maxLength={80} aria-label="Group name" onChange={(event) => setRenaming(event.target.value)} onKeyDown={(event) => { if (event.key === 'Escape') setRenaming(null) }} onBlur={() => setRenaming(null)} />
        </form> : <h1>{group.name}</h1>}
        {project && <span className="group-project-chip" title="The group works only in this project"><FolderGit2 size={12} aria-hidden="true" />{project.name}</span>}
        {group.archived && <span className="group-tag">Archived</span>}
      </div>
      <div className="group-header-actions">
        <button type="button" className="group-members-button" onClick={() => setMembersOpen(true)} aria-label={`${group.members.length} members`}><Faces members={group.members} agents={agents} /><span>{group.members.length}</span></button>
        {!group.archived && <div className="group-menu-wrap">
          <button type="button" className="icon-button" aria-label="Group options" aria-haspopup="menu" aria-expanded={menuOpen} onClick={() => setMenuOpen((open) => !open)}><MoreHorizontal size={16} /></button>
          {menuOpen && <div ref={menuRef} className="menu-surface group-menu" role="menu" onMouseLeave={() => setMenuOpen(false)}>
            <button type="button" role="menuitem" onClick={() => { setMenuOpen(false); setRenaming(group.name) }}><Pencil size={14} />Rename</button>
            <button type="button" role="menuitem" onClick={() => { setMenuOpen(false); setMembersOpen(true) }}><UserPlus size={14} />Members and lead</button>
            <button type="button" role="menuitem" className="danger" onClick={() => { setMenuOpen(false); setConfirmArchive(true) }}><Archive size={14} />Archive group</button>
          </div>}
        </div>}
      </div>
    </header>
    {confirmArchive && <div className="group-banner" role="alertdialog" aria-label="Archive this group">
      <Archive size={14} aria-hidden="true" /><span>Archive {group.name}? Its thread and each member's conversation stay; nobody can send to it any more.</span>
      <button type="button" className="group-button" onClick={() => setConfirmArchive(false)}>Cancel</button>
      <button type="button" className="group-button danger" onClick={() => { setConfirmArchive(false); void act('group.archive', {}).then((ok) => { if (ok) onClosed() }) }}>Archive</button>
    </div>}
{!group.archived && !group.leadAgentId && <ToneNote tone="warning" icon={Star} className="group-note-card group-note-top" actions={<Button onClick={() => setMembersOpen(true)}>Choose a lead</Button>}>This group has no lead. A message that mentions nobody needs one to pick it up.</ToneNote>}

    <div className="group-thread" ref={listRef} onScroll={(event) => { const list = event.currentTarget; const left = list.scrollHeight - list.scrollTop - list.clientHeight; pinned.current = left < 160; setFar((was) => left > (was ? 72 : FAR_PX)) }}>
      <div className="group-thread-inner">
        {hasMore && <button type="button" className="group-link small group-older" onClick={() => void loadOlder()}>Show earlier messages</button>}
        {messages.map((message, index) => {
          const before = messages[index - 1]
          const day = formatDay(message.createdAt)
          const newDay = !!day && (before ? formatDay(before.createdAt) !== day : day !== 'Today')
          const isNew = message.id === firstNew
          const asked = message.turnId ? askedBy.get(message.turnId) : undefined
          const failed = message.authorKind === 'system' && (message.memberSessionId || message.turnId)
          return <Fragment key={message.id}>
            {newDay && <div className="group-divider"><span>{day}</span></div>}
            {isNew && <div className="group-divider is-new" role="separator" aria-label="New messages"><span>New</span></div>}
            <ThreadMessage message={message} agent={agentOf(message.agentId)} names={names} nameOf={nameOf}
              lead={!!message.agentId && message.agentId === group.leadAgentId}
              together={!newDay && !isNew && message.authorKind === 'agent' && before?.authorKind === 'agent' && before.agentId === message.agentId && Date.parse(message.createdAt) - Date.parse(before.createdAt) < TOGETHER_MS}
              arrived={loadedSeq !== null && message.seq > loadedSeq}
              asked={asked && before?.id !== asked.id ? asked : undefined}
              newest={message.id === newestAsked}
              again={failed && canRetry ? retryText(message, messages, group, hired) : null}
              canReact={connected && !group.archived}
              onRetry={ask} onReact={toggleReaction} onJump={jumpTo} onOpenSession={openSession} onOpenLink={openLink} onError={fail} />
          </Fragment>
        })}
      </div>
    </div>

    {!group.archived && <div className="group-composer-wrap">
      <button type="button" className={`jump-latest${far ? ' is-shown' : ''}`} aria-hidden={!far} tabIndex={far ? 0 : -1} title="Back to the latest message" onClick={() => { const node = listRef.current; if (!node) return; pinned.current = true; node.scrollTop = node.scrollHeight; setFar(false) }}><span>Jump to latest</span><ArrowDown size={14} aria-hidden="true" /></button>
      {/* Always there while anyone works, so the thread never looks stopped: one mark that moves, and a line for each
          member that says what it is doing. A click opens that member's conversation. */}
      <span className="sr-only" role="status">{presence.map(({ member, text }) => `${member.name} ${text}`).join(', ')}</span>
      {presence.length > 0 && <div className="group-presence" role="group" aria-label="Who is working">{presence.map(({ member, text, needsYou, working }, index) => {
        const session = working ? sessions.find((item) => item.id === member.conversationId) : undefined
        const doing = session ? workingLine(session, member.name) : null
        const line = <>
          {index !== firstWorking && <Face agent={agentOf(member.agentId)} size={18} />}
          {working ? <WorkingMark who={member.name} still={index !== firstWorking} kind={doing?.kind} label={doing ? doingAfterName(doing.label, member.name) : text} since={session ? workingSince(session) : null} /> : <span><b>{member.name}</b> {text}</span>}
        </>
        return member.conversationId ? <button key={member.agentId} type="button" className={needsYou ? 'needs-you' : ''} title={`Open ${member.name}'s conversation`} onClick={() => onOpenSession(member.conversationId!)}>{line}</button> : <span key={member.agentId} className="group-presence-item">{line}</span>
      })}</div>}
      {mentionOptions.length > 0 && <div className="menu-surface group-mention-menu" role="listbox" aria-label="Mention">
        {mentionOptions.map((option, index) => <button key={option.id} type="button" role="option" aria-selected={index === mentionIndex} className={`group-mention-option${option.outside ? ' outside' : ''}${index === mentionIndex ? ' active' : ''}`} onMouseDown={(event) => { event.preventDefault(); pickMention(option.label) }}>
          {option.id === 'everyone' ? <Megaphone size={14} aria-hidden="true" /> : <Face agent={agentOf(option.id)} size={18} />}<b>{option.label}</b><span className="group-option-note">{option.note}</span>
        </button>)}
      </div>}
      <div className="composer-box group-composer">
        {named.length > 0 && <div className="composer-tags" role="group" aria-label="Who this message goes to">{named.map((id) => <span key={id} className="composer-tag"><Face agent={agentOf(id)} size={16} /><span className="composer-tag-name">{nameOf(id)}</span></span>)}</div>}
        <textarea ref={inputRef} dir="auto" value={composer} rows={1} aria-label={`Message ${group.name}`} placeholder={`Message #${group.name}`} disabled={!connected}
          onChange={(event) => { setComposer(event.target.value); setMentionIndex(0) }}
          onKeyDown={(event) => {
            if (mentionOptions.length > 0) {
              if (event.key === 'ArrowDown') { event.preventDefault(); setMentionIndex((index) => (index + 1) % mentionOptions.length); return }
              if (event.key === 'ArrowUp') { event.preventDefault(); setMentionIndex((index) => (index - 1 + mentionOptions.length) % mentionOptions.length); return }
              if (event.key === 'Enter' || event.key === 'Tab') { event.preventDefault(); pickMention(mentionOptions[mentionIndex]!.label); return }
            }
            if (event.key === 'Enter' && !event.shiftKey) { event.preventDefault(); void submit() }
          }} />
        <div className="composer-control-strip">
          <span className={`group-audience${warns && composer.trim() ? ' warn' : ''}`} aria-live="polite">{composer.trim() ? audienceLabel(audience, nameOf) : <><AtSign size={12} />@ names someone, @everyone asks all. Otherwise the lead answers</>}</span>
          <button type="button" className="send-button" aria-label="Send" title="Send" onClick={() => void submit()} disabled={!composer.trim() || sending || !connected || (audience.kind === 'nolead')}><span className="send-icon" aria-hidden="true"><ArrowUp size={16} /></span></button>
        </div>
      </div>
    </div>}
    {membersOpen && <MembersSheet group={group} agents={agents} onClose={() => setMembersOpen(false)}
      onLead={(agentId) => void act('group.setLead', { agentId })}
      onRemove={(agentId) => void act('group.members.remove', { agentId })}
      onAdd={(agentId) => void act('group.members.add', { agentId })} />}
  </section>
}

type ThreadMessageProps = {
  message: GroupMessage
  agent: Agent | undefined
  names: string[]
  nameOf: (id: string) => string
  lead: boolean
  /** The same person wrote the message just above. */
  together: boolean
  /** It came while the thread was open, so it eases in. */
  arrived: boolean
  /** The question a reply answers, when it is not the message just above. */
  asked: GroupMessage | undefined
  /** The newest message anyone was asked: it keeps saying who has seen it. */
  newest: boolean
  /** What Retry on a failed turn would send. */
  again: string | null
  canReact: boolean
  onRetry: (text: string) => void
  onReact: (messageId: string, emoji: string, on: boolean) => Promise<void>
  onJump: (messageId: string) => void
  onOpenSession: (sessionId: string) => void
  onOpenLink: (url: string) => void
  onError: (message: string) => void
}

/** One row of the thread. Memoised: a receipt or a step redraws its own row, never the whole thread. */
const ThreadMessage = memo(function ThreadMessage({ message, agent, names, nameOf, lead, together, arrived, asked, newest, again, canReact, onRetry, onReact, onJump, onOpenSession, onOpenLink, onError }: ThreadMessageProps) {
  // A system line that names a conversation or a turn is a member's failed turn (16 December 2026).
  if (message.authorKind === 'system' && (message.memberSessionId || message.turnId)) {
    return <ToneNote tone="danger" className="group-note-card" actions={<>{message.memberSessionId && <Button tone="quiet" onClick={() => onOpenSession(message.memberSessionId!)}>Open conversation</Button>}{again && <Button title="Asks this member again in the thread" onClick={() => onRetry(again)}>Retry</Button>}</>}>{message.text}</ToneNote>
  }
  if (message.authorKind === 'system') return <div className="group-system">{message.text}</div>
  const time = formatTime(message.createdAt)
  const mine = (message.reactions ?? []).filter((reaction) => reaction.authorKind === 'owner').map((reaction) => reaction.emoji)
  const actions = <MessageActions compact text={message.text} time={message.authorKind === 'owner' || together ? time : undefined} reactions={mine} onToggleReaction={canReact ? (emoji) => onReact(message.id, emoji, !mine.includes(emoji)) : undefined} onError={onError} />
  const foot = <MessageFoot message={message} nameOf={nameOf} newest={newest} canReact={canReact} onReact={onReact} />
  const row = `message-action-shell group-row-message${arrived ? ' is-arriving' : ''}`
  if (message.authorKind === 'owner') return <div className={`${row} group-owner`} data-message={message.id} tabIndex={-1}><div className="group-owner-line">{actions}<div className="group-owner-bubble">{withMentions(message.text, names)}</div></div>{foot}</div>
  const name = message.agentName ?? agent?.name ?? 'A former member'
  return <div className={`${row} group-reply${together ? ' is-together' : ''}`} data-message={message.id} tabIndex={-1}>
    {together ? <span className="group-reply-gutter" aria-hidden="true" /> : <Face agent={agent} size={30} />}
    <div className="group-reply-body">
      {!together && <div className="group-reply-head"><b>{name}</b>{lead && <LeadStar agent={agent} size={12} />}<time className="group-reply-meta" dateTime={message.createdAt}>{time}</time></div>}
      {asked && <button type="button" className="group-quote" title="Go to the message this answers" onClick={() => onJump(asked.id)}><CornerDownRight size={12} aria-hidden="true" /><span>{asked.authorKind === 'owner' ? 'You' : nameOf(asked.agentId ?? '')}: {messageExcerpt(asked.text, 90)}</span></button>}
      <div className="group-reply-text"><SafeMarkdown text={message.text} onOpenLink={onOpenLink} /></div>
      {foot}
      <div className="group-reply-tools">{message.memberSessionId && <button type="button" className="group-link small" onClick={() => onOpenSession(message.memberSessionId!)}><BookOpen size={12} aria-hidden="true" />See how {name} worked</button>}{actions}</div>
    </div>
  </div>
})

/** Under a message: the reactions on it, and who has seen it while that still matters. */
function MessageFoot({ message, nameOf, newest, canReact, onReact }: { message: GroupMessage; nameOf: (id: string) => string; newest: boolean; canReact: boolean; onReact: (messageId: string, emoji: string, on: boolean) => Promise<void> }) {
  const pills = reactionPills(message.reactions, nameOf)
  const line = receiptLine(message, nameOf)
  const words = [...(line.open || newest ? [line.seen] : []), ...line.notes].filter(Boolean)
  if (!pills.length && !words.length) return null
  return <div className="group-foot">
    {pills.map(({ emoji, mine, names }) => {
      const label = MESSAGE_REACTIONS.find((item) => item.emoji === emoji)?.label ?? emoji
      return <button key={emoji} type="button" className="group-reaction" aria-pressed={mine} aria-label={`${label}: ${names.join(', ')}`} title={`${names.join(', ')}`} disabled={!canReact} onClick={() => void onReact(message.id, emoji, !mine)}><span aria-hidden="true">{emoji}</span>{names.length > 1 && <span>{names.length}</span>}</button>
    })}
    {words.length > 0 && <span className="group-seen">{words.join(' · ')}</span>}
  </div>
}

function MembersSheet({ group, agents, onClose, onLead, onRemove, onAdd }: { group: GroupSummary; agents: Agent[]; onClose: () => void; onLead: (id: string) => void; onRemove: (id: string) => void; onAdd: (id: string) => void }) {
  const members = group.members.filter((member) => !member.archived)
  const others = agents.filter((agent) => !agent.archived && !group.members.some((member) => member.agentId === agent.id && !member.archived))
  const { ref, close } = useDialogAccessibility(onClose)
  return createPortal(<div className="group-overlay" role="presentation" onMouseDown={(event) => { if (event.target === event.currentTarget) close() }}>
    <div ref={ref as RefObject<HTMLDivElement>} tabIndex={-1} className="group-dialog" role="dialog" aria-modal="true" aria-label={`Members of ${group.name}`}>
      <header className="group-dialog-head"><h2>Members of #{group.name}</h2><button type="button" className="icon-button" onClick={close} aria-label="Close"><X size={15} /></button></header>
      <div className="group-member-picker">{members.map((member) => { const agent = agents.find((item) => item.id === member.agentId); return <div key={member.agentId} className="group-pick-row on">
        <div className="group-pick-main static"><Face agent={agent} size={24} /><b>{member.name}</b><span>{member.role || agent?.description || ''}</span></div>
        <button type="button" className={`group-lead-pick${member.lead ? ' on' : ''}`} onClick={() => onLead(member.agentId)} aria-pressed={member.lead}><Star size={12} aria-hidden="true" />{member.lead ? 'Lead' : 'Make lead'}</button>
        <button type="button" className="icon-button" onClick={() => onRemove(member.agentId)} aria-label={`Remove ${member.name}`} title="Remove from the group (a turn in progress finishes)"><X size={13} /></button>
      </div> })}</div>
      {others.length > 0 && <div className="group-field"><span>Add someone you've hired</span><div className="group-add-row">{others.map((agent) => <button type="button" key={agent.id} className="group-add-chip" onClick={() => onAdd(agent.id)}><Face agent={agent} size={18} />{agent.name}<Plus size={12} aria-hidden="true" /></button>)}</div></div>}
      <p className="group-note">The lead answers a message that mentions nobody. A new member reads the last 12 messages to catch up.</p>
      <footer className="group-dialog-foot"><button type="button" className="group-button primary" onClick={onClose}><Check size={14} aria-hidden="true" />Done</button></footer>
    </div>
  </div>, document.body)
}
