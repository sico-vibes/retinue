// A bot card whose corner is cut around its status badge (prototype, lane G8, 11 December 2026).
//
// The cut is Haz's (@diegohaz) checkbox-card idea: `border-shape: polygon(round …)` traces a concave notch at one
// corner, and every value comes from the badge's size and the gap, so the cut scales with the text it sits in. The
// notch is mirrored to the top-right, where a status badge reads as the card's state.
//
// Nothing here is wired into a screen yet: the only host is the preview page `corner-status.html` and its demo
// entries. `border-radius: var(--corner)` is the fallback for a WebView that does not parse `border-shape`
// (WebView2 158 does; the preview's Chrome 158 does).
import './cornerStatus.css'

export type CornerStatusKind = 'working' | 'waiting' | 'done' | 'error'

const LABELS: Record<CornerStatusKind, string> = { working: 'Working', waiting: 'Waiting for you', done: 'Done', error: 'Error' }

function Glyph({ kind }: { kind: CornerStatusKind }) {
  const common = { viewBox: '0 0 20 20', width: 12, height: 12, 'aria-hidden': true as const }
  if (kind === 'working') return <svg {...common} fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round"><path className="cs-arc" d="M10 4.2a5.8 5.8 0 1 1-5.8 5.8" /></svg>
  if (kind === 'waiting') return <svg {...common} fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round"><path d="M3.1 13.9A.8.8 0 0 0 3.8 15h12.4a.8.8 0 0 0 .6-1.3C15.6 12.3 14.5 11.1 14.5 7.8a4.5 4.5 0 0 0-9 0c0 3.3-1.1 4.5-2.4 6.1" /><path d="M8.3 17.4a2 2 0 0 0 3.4 0" /></svg>
  if (kind === 'error') return <svg {...common} fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round"><path d="M6.4 6.4l7.2 7.2M13.6 6.4l-7.2 7.2" /></svg>
  return <svg {...common} fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round"><path d="M4.6 10.4l3.4 3.4 7.4-7.6" /></svg>
}

/**
 * A card with its top-right corner cut to hold a status badge.
 * `detail` is one quiet line under the name; give it something real ("2 of 4 tests passed"), never a made-up count.
 */
export function CornerStatusCard({ kind, name, detail, selected = false }: {
  kind: CornerStatusKind
  name: string
  detail?: string
  selected?: boolean
}) {
  return <article className={`cs-card cs-${kind}${selected ? ' cs-selected' : ''}`} aria-label={`${name}, ${LABELS[kind]}`}>
    <span className="cs-badge" aria-hidden="true"><Glyph kind={kind} /></span>
    <span className="cs-head"><span className="cs-name">{name}</span><span className="cs-state">{LABELS[kind]}</span></span>
    {detail !== undefined && <span className="cs-detail">{detail}</span>}
  </article>
}
