// A settled turn's thinking as one quiet line that opens to every thought,
// still behind Show thinking. It sits at the right of the reply's action row
// (owner, 31 December 2026), not above the activity summary.
import { useState } from 'react'
import { Brain, ChevronDown, ChevronRight } from 'lucide-react'
import { lastSentence, thoughtLabel, type TurnThought } from './thinking'

export function ThoughtDisclosure({ thought }: { thought: TurnThought }) {
  const [open, setOpen] = useState(false)
  const label = thoughtLabel(thought.seconds)
  return <div className={`activity-thought${open ? ' open' : ''}`}>
    <button type="button" className="activity-thought-toggle" aria-expanded={open} onClick={() => setOpen((value) => !value)} title={open ? undefined : lastSentence(thought.text) ?? undefined}>
      <Brain size={12} aria-hidden="true" />
      <span>{label}</span>
      {thought.count > 1 && <span className="activity-thought-count">· {thought.count} thoughts</span>}
      {open ? <ChevronDown size={13} aria-hidden="true" /> : <ChevronRight size={13} aria-hidden="true" />}
    </button>
    {open && <div className="activity-thought-body">{thought.texts.map((entry, index) => <p key={index}>{entry.length > 4000 ? `${entry.slice(0, 3999)}…` : entry}</p>)}</div>}
  </div>
}
