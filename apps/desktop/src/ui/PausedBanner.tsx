// Says that work is being held, with the one way back. "Pause all" holds both the
// scheduled runs and the board's queue; an agent can hold the board alone. Before
// this, nothing in the window showed or ended either (23 December 2026).
import { useState } from 'react'
import { Pause } from 'lucide-react'

/** The settings "Pause all" turns on together, and Resume turns off together. */
export const PAUSE_ALL_SETTINGS = ['automations.paused', 'task.globalPaused'] as const

export function PausedBanner({ schedules, tasks, onResume }: { schedules: boolean; tasks: boolean; onResume: () => Promise<void> }) {
  const [busy, setBusy] = useState(false)
  // Paused schedules alone already show on their own page, beside their switch.
  if (!tasks) return null
  const resume = async () => { setBusy(true); try { await onResume() } finally { setBusy(false) } }
  return <div className="connection-banner" role="status" data-state="paused"><Pause size={13} aria-hidden="true" />
    <span>{schedules ? 'Everything is paused. Queued tasks, scheduled runs and waiting messages start when you resume.' : 'Tasks are paused. Queued tasks start when you resume.'}</span>
    <button type="button" className="ghost-button small" disabled={busy} onClick={() => void resume()}>{busy ? 'Resuming…' : 'Resume'}</button>
  </div>
}
