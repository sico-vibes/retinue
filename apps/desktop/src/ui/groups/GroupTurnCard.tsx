// What a member's conversation shows where a group asked it something (owner, 16 December 2026): the message it was asked
// to answer, not the whole prompt Retinue composed around it.
import { Hash } from 'lucide-react'
import { SafeMarkdown } from '../SafeMarkdown'
import './groups.css'

/** The group, author and question of a group turn. Turns stored before the card fields existed have them read out of the
 *  prompt's own "(answer this)" line. */
export function groupTurn(meta: Record<string, unknown>, prompt: string) {
  const word = (key: string) => typeof meta[key] === 'string' && meta[key] ? meta[key] as string : null
  const asked = /^\[[^\]\n]*\] (.+?) \(answer this\): ([\s\S]*?)(?:\nYour final reply is posted|$)/m
  const old = word('triggerText') ? null : asked.exec(prompt)
  return {
    group: word('groupName') ?? /^Group "(.+?)"\./.exec(prompt)?.[1] ?? null,
    author: word('authorName') ?? old?.[1] ?? null,
    text: word('triggerText') ?? /\(answer this\): ([\s\S]*?)\nYour final reply is posted/.exec(prompt)?.[1] ?? old?.[2] ?? null,
  }
}

export function GroupTurnCard({ id, meta, prompt, onOpenGroup, onOpenLink }: { id: string; meta: Record<string, unknown>; prompt: string; onOpenGroup?: (groupId: string) => void; onOpenLink: (url: string) => void }) {
  const turn = groupTurn(meta, prompt)
  const groupId = typeof meta.groupId === 'string' ? meta.groupId : null
  return <article id={id} tabIndex={-1} className="group-turn-card" aria-label={turn.group ? `Asked in the group ${turn.group}` : 'Asked in a group'}>
    <header><Hash size={13} aria-hidden="true" /><span>{turn.author ?? 'Someone'} asked in <b>{turn.group ?? 'a group'}</b></span>
      {onOpenGroup && groupId && <button type="button" className="group-link small" onClick={() => onOpenGroup(groupId)}>Open group</button>}</header>
    {turn.text && <div className="group-turn-text"><SafeMarkdown text={turn.text} onOpenLink={onOpenLink} /></div>}
  </article>
}
