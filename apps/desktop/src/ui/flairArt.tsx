// Drawings for the page banners (owner, 10 December 2026: "change the animations into something that is relevant to the
// page itself … create more banners of that style for more pages"). Each is drawn the way designme.dev's Banner draws its
// own four: an isometric line drawing on a dashed floor, 240 by 160, whose lines draw themselves in (dm-ln), whose floor
// fades in (dm-gd), whose faces wear the banner's fill (dm-pl) so what is in front hides what is behind, and whose parts
// lift apart under the pointer by their depth (dm-z). The drawings are Retinue's own, written as a few boxes, lines and
// dotted routes, and centred in the frame from their own bounds.
import type { CSSProperties, ReactElement } from 'react'

type P3 = readonly [number, number, number]
type Box = { t: 'box'; at: P3; size: P3; accent?: boolean; lift?: number }
type Floor = { t: 'floor'; from: readonly [number, number]; to: readonly [number, number]; step?: number; z?: number }
type Line = { t: 'line'; points: readonly P3[]; accent?: boolean; closed?: boolean; lift?: number }
type Dots = { t: 'dots'; points: readonly P3[]; lift?: number }
type Part = Box | Floor | Line | Dots

const S = 24
const iso = ([x, y, z]: P3): [number, number] => [(x - y) * S * 0.866, (x + y) * S * 0.5 - z * S]

function boxCorners({ at: [x, y, z], size: [w, d, h] }: Box) {
  return {
    back: iso([x, y, z + h]), right: iso([x + w, y, z + h]), front: iso([x + w, y + d, z + h]), left: iso([x, y + d, z + h]),
    rightB: iso([x + w, y, z]), frontB: iso([x + w, y + d, z]), leftB: iso([x, y + d, z]),
  }
}

function floorLines({ from: [x0, y0], to: [x1, y1], step = 0.75, z = 0 }: Floor): [number, number][][] {
  const lines: [number, number][][] = []
  for (let x = x0; x <= x1 + 1e-6; x += step) lines.push([iso([x, y0, z]), iso([x, y1, z])])
  for (let y = y0; y <= y1 + 1e-6; y += step) lines.push([iso([x0, y, z]), iso([x1, y, z])])
  return lines
}

function points(part: Part): [number, number][] {
  if (part.t === 'box') return Object.values(boxCorners(part))
  if (part.t === 'floor') return floorLines(part).flat()
  return part.points.map(iso)
}

const n = (value: number) => Math.round(value * 10) / 10
const delay = (value: number) => ({ '--dm-d': value }) as CSSProperties
const depth = (value: number) => ({ '--dm-z': value }) as CSSProperties

