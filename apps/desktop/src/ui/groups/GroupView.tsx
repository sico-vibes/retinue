// A group's page (owner, 14 December 2026; built from the preview mock, /groups-mock.html). The thread holds the owner's
// messages, each member's final reply and the daemon's system lines. Steps and thinking stay in each member's own
// conversation, opened from "See how X worked". The daemon decides who answers; the composer only shows who will.
import { useEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from 'react'
import { createPortal } from 'react-dom'
import { AlertTriangle, Archive, AtSign, BookOpen, Check, FolderGit2, Hash, Megaphone, MoreHorizontal, Pencil, Plus, Star, UserPlus, X } from 'lucide-react'
import { BlobCanvas } from '../../blob/BlobCanvas'
import { agentLook } from '../../blob/look'
import { agentColorHex } from '../agentColor'
import { SafeMarkdown } from '../SafeMarkdown'
import { useDialogAccessibility } from '../dialogFocus'
import { rpcFailure } from '../../executionContract'
import type { Agent, Project } from '../../types'
import { audienceFor, memberBusy, mentionRanges, type Audience, type GroupMember, type GroupMessage, type GroupSummary } from './groupTypes'
import { useGroupThread } from './useGroups'
import './groups.css'

export function Face({ agent, size = 24, ring, mood = 'idle' }: { agent: Agent | undefined; size?: number; ring?: boolean; mood?: 'idle' | 'working' }) {
  if (!agent) return <span className={`group-face empty${ring ? ' ring' : ''}`} style={{ width: size, height: size }} aria-hidden="true" />
  return <span className={`group-face${ring ? ' ring' : ''}`} style={{ width: size, height: size }}><BlobCanvas decorative color={agentColorHex(agent.color)} size={size} mini mood={mood} look={agentLook(agent)} label={agent.name} /></span>
}

export function Faces({ members, agents, max = 4 }: { members: GroupMember[]; agents: Agent[]; max?: number }) {
  return <span className="group-faces">{members.slice(0, max).map((member) => <span key={member.agentId} className="group-faces-item"><Face agent={agents.find((agent) => agent.id === member.agentId)} size={20} ring />{member.lead && <Star className="group-lead-star" size={9} aria-label="Lead" />}</span>)}{members.length > max && <span className="group-faces-more">+{members.length - max}</span>}</span>
}

function stateLabel(state: string | null | undefined) {
  if (state === 'queued') return 'Waiting for a slot'
  if (state === 'starting') return 'Starting'
  if (state === 'working') return 'Working'
  if (state === 'waiting_permission') return 'Needs you'
  if (state === 'cancelling') return 'Stopping'
  if (state === 'failed') return 'Failed'
  return null
}

function audienceLabel(audience: Audience, nameOf: (id: string) => string) {
  if (audience.kind === 'everyone') {
    const extra = [...(audience.outsiders ?? []).map((id) => `${nameOf(id)} not in this group`), ...(audience.unknown?.length ? [`no employee named ${audience.unknown.join(', ')}`] : [])]
    return <><Megaphone size={12} />Sends to {audience.ids.length} employees, at most 4 at once{extra.length ? ` · ${extra.join(' · ')}` : ''}</>
  }
  if (audience.kind === 'nolead') return <><Star size={12} />No lead: mention someone, or choose a lead</>
  if (audience.kind === 'lead') return <><Star size={12} />Goes to {nameOf(audience.ids[0]!)}, the lead</>
  const parts: string[] = []
  if (audience.ids.length) parts.push(`Sends to ${audience.ids.map(nameOf).join(' and ')}`)
  if (audience.outsiders.length) parts.push(`${audience.outsiders.map(nameOf).join(', ')} not in this group`)
  if (audience.unknown.length) parts.push(`no employee named ${audience.unknown.join(', ')}`)
  if (audience.archived?.length) parts.push(`${audience.archived.map(nameOf).join(', ')} ${audience.archived.length === 1 ? 'is' : 'are'} archived and can't reply`)
  return <><AtSign size={12} />{parts.join(' · ')}</>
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

export function GroupView({ groupId, agents, projects, connected, onOpenSession, onOpenLink, onClosed, onError }: {
  groupId: string
  agents: Agent[]
  projects: Project[]
  connected: boolean
  onOpenSession: (sessionId: string) => void
  onOpenLink: (url: string) => void
  /** The group was archived from this page. */
  onClosed: () => void
  onError: (message: string) => void
}) {
  const { group, messages, hasMore, error, send, loadOlder, call } = useGroupThread(groupId, connected)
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
  const agentOf = (id: string | null | undefined) => agents.find((agent) => agent.id === id)
  const nameOf = (id: string) => group?.members.find((member) => member.agentId === id)?.name ?? agentOf(id)?.name ?? 'Someone'
  useEffect(() => { pinned.current = true; setComposer(''); setMembersOpen(false); setRenaming(null) }, [groupId])
  useEffect(() => { const list = listRef.current; if (list && pinned.current) list.scrollTop = list.scrollHeight }, [messages, group?.members])

  if (!group) return <section className="group-pane" aria-label="Group"><div className="group-loading">{error ?? 'Opening the group…'}</div></section>
  const project = projects.find((item) => item.id === group.projectId)
  const audience = audienceFor(composer, group, hired)
  const busy = group.members.filter(memberBusy)
  const mentionQuery = /(^|\s)@([\w-]*)$/.exec(composer)?.[2]
  const mentionOptions = mentionQuery === undefined ? [] : [
    { id: 'everyone', label: '@everyone', note: `Every member of ${group.name}`, outside: false },
    ...hired.filter((person) => person.name.toLowerCase().startsWith(mentionQuery.toLowerCase())).map((person) => {
      const member = group.members.find((item) => item.agentId === person.id && !item.archived)
      return { id: person.id, label: person.name, note: member ? (member.lead ? 'Lead' : member.role || 'Member') : 'Not in this group', outside: !member }
    }),
  ].filter((option) => option.id !== 'everyone' || 'everyone'.startsWith(mentionQuery.toLowerCase()))
  const pickMention = (label: string) => { setComposer(composer.replace(/@[\w-]*$/, `${label.startsWith('@') ? label : `@${label}`} `)); setMentionIndex(0); inputRef.current?.focus() }

  const submit = async () => {
    const text = composer.trim()
    if (!text || sending || group.archived) return
    setSending(true)
    try {
      pinned.current = true
      const result = await send(text)
      setComposer('')
      const failed = (result.woken ?? []).filter((item) => item.state === 'unavailable')
      if (failed.length) onError(failed.map((item) => `${item.name}: ${item.error ?? 'could not start'}`).join(' '))
    } catch (reason) { onError(rpcFailure(reason).message) }
    finally { setSending(false) }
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
    {!group.archived && !group.leadAgentId && <div className="group-banner"><Star size={14} aria-hidden="true" /><span>This group has no lead. A message with no @mention needs a lead to pick it up.</span><button type="button" className="group-link" onClick={() => setMembersOpen(true)}>Choose a lead</button></div>}

    <div className="group-thread" ref={listRef} onScroll={(event) => { const list = event.currentTarget; pinned.current = list.scrollHeight - list.scrollTop - list.clientHeight < 160 }}>
      <div className="group-thread-inner">
        {hasMore && <button type="button" className="group-link small group-older" onClick={() => void loadOlder()}>Show earlier messages</button>}
        {messages.map((message) => <ThreadMessage key={message.id} message={message} group={group} agent={agentOf(message.agentId)} names={hired.map((person) => person.name)} onOpenSession={onOpenSession} onOpenLink={onOpenLink} />)}
        {busy.length > 0 && <div className="group-working" aria-live="polite">
          <span className="group-working-faces">{busy.slice(0, 4).map((member) => <Face key={member.agentId} agent={agentOf(member.agentId)} size={16} ring mood="working" />)}</span>
          <span className="group-working-copy">{busy.map((member) => <span key={member.agentId} className={`group-run ${member.state}`}>
            <b>{member.name}</b>
            <span className="group-run-state">{member.state !== 'queued' && <span className="group-pulse" aria-hidden="true" />}{stateLabel(member.state)}</span>
            {member.conversationId && <button type="button" className="group-link small" onClick={() => onOpenSession(member.conversationId!)}>Open</button>}
          </span>)}</span>
        </div>}
      </div>
    </div>

    {!group.archived && <div className="group-composer-wrap">
      {mentionOptions.length > 0 && <div className="menu-surface group-mention-menu" role="listbox" aria-label="Mention">
        {mentionOptions.map((option, index) => <button key={option.id} type="button" role="option" aria-selected={index === mentionIndex} className={`group-mention-option${option.outside ? ' outside' : ''}${index === mentionIndex ? ' active' : ''}`} onMouseDown={(event) => { event.preventDefault(); pickMention(option.label) }}>
          {option.id === 'everyone' ? <Megaphone size={14} aria-hidden="true" /> : <Face agent={agentOf(option.id)} size={18} />}<b>{option.label}</b><span className="group-option-note">{option.note}</span>
        </button>)}
      </div>}
      <div className="group-composer">
        <textarea ref={inputRef} value={composer} rows={2} aria-label={`Message ${group.name}`} placeholder={`Message #${group.name}: @ to mention, @everyone for all`} disabled={!connected}
          onChange={(event) => { setComposer(event.target.value); setMentionIndex(0) }}
          onKeyDown={(event) => {
            if (mentionOptions.length > 0) {
              if (event.key === 'ArrowDown') { event.preventDefault(); setMentionIndex((index) => (index + 1) % mentionOptions.length); return }
              if (event.key === 'ArrowUp') { event.preventDefault(); setMentionIndex((index) => (index - 1 + mentionOptions.length) % mentionOptions.length); return }
              if (event.key === 'Enter' || event.key === 'Tab') { event.preventDefault(); pickMention(mentionOptions[mentionIndex]!.label); return }
            }
            if (event.key === 'Enter' && !event.shiftKey) { event.preventDefault(); void submit() }
          }} />
        <div className="group-composer-row">
          <span className={`group-audience${audience.kind === 'nolead' && composer.trim() ? ' warn' : ''}`} aria-live="polite">{composer.trim() ? audienceLabel(audience, nameOf) : <><AtSign size={12} />A message with no mention goes to the lead</>}</span>
          <button type="button" className="group-send" onClick={() => void submit()} disabled={!composer.trim() || sending || !connected || (audience.kind === 'nolead')}>Send</button>
        </div>
      </div>
    </div>}
    {membersOpen && <MembersSheet group={group} agents={agents} onClose={() => setMembersOpen(false)}
      onLead={(agentId) => void act('group.setLead', { agentId })}
      onRemove={(agentId) => void act('group.members.remove', { agentId })}
      onAdd={(agentId) => void act('group.members.add', { agentId })} />}
  </section>
}

function ThreadMessage({ message, group, agent, names, onOpenSession, onOpenLink }: { message: GroupMessage; group: GroupSummary; agent: Agent | undefined; names: string[]; onOpenSession: (sessionId: string) => void; onOpenLink: (url: string) => void }) {
  if (message.authorKind === 'owner') return <div className="group-owner"><div className="group-owner-bubble">{withMentions(message.text, names)}</div></div>
  // A system line that names a conversation or a turn is a member's failed turn (16 December 2026).
  if (message.authorKind === 'system' && (message.memberSessionId || message.turnId)) return <div className="group-failure" role="status"><AlertTriangle size={14} aria-hidden="true" /><span>{message.text}</span>{message.memberSessionId && <button type="button" className="group-link small" onClick={() => onOpenSession(message.memberSessionId!)}>Open conversation</button>}</div>
  if (message.authorKind === 'system') return <div className="group-system">{message.text}</div>
  const name = message.agentName ?? agent?.name ?? 'A former member'
  const lead = !!message.agentId && message.agentId === group.leadAgentId
  return <div className="group-reply">
    <Face agent={agent} size={30} />
    <div className="group-reply-body">
      <div className="group-reply-head"><b style={agent ? { color: agentColorHex(agent.color) } : undefined}>{name}</b>{lead && <span className="group-lead-tag"><Star size={10} aria-hidden="true" />Lead</span>}<time className="group-reply-meta" dateTime={message.createdAt}>{new Date(message.createdAt).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}</time></div>
      <div className="group-reply-text"><SafeMarkdown text={message.text} onOpenLink={onOpenLink} /></div>
      {message.memberSessionId && <button type="button" className="group-link small" onClick={() => onOpenSession(message.memberSessionId!)}><BookOpen size={12} aria-hidden="true" />See how {name} worked</button>}
    </div>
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
