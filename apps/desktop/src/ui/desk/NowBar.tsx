// The Now bar (22 December 2026): one fixed place, joined to the top of the composer, for what is happening in this
// conversation. Working: what, which step, how long, Stop. A request grows out of it as the real approval card, with
// that card's own choices and rules; nothing here answers for the owner. Finished: what changed, until it is read.
import { useEffect, useState, type ReactNode } from 'react'
import { Check, Square, X } from 'lucide-react'
import type { Session } from '../../types'
import { lastTurnChanges } from '../ChangeBanner'
import { doingNowFor } from '../doingNow'
import { Button } from '../parts'
import { sessionIsBusy } from '../teamSelectors'
import { WorkTimer, workingSince } from '../workTimer'
import { planStep } from './deskModel'

export type NowState = 'needs-you' | 'working' | 'finished' | 'idle'
export function nowState(session: Session | null, hasRequest: boolean, readTurnId: string | null): NowState {
  if (hasRequest) return 'needs-you'
  if (!session) return 'idle'
  if (sessionIsBusy(session)) return 'working'
  const last = session.turns?.at(-1)
  return last && last.state === 'completed' && last.id !== readTurnId && lastTurnChanges(session).length ? 'finished' : 'idle'
}

export function NowBar({ session, agentName, request, onStop, stopping = false, onReview }: { session: Session | null; agentName: string; request: ReactNode; onStop: () => void; stopping?: boolean; onReview: () => void }) {
  const [read, setRead] = useState<string | null>(null)
  const state = nowState(session, !!request, read)
  const turnId = session?.turns?.at(-1)?.id == null ? null : String(session.turns.at(-1)!.id)
  // A finished line belongs to the turn that was watched here: opening an old conversation does not announce its last one.
  const [watched, setWatched] = useState<string | null>(null)
  useEffect(() => { if (state === 'working' && turnId) setWatched(turnId) }, [state, turnId])
  if (state === 'needs-you') return <div className="now-bar" data-state="needs-you">{request}</div>
  if (state === 'working') {
    const step = planStep(session), since = workingSince(session!)
    const starting = session!.state === 'starting', ending = session!.state === 'cancelling'
    return <div className="now-bar" data-state="working">
      <i className="now-mark" aria-hidden="true" />
      <span className="now-text" role="status"><strong dir="auto">{starting ? `Starting ${agentName}…` : ending ? 'Stopping…' : doingNowFor(session) ?? `${agentName} is working`}</strong>{step && <span className="now-step" title={step.text}>Step {step.at} of {step.of}</span>}</span>
      {since && <WorkTimer since={since} />}
      <Button size="s" icon={<Square size={10} fill="currentColor" aria-hidden="true" />} disabled={stopping || ending} onClick={onStop}>Stop</Button>
    </div>
  }
  if (state === 'finished' && watched === turnId) {
    const files = lastTurnChanges(session).length
    return <div className="now-bar" data-state="finished">
      <Check size={14} aria-hidden="true" />
      <span className="now-text" role="status"><strong>Finished</strong><span className="now-step">{files} {files === 1 ? 'file' : 'files'} changed</span></span>
      <Button size="s" onClick={() => { setRead(turnId); onReview() }}>Review</Button>
      <button type="button" className="icon-button" aria-label="Dismiss" onClick={() => setRead(turnId)}><X size={14} aria-hidden="true" /></button>
    </div>
  }
  return null
}