/** Draws the parts, back to front as given, centred in a 240 by 160 frame. */
export function drawScene(parts: readonly Part[]): ReactElement {
  const all = parts.flatMap(points)
  const xs = all.map(([x]) => x), ys = all.map(([, y]) => y)
  // scaled to fill the frame (with room for the pointer's lift), and centred on its own bounds
  const k = Math.min(208 / (Math.max(...xs) - Math.min(...xs)), 132 / (Math.max(...ys) - Math.min(...ys)), 1.8)
  const dx = 120 - k * (Math.min(...xs) + Math.max(...xs)) / 2, dy = 82 - k * (Math.min(...ys) + Math.max(...ys)) / 2
  const path = (list: readonly [number, number][], closed = false) => `M${list.map(([x, y]) => `${n(x * k + dx)} ${n(y * k + dy)}`).join('L')}${closed ? 'Z' : ''}`
  let order = 0
  const out: ReactElement[] = []
  parts.forEach((part, index) => {
    if (part.t === 'floor') { out.push(<g key={index} className="dm-gds"><path className="dm-gd" d={floorLines(part).map((line) => path(line)).join('')} /></g>); return }
    if (part.t === 'dots') { out.push(<g key={index} className="dm-z" style={depth(part.lift ?? 0)}><path className="dm-dt" d={path(part.points.map(iso))} /></g>); return }
    if (part.t === 'line') { out.push(<g key={index} className="dm-z" style={depth(part.lift ?? 1)}><path className={part.accent ? 'dm-ln dm-ac' : 'dm-ln'} style={delay(order++)} pathLength={1} d={path(part.points.map(iso), part.closed)} /></g>); return }
    const c = boxCorners(part)
    const [w, d] = [part.size[0], part.size[1]]
    const inset = Math.min(w, d) * 0.22
    const [x, y, z] = part.at, top = z + part.size[2]
    out.push(<g key={index} className="dm-z" style={depth(part.lift ?? 0)}>
      <path className="dm-pl" d={path([c.back, c.right, c.rightB, c.frontB, c.leftB, c.left], true)} />
      <path className="dm-ln" style={delay(order++)} pathLength={1} d={path([c.back, c.right, c.front, c.left], true)} />
      <path className="dm-ln" style={delay(order++)} pathLength={1} d={path([c.right, c.rightB, c.frontB, c.leftB, c.left])} />
      <path className="dm-ln" style={delay(order++)} pathLength={1} d={path([c.front, c.frontB])} />
      {part.accent && <path className="dm-ln dm-ac" style={delay(order++)} pathLength={1} d={path([iso([x + inset, y + inset, top]), iso([x + w - inset, y + inset, top]), iso([x + w - inset, y + d - inset, top]), iso([x + inset, y + d - inset, top])], true)} />}
    </g>)
  })
  return <svg viewBox="0 0 240 160" width="240" height="160" focusable="false">{out}</svg>
}

const box = (at: P3, size: P3, more: Partial<Box> = {}): Box => ({ t: 'box', at, size, ...more })
const bars = [0.55, 1.05, 0.8, 1.5, 2.15]

