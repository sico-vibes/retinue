// Auto-approve grew from "low-risk actions only" to everything but a short list (owner, 26 December 2026). Whoever had
// employees on it before that hears it once, with the way to change it. A new installation never knew the old meaning.
import { useState } from 'react'
import { ShieldCheck } from 'lucide-react'
import type { Agent } from '../types'
import { effectiveApprovalMode } from '../approvalContract'

const KEY = 'retinue.autoApprove.wide.told'
const told = () => { try { return localStorage.getItem(KEY) === '1' } catch { return true } }
export function markAutoApproveTold() { try { localStorage.setItem(KEY, '1') } catch { /* shown again next time at worst */ } }

/** "Ada", "Ada and Ben", "Ada, Ben and 3 more". */
function named(names: readonly string[]) {
  if (names.length < 3) return names.join(' and ')
  return `${names.slice(0, 2).join(', ')} and ${names.length - 2} more`
}

/** `known`: this window ran before the change, so the old meaning is what its owner remembers. */
export function AutoApproveNotice({ agents, known, onReview }: { agents: readonly Agent[]; known: boolean; onReview: () => void }) {
  const [open, setOpen] = useState(() => known && !told())
  const affected = agents.filter((agent) => !agent.archived && !agent.hidden && effectiveApprovalMode(agent) === 'auto')
  if (!open || affected.length === 0) return null
  const close = () => { markAutoApproveTold(); setOpen(false) }
  return <div className="connection-banner" role="status" data-state="auto-approve"><ShieldCheck size={13} aria-hidden="true" />
    <span>Auto-approve now does more. {named(affected.map((agent) => agent.name))} {affected.length === 1 ? 'runs' : 'run'} everything without asking, in scheduled work too, except deleting, secret files, leaving the project, and pushing or publishing.</span>
    <button type="button" className="ghost-button small" onClick={() => { close(); onReview() }}>Review</button>
    <button type="button" className="ghost-button small" onClick={close}>Got it</button>
  </div>
}
