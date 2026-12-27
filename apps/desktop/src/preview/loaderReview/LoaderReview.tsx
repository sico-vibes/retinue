// The dynamic loader, for review (owner, 14 December 2026: "show me a review of what we will be calling a dynamic loader,
// which is similar to Claude Code for the desktop app … changes based on what it's doing"). The top is the real
// working line (WorkingMark) playing a scripted turn; below, every loader large, with what it stands for.
import { useEffect, useState } from 'react'
import { ThinkingLoader } from '../../ui/kits/amicro/thinking-loaders/ThinkingLoaders'
import { THINKING_LOADER_IDS, THINKING_LOADER_LABELS, type ThinkingLoaderId } from '../../ui/kits/amicro/thinking-loaders/ids'
import { THINKING_LOADER_BY_ACTIVITY, type TurnActivity } from '../../ui/turnIndicators'
import { WorkingMark } from '../../ui/WorkingMark'
import type { DoingKind } from '../../ui/doingNow'

type Beat = { activity: TurnActivity; label: string }
const SCRIPT: readonly Beat[] = [
  { activity: 'starting', label: 'Starting Ada…' },
  { activity: 'thinking', label: 'Thinking' },
  { activity: 'read', label: 'Reading src/ui/WorkingMark.tsx' },
  { activity: 'search', label: 'Searching for thinkingLoaderFor' },
  { activity: 'edit', label: 'Editing turnIndicators.ts' },
  { activity: 'command', label: 'Running npm test -- turnIndicators' },
  { activity: 'web', label: 'Searching the web for amicro loaders' },
  { activity: 'tool', label: 'Calling Linear: list issues' },
  { activity: 'thinking', label: 'Thinking' },
  { activity: 'waiting', label: 'Waiting for your approval' },
  { activity: 'working', label: 'Ada is working' },
]
const BEAT_MS = 2600
const DOING = new Set<TurnActivity>(['read', 'search', 'edit', 'command', 'web', 'tool'])

const WORDS: Record<TurnActivity, string> = { starting: 'Starting', thinking: 'Thinking', read: 'Reading', search: 'Searching files', edit: 'Editing', command: 'Running a command', web: 'On the web', tool: 'Using a tool', waiting: 'Waiting for you', working: 'Working' }
const STANDS_FOR = Object.fromEntries(Object.entries(THINKING_LOADER_BY_ACTIVITY).map(([activity, id]) => [id, WORDS[activity as TurnActivity]])) as Partial<Record<ThinkingLoaderId, string>>

const TURN_START = new Date(Date.now() - 42_000).toISOString()

export function LoaderReview() {
  const [beat, setBeat] = useState(0)
  const [playing, setPlaying] = useState(true)
  useEffect(() => {
    if (!playing) return
    const timer = window.setInterval(() => setBeat((index) => (index + 1) % SCRIPT.length), BEAT_MS)
    return () => window.clearInterval(timer)
  }, [playing])
  const current = SCRIPT[beat]!
  const step = DOING.has(current.activity) ? { kind: current.activity as DoingKind, label: current.label } : null
  const swap = (key: 'style' | 'theme', value: string) => { const params = new URLSearchParams(location.search); params.set(key, value); location.search = params.toString() }
  const root = document.documentElement.dataset
  return <main className="lr">
    <header className="lr-head">
      <div><h1>The dynamic loader</h1><p>The mark beside a working turn changes with what the agent is doing, as Claude's desktop app does. Thirteen loaders are from Amicro (MIT); Popping dots is Retinue's own.</p></div>
      <div className="lr-controls">
        <button type="button" onClick={() => swap('style', root.style === 'stone' ? 'haze' : 'stone')}>{root.style === 'stone' ? 'Stone' : 'Haze'}</button>
        <button type="button" onClick={() => swap('theme', root.theme === 'light' ? 'dark' : 'light')}>{root.theme === 'light' ? 'Light' : 'Dark'}</button>
      </div>
    </header>

    <section className="lr-stage" aria-label="A turn, playing">
      <div className="lr-turn">
        <div className="lr-bubble">Make the thinking loader follow what the agent is doing.</div>
        <div className="working-indicator lr-line"><WorkingMark label={current.label} kind={step?.kind ?? null} since={TURN_START} activity={current.activity} turnId="review-turn" /></div>
      </div>
      <ol className="lr-script">
        {SCRIPT.map((item, index) => <li key={index}><button type="button" className={index === beat ? 'is-now' : ''} onClick={() => { setBeat(index); setPlaying(false) }}>
          <ThinkingLoader id={THINKING_LOADER_BY_ACTIVITY[item.activity]} />
          <span>{WORDS[item.activity]}</span>
        </button></li>)}
      </ol>
      <button type="button" className="lr-play" onClick={() => setPlaying((value) => !value)}>{playing ? 'Pause' : 'Play'}</button>
    </section>

    <section aria-label="Every loader">
      <h2>All fourteen</h2>
      <ul className="lr-grid">
        {THINKING_LOADER_IDS.map((id) => <li key={id} className={STANDS_FOR[id] ? 'is-mapped' : ''}>
          <span className="lr-big"><ThinkingLoader id={id} /></span>
          <span className="lr-row"><ThinkingLoader id={id} /><ThinkingLoader id={id} className="lr-tiny" /></span>
          <strong>{THINKING_LOADER_LABELS[id]}</strong>
          <small>{STANDS_FOR[id] ?? 'Random each prompt'}</small>
        </li>)}
      </ul>
    </section>
  </main>
}
