// The status badge of Professional mode (owner, 24 November 2026, after T3 Code and Synara): a small rounded tile with a
// round icon and a word, in place of the plain coloured text. The icon says the state at a glance: a dashed circle is a
// draft, a half circle is work in progress, a pie is waiting on you, a tick is done. See workMode.ts.
import { useEffect, useState } from 'react'
import type { Session } from '../types'
import { conversationStatus } from './ProjectsSidebar'
import { Tip } from './Tip'
import { planOf } from './TurnPlan'
import './proBadge.css'

export type ProTone = 'draft' | 'working' | 'needs' | 'done' | 'bad' | 'limited' | 'online' | 'offline' | 'open' | 'idle'

/**
 * Retinue's own words for what a conversation is doing, as badge tones. The tick means one thing (22 December 2026): a
 * finished result nobody has read. Work that stopped with steps of its plan still open says how far it got, and a
 * conversation with nothing to report has no mark at all.
 */
export function proBadgeFor(session: Pick<Session, 'state'> & Partial<Session>, needsYou: boolean, { unread = false }: { unread?: boolean } = {}): { tone: ProTone; label: string } {
  const status = conversationStatus(session as Session, needsYou)
  if (status.tone === 'needs') return { tone: 'needs', label: 'Needs you' }
  if (status.tone === 'working') return { tone: 'working', label: 'Working' }
  if (status.tone === 'limited') return { tone: 'limited', label: 'Limited' }
  if (status.tone === 'bad') return { tone: 'bad', label: 'Failed' }
  const steps = (planOf(session.turns?.at(-1)?.plan) ?? planOf(session.plan))?.items ?? []
  const done = steps.filter((step) => step.status === 'completed').length
  if (done < steps.length) return { tone: 'open', label: `${done} of ${steps.length}` }
  return unread ? { tone: 'done', label: 'Finished, not read yet' } : { tone: 'idle', label: 'Idle' }
}

function Icon({ tone }: { tone: ProTone }) {
  const common = { width: 13, height: 13, viewBox: '0 0 16 16', 'aria-hidden': true as const }
  if (tone === 'online') return <svg {...common}><circle cx="8" cy="8" r="3.6" fill="currentColor" /></svg>
  if (tone === 'offline') return <svg {...common}><circle cx="8" cy="8" r="3.4" fill="none" stroke="currentColor" strokeWidth="1.5" /></svg>
  if (tone === 'draft') return <svg {...common}><circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" strokeWidth="1.5" strokeDasharray="2.6 2.4" /></svg>
  if (tone === 'working') return <svg {...common}><circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" strokeWidth="1.5" /><path d="M8 4.2a3.8 3.8 0 0 1 0 7.6z" fill="currentColor" /></svg>
  // Waiting on you is Lucide's bell; in the sidebar it rings (see .pro-status.needs in professional.css).
  if (tone === 'needs') return <svg {...common} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round"><g className="pro-bell"><path d="M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326" /><path className="pro-bell-clapper" d="M10.268 21a2 2 0 0 0 3.464 0" /></g></svg>
  if (tone === 'limited') return <svg {...common}><circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" strokeWidth="1.5" /><path d="M5.4 8h5.2" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>
  // Failed keeps still and its cross fades in and out (owner, 14 December 2026: "the X itself inside should be
  // animated, like fading in and out … it shouldn't wiggle"). The cross is its own HTML layer, so the infinite fade runs
  // on an HTML element, not inside the SVG.
  if (tone === 'bad') return <><svg {...common}><circle cx="8" cy="8" r="7" fill="currentColor" /></svg><span className="pro-status-cross" aria-hidden="true"><svg {...common}><path d="M5.6 5.6l4.8 4.8M10.4 5.6l-4.8 4.8" stroke="var(--pro-badge-ink)" strokeWidth="1.6" strokeLinecap="round" /></svg></span></>
  return <svg {...common}><circle cx="8" cy="8" r="7" fill="currentColor" /><path d="M5 8.2l2.3 2.3L11.2 6" fill="none" stroke="var(--pro-badge-ink)" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" /></svg>
}

const STATUS_FADE_MS = 160

/** The status as its icon alone (owner, 25 November 2026): the word is its tooltip and accessible name. Working spins;
 *  waiting on you, failed and limited pulse, so what needs a look moves and what is done keeps still. Nothing to report
 *  draws nothing; the tick fades out when its result has been read. */
export function ProStatusIcon({ tone, label }: { tone: ProTone; label: string }) {
  const [leaving, setLeaving] = useState(false)
  const [shown, setShown] = useState(tone)
  if (shown !== tone) { setShown(tone); setLeaving(shown === 'done' && tone === 'idle') }
  useEffect(() => {
    if (!leaving) return
    const timer = window.setTimeout(() => setLeaving(false), STATUS_FADE_MS)
    return () => window.clearTimeout(timer)
  }, [leaving])
  if (tone === 'idle') return leaving ? <span className="pro-status done leaving" aria-hidden="true"><span className="pro-status-glyph"><Icon tone="done" /></span></span> : null
  if (tone === 'open') return <span className="pro-status-steps" aria-label={`Stopped with ${label} steps done`} role="img">{label}</span>
  // The word shows at once in Retinue's own tooltip, in both modes (owner, 29 November 2026).
  return <Tip text={label} className="pro-status-tip"><span className={`pro-status ${tone}`} role="img" aria-label={label}><span className="pro-status-glyph"><Icon tone={tone} /></span></span></Tip>
}

export function ProBadge({ tone, label }: { tone: ProTone; label: string }) {
  return <span className={`pro-badge ${tone}`}>{tone === 'bad' ? <span className="pro-status-glyph pro-bad-glyph"><Icon tone={tone} /></span> : <Icon tone={tone} />}{label}{tone === 'working' && <span className="pro-dots" aria-hidden="true"><i /><i /><i /></span>}</span>
}
