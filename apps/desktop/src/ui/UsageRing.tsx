// The usage ring (owner, 13 December 2026: "circles with a subtle animation … a circle split in half and the provider
// logo in the middle; top half is the session, bottom half is the weekly … a weekly-only provider gets one circle",
// after Codex's circular usage mark). Not a copy of Codex's or T3 Code's drawing: one SVG, two half arcs read
// clockwise (the session fills the top from left to right, the weekly continues round the bottom), a small gap where
// they meet, the provider's logo in the middle. Each arc draws in from empty when it first shows and eases to a new
// reading; reduced motion shows it at once. Colours follow the composer's context ring: calm, then warning, then
// critical by how much is used, whatever the owner chose to read (left or used).
import type { CSSProperties } from 'react'
import { ProviderLogo } from './providerBrand'
import { quotaTone, type QuotaWindowRow } from './quotaModel'
import './usageRing.css'

/** Degrees left open at each joint between the two halves. */
const GAP = 9

function point(c: number, r: number, degrees: number) {
  const radians = (degrees * Math.PI) / 180
  return `${(c + r * Math.cos(radians)).toFixed(3)} ${(c - r * Math.sin(radians)).toFixed(3)}`
}

/** An arc from one angle to another, clockwise on screen (angles counter-clockwise from 3 o'clock, as in maths). */
function arc(c: number, r: number, from: number, to: number) {
  const large = Math.abs(from - to) > 180 ? 1 : 0
  return `M ${point(c, r, from)} A ${r} ${r} 0 ${large} 1 ${point(c, r, to)}`
}

function Segment({ d, value, tone, delay }: { d: string; value: number; tone: string; delay: number }) {
  const shown = Math.max(0, Math.min(100, Math.round(value)))
  return <>
    <path className="usage-ring-track" d={d} pathLength={100} />
    <path className={`usage-ring-value tone-${tone}${shown === 0 ? ' is-empty' : ''}`} d={d} pathLength={100} style={{ strokeDashoffset: 100 - shown, animationDelay: `${delay}ms` } as CSSProperties} />
  </>
}

/**
 * `windows` is the session first and the weekly second; with one window the ring is whole. `fill` gives the share each
 * arc shows (remaining or used, as the owner reads it), and the tone always follows what is used.
 */
export function UsageRing({ provider, windows, fill, size = 44, label }: { provider: string; windows: readonly QuotaWindowRow[]; fill: (window: QuotaWindowRow) => number; size?: number; label?: string }) {
  const stroke = size >= 40 ? 4 : 3
  const c = size / 2
  const r = c - stroke / 2 - 0.5
  const [first, second] = windows
  const logo = Math.round(size * 0.4)
  return <span className="usage-ring" style={{ width: size, height: size }} role={label ? 'img' : undefined} aria-label={label} aria-hidden={label ? undefined : true}>
    <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} focusable="false" style={{ strokeWidth: stroke }}>
      {first && !second && <Segment d={arc(c, r, 90, -269.99)} value={fill(first)} tone={quotaTone(first.usedPercent)} delay={0} />}
      {first && second && <>
        <Segment d={arc(c, r, 180 - GAP, GAP)} value={fill(first)} tone={quotaTone(first.usedPercent)} delay={0} />
        <Segment d={arc(c, r, -GAP, -180 + GAP)} value={fill(second)} tone={quotaTone(second.usedPercent)} delay={140} />
      </>}
    </svg>
    <span className="usage-ring-logo"><ProviderLogo provider={provider} size={logo} /></span>
  </span>
}