/** The page drawings, by name. */
export const FLAIR_ART = {
  // Usage: bars rising across the floor, with the trend dotted over their tops
  bars: () => drawScene([
    { t: 'floor', from: [0, 0], to: [4.5, 2.25] },
    ...bars.map((h, i) => box([0.3 + i * 0.8, 0.8, 0], [0.55, 0.55, h], { accent: i === bars.length - 1, lift: i === bars.length - 1 ? 2 : 0 })),
    { t: 'dots', points: bars.map((h, i) => [0.575 + i * 0.8, 1.075, h + 0.35] as P3), lift: 1 },
  ]),
  // Appearance: a slab with three swatches in a rising scale and a slider under them
  swatches: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3.75, 2.5] },
    box([0, 0, 0], [3.2, 2, 0.22]),
    ...[0.3, 0.6, 0.95].map((h, i) => box([0.3 + i * 1, 0.35, 0.22], [0.7, 0.7, h], { accent: i === 2, lift: 1 + i })),
    { t: 'line', points: [[0.3, 1.55, 0.22], [2.9, 1.55, 0.22]], lift: 0 },
    box([1.75, 1.4, 0.22], [0.3, 0.3, 0.2], { lift: 1 }),
  ]),
  // Skills: a shelf of upright books, one standing taller
  books: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3.75, 1.75] },
    box([0, 0, 0], [3.4, 1, 0.18]),
    ...[1.3, 1.65, 1.15, 1.85, 1.45, 1.25].map((h, i) => box([0.15 + i * 0.42, 0.1, 0.18], [0.34, 0.8, h], { accent: i === 3, lift: i === 3 ? 2 : 0 })),
    box([2.75, 0.15, 0.18], [0.55, 0.75, 0.22], { lift: 1 }),
  ]),
  // Memory: notes fanned in a stack, the top one written on
  notes: () => drawScene([
    { t: 'floor', from: [-0.75, -0.75], to: [3, 2.25] },
    box([0, 0, 0], [2, 1.4, 0.1]),
    box([0.25, -0.2, 0.45], [2, 1.4, 0.1], { lift: 1 }),
    box([0.5, -0.4, 0.9], [2, 1.4, 0.1], { lift: 2 }),
    { t: 'line', points: [[0.8, -0.1, 1], [2.1, -0.1, 1]], lift: 2, accent: true },
    { t: 'line', points: [[0.8, 0.25, 1], [1.8, 0.25, 1]], lift: 2 },
    { t: 'line', points: [[0.8, 0.6, 1], [2.0, 0.6, 1]], lift: 2 },
  ]),
  // Schedules: a month of tiles, one day raised
  calendar: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3.5, 3.5] },
    box([0, 0, 0], [3, 3, 0.18]),
    ...[0, 1, 2].flatMap((row) => [0, 1, 2].map((col) => ({ row, col }))).sort((a, b) => a.row + a.col - (b.row + b.col))
      .map(({ row, col }) => box([0.15 + col * 0.95, 0.15 + row * 0.95, 0.18], [0.75, 0.75, row === 1 && col === 2 ? 0.75 : 0.12], { accent: row === 1 && col === 2, lift: row === 1 && col === 2 ? 2 : 0 })),
  ]),
  // Tasks: three lanes with cards, one card lifted on its way across
  board: () => drawScene([
    { t: 'floor', from: [-0.5, -0.25], to: [3.75, 3.25] },
    ...[0, 1, 2].map((lane) => box([lane * 1.15, 0, 0], [0.95, 3, 0.1])),
    ...[[0, 0], [0, 1], [0, 2], [1, 0], [1, 1], [2, 0]].map(([lane, slot]) => box([0.12 + lane * 1.15, 0.15 + slot * 0.95, 0.1], [0.7, 0.7, 0.12])),
    box([1.27, 2.05, 0.75], [0.7, 0.7, 0.12], { accent: true, lift: 3 }),
    { t: 'dots', points: [[0.47, 2.4, 0.4], [1.62, 2.4, 0.75]], lift: 1 },
  ]),
  // Remote access (redrawn 13 December 2026, the owner did not like the first): this computer with its screen lit, and a
  // phone held up beside it, the connection arcing between them; under the pointer the route runs.
  devices: () => drawScene([
    { t: 'floor', from: [-0.5, -0.25], to: [4, 2.5] },
    box([0, 0.9, 0], [1.9, 1.2, 0.08]),
    box([0, 0.8, 0.08], [1.9, 0.1, 1.25], { lift: 1 }),
    { t: 'line', points: [[0.25, 0.9, 1.05], [1.0, 0.9, 1.05]], accent: true, lift: 1 },
    { t: 'line', points: [[0.25, 0.9, 0.8], [1.55, 0.9, 0.8]], lift: 1 },
    { t: 'line', points: [[0.25, 0.9, 0.55], [1.3, 0.9, 0.55]], lift: 1 },
    { t: 'dots', points: [[2.05, 1.0, 0.9], [2.45, 0.85, 1.3], [2.85, 0.7, 1.2]], lift: 1 },
    box([3.0, 0.5, 0.15], [0.6, 0.12, 1.15], { accent: true, lift: 2 }),
    { t: 'line', points: [[3.12, 0.62, 1.05], [3.48, 0.62, 1.05]], lift: 2 },
    { t: 'line', points: [[3.12, 0.62, 0.85], [3.4, 0.62, 0.85]], lift: 2 },
  ]),
  // General: a panel of three sliders, one set further than the others
  sliders: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3.5, 2.25] },
    box([0, 0, 0], [3, 1.8, 0.12]),
    ...[0.35, 0.9, 1.45].map((y) => ({ t: 'line', points: [[0.3, y, 0.12], [2.7, y, 0.12]], lift: 0 }) as Line),
    ...[[0.8, 0.35], [2.1, 0.9], [1.3, 1.45]].map(([x, y], i) => box([x - 0.15, y - 0.15, 0.12], [0.3, 0.3, i === 1 ? 0.4 : 0.22], { accent: i === 1, lift: i === 1 ? 2 : 1 })),
  ]),
  // About: the app's tile, with a smaller tile raised on it
  tile: () => drawScene([
    { t: 'floor', from: [-0.75, -0.75], to: [2.75, 2.75] },
    box([0, 0, 0], [2, 2, 0.3]),
    box([0.5, 0.5, 0.3], [1, 1, 0.55], { accent: true, lift: 2 }),
  ]),
  // Accounts: three sign-in cards standing up, the one in use taller
  profiles: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3.5, 1.5] },
    ...[0, 1, 2].map((i) => box([i * 1.05, 0.4, 0], [0.8, 0.1, i === 1 ? 1.35 : 1.05], { accent: i === 1, lift: i === 1 ? 2 : 0 })),
    ...[0, 1, 2].map((i) => ({ t: 'line', points: [[i * 1.05 + 0.25, 0.5, (i === 1 ? 1.35 : 1.05) - 0.3], [i * 1.05 + 0.55, 0.5, (i === 1 ? 1.35 : 1.05) - 0.3]], lift: i === 1 ? 2 : 0 }) as Line),
  ]),
  // Approvals: a gate whose bar is lifting, a route waiting in front of it
  gate: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3.25, 2.25] },
    box([0, 0.6, 0], [0.4, 0.4, 1.3]),
    box([2.3, 0.6, 0], [0.4, 0.4, 1.3]),
    box([0.4, 0.7, 1.0], [1.9, 0.2, 0.15], { accent: true, lift: 3 }),
    { t: 'dots', points: [[1.35, 2.1, 0.05], [1.35, 1.2, 0.05]], lift: 0 },
  ]),
  // Backup: three copies stacked, an arrow going up into the newest
  archive: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3, 2] },
    box([0, 0, 0], [1.6, 1.2, 0.4]),
    box([0, 0, 0.45], [1.6, 1.2, 0.4], { lift: 1 }),
    box([0, 0, 0.9], [1.6, 1.2, 0.4], { accent: true, lift: 2 }),
    { t: 'line', points: [[2.3, 0.6, 0.1], [2.3, 0.6, 1.4]], accent: true, lift: 2 },
    { t: 'line', points: [[2.05, 0.6, 1.15], [2.3, 0.6, 1.4], [2.55, 0.6, 1.15]], accent: true, lift: 2 },
  ]),
  // Chat apps: a phone, and a message rising from it into a bubble
  channels: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3.25, 2] },
    box([0, 0.7, 0], [0.65, 0.12, 1.25], { lift: 1 }),
    { t: 'dots', points: [[0.75, 0.75, 0.95], [1.25, 0.6, 1.2]], lift: 1 },
    box([1.3, 0.2, 1.1], [1.5, 0.9, 0.12], { accent: true, lift: 2 }),
    { t: 'line', points: [[1.55, 0.45, 1.22], [2.45, 0.45, 1.22]], lift: 2 },
    { t: 'line', points: [[1.55, 0.75, 1.22], [2.15, 0.75, 1.22]], lift: 2 },
  ]),
  // Chat: two speech bubbles, the reply raised over the question
  bubbles: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3.25, 2.5] },
    box([0, 0.2, 0.3], [1.7, 1, 0.12], { lift: 1 }),
    { t: 'line', points: [[0.25, 0.5, 0.42], [1.35, 0.5, 0.42]], lift: 1 },
    box([1.1, 1.2, 0.9], [1.7, 1, 0.12], { accent: true, lift: 2 }),
    { t: 'line', points: [[1.35, 1.5, 1.02], [2.45, 1.5, 1.02]], lift: 2 },
    { t: 'line', points: [[1.35, 1.85, 1.02], [2.05, 1.85, 1.02]], lift: 2 },
  ]),
  // Companion: the floating island, hovering over its own shadow
  island: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3.25, 2] },
    { t: 'dots', points: [[0.5, 0.6, 0.02], [2.5, 0.6, 0.02], [2.5, 1.0, 0.02], [0.5, 1.0, 0.02], [0.5, 0.6, 0.02]] },
    box([0.4, 0.5, 0.75], [2.2, 0.6, 0.28], { accent: true, lift: 3 }),
    box([0.6, 0.62, 1.03], [0.35, 0.35, 0.12], { lift: 3 }),
  ]),
  // Computer use: a monitor on its stand, a prompt on the screen
  monitor: () => drawScene([
    { t: 'floor', from: [-0.5, -0.25], to: [2.75, 2.25] },
    box([0.8, 0.9, 0], [0.7, 0.6, 0.08]),
    box([1.05, 1.05, 0.08], [0.2, 0.2, 0.45]),
    box([0, 0.9, 0.53], [2.3, 0.12, 1.4], { lift: 1 }),
    { t: 'line', points: [[0.25, 1.02, 1.6], [0.45, 1.02, 1.45], [0.25, 1.02, 1.3]], accent: true, lift: 1 },
    { t: 'line', points: [[0.6, 1.02, 1.3], [1.2, 1.02, 1.3]], accent: true, lift: 1 },
    { t: 'line', points: [[0.25, 1.02, 0.95], [1.7, 1.02, 0.95]], lift: 1 },
  ]),
  // Connections: two blocks joined by a chain
  links: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3.75, 2] },
    box([0, 0.4, 0], [0.8, 0.8, 0.6]),
    { t: 'line', points: [[0.95, 0.65, 0.25], [1.55, 0.65, 0.25], [1.55, 0.95, 0.25], [0.95, 0.95, 0.25]], closed: true, lift: 1 },
    { t: 'line', points: [[1.4, 0.8, 0.1], [2.1, 0.8, 0.1], [2.1, 0.8, 0.45], [1.4, 0.8, 0.45]], closed: true, accent: true, lift: 2 },
    box([2.3, 0.4, 0], [0.8, 0.8, 0.6], { accent: true, lift: 1 }),
  ]),
  // Health: a heartbeat across a slab
  pulse: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3.75, 1.75] },
    box([0, 0, 0], [3.4, 1.2, 0.1]),
    { t: 'line', points: [[0.2, 0.6, 0.1], [1.1, 0.6, 0.1], [1.3, 0.6, 0.75], [1.55, 0.6, 0.1], [1.75, 0.6, 0.5], [1.95, 0.6, 0.1], [3.2, 0.6, 0.1]], accent: true, lift: 1 },
  ]),
  // Keyboard: a board of keys, one pressed in
  keys: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3.75, 2] },
    box([0, 0, 0], [3.3, 1.55, 0.12]),
    ...[0, 1].flatMap((row) => [0, 1, 2, 3].map((col) => ({ row, col }))).sort((a, b) => a.row + a.col - (b.row + b.col))
      .map(({ row, col }) => box([0.15 + col * 0.8, 0.15 + row * 0.7, 0.12], [0.6, 0.55, row === 0 && col === 2 ? 0.08 : 0.18], { accent: row === 0 && col === 2, lift: row === 0 && col === 2 ? 0 : 1 })),
  ]),
  // CEO: the manager's block raised behind three teammates, routes running to each
  org: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3.5, 3] },
    box([1.2, 0, 0], [0.9, 0.9, 1.2], { accent: true, lift: 2 }),
    { t: 'dots', points: [[1.65, 1.0, 0.05], [0.4, 1.55, 0.05]] },
    { t: 'dots', points: [[1.65, 1.0, 0.05], [1.6, 1.55, 0.05]] },
    { t: 'dots', points: [[1.65, 1.0, 0.05], [2.8, 1.55, 0.05]] },
    ...[0, 1.2, 2.4].map((x) => box([x, 1.65, 0], [0.8, 0.8, 0.5], { lift: 1 })),
  ]),
  // Providers: plans stacked as layers, the one in use on top
  layers: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [2.5, 2.5] },
    box([0, 0, 0], [2, 2, 0.15]),
    box([0.2, 0.2, 0.45], [1.6, 1.6, 0.15], { lift: 1 }),
    box([0.4, 0.4, 0.9], [1.2, 1.2, 0.15], { accent: true, lift: 2 }),
  ]),
  // Secrets: a padlock, its shackle lifting
  lock: () => drawScene([
    { t: 'floor', from: [-0.75, -0.75], to: [2.25, 1.75] },
    box([0, 0, 0], [1.4, 0.6, 1]),
    { t: 'line', points: [[0.3, 0.3, 1], [0.3, 0.3, 1.55], [1.1, 0.3, 1.55], [1.1, 0.3, 1.2]], accent: true, lift: 3 },
    { t: 'line', points: [[0.6, 0.6, 0.65], [0.8, 0.6, 0.65], [0.8, 0.6, 0.35], [0.6, 0.6, 0.35]], closed: true, lift: 0 },
  ]),
  // Telemetry: small readings travelling from the app to where they are counted
  signal: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [4, 1.75] },
    ...[0.35, 0.65, 0.95].map((h, i) => box([i * 0.45, 0.3, 0], [0.3, 0.3, h], { lift: 0 })),
    { t: 'dots', points: [[1.45, 0.45, 0.5], [2.4, 0.45, 0.5]], lift: 1 },
    box([2.6, 0.1, 0], [0.9, 0.7, 0.9], { accent: true, lift: 2 }),
  ]),
  // Updates: a box with the arrow rising out of it
  upgrade: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [2.25, 2.25] },
    box([0, 0, 0], [1.6, 1.6, 0.5]),
    { t: 'line', points: [[0.8, 0.8, 0.6], [0.8, 0.8, 1.85]], accent: true, lift: 3 },
    { t: 'line', points: [[0.5, 0.8, 1.55], [0.8, 0.8, 1.85], [1.1, 0.8, 1.55]], accent: true, lift: 3 },
  ]),
  // Retinue Web: a browser window with its bar and a page in it
  browser: () => drawScene([
    { t: 'floor', from: [-0.5, -0.25], to: [3, 1.75] },
    box([0, 0.5, 0], [2.6, 0.1, 1.7], { lift: 1 }),
    { t: 'line', points: [[0.1, 0.6, 1.45], [2.5, 0.6, 1.45]], lift: 1 },
    { t: 'dots', points: [[0.2, 0.6, 1.58], [0.5, 0.6, 1.58]], lift: 1 },
    { t: 'line', points: [[0.3, 0.6, 1.15], [1.6, 0.6, 1.15]], accent: true, lift: 1 },
    { t: 'line', points: [[0.3, 0.6, 0.85], [2.2, 0.6, 0.85]], lift: 1 },
    { t: 'line', points: [[0.3, 0.6, 0.55], [1.9, 0.6, 0.55]], lift: 1 },
  ]),
  // Machines: two towers, linked
  servers: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [4, 2] },
    box([0, 0, 0], [1, 1, 1.7], { lift: 1 }),
    { t: 'line', points: [[0.2, 1, 1.35], [0.8, 1, 1.35]], lift: 1 },
    { t: 'line', points: [[0.2, 1, 1.05], [0.8, 1, 1.05]], lift: 1 },
    { t: 'dots', points: [[1.15, 0.5, 0.05], [2.35, 0.5, 0.05]] },
    box([2.5, 0, 0], [1, 1, 1.2], { accent: true, lift: 2 }),
    { t: 'line', points: [[2.7, 1, 0.85], [3.3, 1, 0.85]], lift: 2 },
  ]),
  // Vault: a safe with its door and dial
  safe: () => drawScene([
    { t: 'floor', from: [-0.75, -0.75], to: [2.5, 2.5] },
    box([0, 0, 0], [1.75, 1.75, 1.75], { lift: 1 }),
    { t: 'line', points: [[0.2, 1.75, 0.2], [1.55, 1.75, 0.2], [1.55, 1.75, 1.55], [0.2, 1.75, 1.55]], closed: true, lift: 1 },
    { t: 'line', points: [[0.75, 1.75, 0.75], [1.0, 1.75, 0.75], [1.0, 1.75, 1.0], [0.75, 1.75, 1.0]], closed: true, accent: true, lift: 1 },
  ]),
  // Coding agents: four terminal tiles, each with its prompt, one awake
  terminals: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3, 3] },
    ...[[0, 0], [1.3, 0], [0, 1.3], [1.3, 1.3]].map(([x, y], i) => box([x, y, 0], [1.05, 1.05, i === 3 ? 0.7 : 0.3], { accent: false, lift: i === 3 ? 2 : 0 })),
    ...[[0, 0, 0.3], [1.3, 0, 0.3], [0, 1.3, 0.3], [1.3, 1.3, 0.7]].flatMap(([x, y, h], i) => [
      { t: 'line', points: [[x + 0.25, y + 0.3, h], [x + 0.45, y + 0.5, h], [x + 0.25, y + 0.7, h]], accent: i === 3, lift: i === 3 ? 2 : 0 } as Line,
      { t: 'line', points: [[x + 0.55, y + 0.75, h], [x + 0.85, y + 0.75, h]], accent: i === 3, lift: i === 3 ? 2 : 0 } as Line,
    ]),
  ]),
  // Dictation: a voice as a row of bars
  wave: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3.5, 1.25] },
    ...[0.3, 0.7, 1.15, 1.75, 1.15, 0.7, 0.3].map((h, i) => box([i * 0.45, 0.2, 0], [0.28, 0.28, h], { accent: i === 3, lift: i === 3 ? 2 : 0 })),
  ]),
  // Connectors: a hub with four services around it
  hub: () => drawScene([
    { t: 'floor', from: [-0.5, -0.5], to: [3.5, 3.5] },
    box([1.3, 0, 0], [0.6, 0.6, 0.4]),
    box([0, 1.3, 0], [0.6, 0.6, 0.4]),
    { t: 'dots', points: [[1.6, 0.65, 0.05], [1.6, 1.15, 0.05]] },
    { t: 'dots', points: [[0.65, 1.6, 0.05], [1.15, 1.6, 0.05]] },
    box([1.15, 1.15, 0], [0.9, 0.9, 0.8], { accent: true, lift: 2 }),
    { t: 'dots', points: [[2.1, 1.6, 0.05], [2.55, 1.6, 0.05]] },
    { t: 'dots', points: [[1.6, 2.1, 0.05], [1.6, 2.55, 0.05]] },
    box([2.6, 1.3, 0], [0.6, 0.6, 0.4], { lift: 1 }),
    box([1.3, 2.6, 0], [0.6, 0.6, 0.4], { lift: 1 }),
  ]),
} satisfies Record<string, () => ReactElement>

export type FlairArtName = keyof typeof FLAIR_ART

/**
 * What the pointer does to each drawing (owner, 13 December 2026: "the hover over is good, but I want it to be relevant
 * to what we're doing"). Every drawing still pulls apart by depth; on top of that a route runs (flow), a prompt blinks
 * (type) or the highlighted part draws itself again (redraw), whichever fits what the page is about.
 */
export type FlairHover = 'flow' | 'type' | 'redraw' | 'lift'
export const FLAIR_HOVER: Record<FlairArtName, FlairHover> = {
  bars: 'redraw', swatches: 'lift', books: 'lift', notes: 'redraw', calendar: 'lift', board: 'flow', devices: 'flow', servers: 'flow',
  safe: 'lift', terminals: 'type', wave: 'redraw', hub: 'flow', sliders: 'lift', tile: 'lift', profiles: 'lift', gate: 'flow',
  archive: 'redraw', channels: 'flow', bubbles: 'redraw', island: 'lift', monitor: 'type', links: 'redraw', pulse: 'redraw',
  keys: 'type', org: 'flow', layers: 'lift', lock: 'lift', signal: 'flow', upgrade: 'redraw', browser: 'type',
}
