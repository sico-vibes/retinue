import '../transport/platform' // first, as main.tsx does: tauri reads platform at load and the cycle must settle
import ReactDOM from 'react-dom/client'
import { useEffect, useState } from 'react'
import '../ui/theme.css'
import '../ui/styles.css'
import '../ui/shell.css'
import '../ui/themes/haze.css'
import './cornerStatusPreview.css'
import { applyCorners, cornerPx, isCorners, type Corners } from '../ui/corners'
import { CornerStatusCard, type CornerStatusKind } from '../ui/CornerStatusCard'

// Prototype page for the corner status card (lane G8, 11 December 2026). It is reachable only through the preview's
// demo entries; nothing in the app imports it. Query:
//   ?state=all|working|waiting|done|error   ?style=haze|stone   ?theme=dark|light   ?corners=2|5|9|14|24
//   ?sizes=row,card                         (row shows the cut at a sidebar row's text size)
const params = new URLSearchParams(location.search)
const STATES: CornerStatusKind[] = ['working', 'waiting', 'done', 'error']
const DETAILS: Record<CornerStatusKind, string> = {
  working: 'Run the failing tests',
  waiting: 'Allow “npm test”?',
  done: 'Invoice parser tests',
  error: 'Adapter exited with code 1',
}
const NAMES: Record<CornerStatusKind, string> = { working: 'Ada', waiting: 'Mira', done: 'Grey', error: 'Fifi' }

const style = params.get('style') === 'stone' ? 'stone' : 'haze'
const theme = params.get('theme') === 'light' ? 'light' : 'dark'
const cornersValue: Corners = (() => {
  const raw = params.get('corners')
  const n = raw === null ? NaN : Number(raw)
  return isCorners(n) ? n : 'round'
})()

document.documentElement.dataset.style = style
document.documentElement.dataset.theme = theme
// `?fallback` paints what a WebView without `border-shape` shows: the same card, rounded, badge still in the corner.
if (params.has('fallback')) document.documentElement.dataset.csFallback = ''
applyCorners()

function Page() {
  const asked = params.get('state')
  const [state, setState] = useState<CornerStatusKind | 'all'>(asked !== null && STATES.includes(asked as CornerStatusKind) ? asked as CornerStatusKind : 'all')
  const [px, setPx] = useState(cornerPx(cornersValue))
  const shown: readonly CornerStatusKind[] = state === 'all' ? STATES : [state]
  const set = (next: CornerStatusKind | 'all') => { setState(next); history.replaceState(null, '', `?${new URLSearchParams({ ...Object.fromEntries(params), state: next })}`) }

  useEffect(() => {
    // `--corner` is what the card reads; moving it proves the cut follows the app's radius.
    document.documentElement.style.setProperty('--corner', `${px}px`)
  }, [px])

  return <main className="cs-preview">
    <header className="cs-bar">
      <div className="cs-group" role="group" aria-label="State">
        {(['all', ...STATES] as const).map((value) => <button key={value} type="button" className="secondary-button small" aria-pressed={state === value} onClick={() => set(value)}>{value === 'all' ? 'All states' : value[0].toUpperCase() + value.slice(1)}</button>)}
      </div>
      <label className="cs-group">Corner <input type="range" min={0} max={24} step={1} value={px} onChange={(event) => setPx(Number(event.target.value))} aria-label="Corner size" /><output>{px}px</output></label>
      <span className="cs-note">{style === 'haze' ? 'Haze' : 'Stone'} · {theme} · {CSS.supports('border-shape', 'polygon(round 8px, 0 0, 100% 0, 100% 100%)') ? 'border-shape on' : 'rounded fallback'}</span>
    </header>

    <section className="cs-row" aria-label="Card size">
      {shown.map((kind) => <div key={kind} className="cs-slot"><CornerStatusCard kind={kind} name={NAMES[kind]} detail={DETAILS[kind]} /></div>)}
    </section>

    <section className="cs-row" aria-label="Sidebar row size">
      {shown.map((kind) => <div key={kind} className="cs-slot cs-slot-row"><CornerStatusCard kind={kind} name={NAMES[kind]} detail={DETAILS[kind]} /></div>)}
    </section>

    <section className="cs-row" aria-label="Large text">
      {shown.slice(0, 1).map((kind) => <div key={kind} className="cs-slot cs-slot-large"><CornerStatusCard kind={kind} name={NAMES[kind]} detail={DETAILS[kind]} /></div>)}
      <div className="cs-slot"><CornerStatusCard kind="working" name="Selected" detail="Highlighted while it is open" selected /></div>
    </section>
  </main>
}

ReactDOM.createRoot(document.getElementById('root')!).render(<Page />)
