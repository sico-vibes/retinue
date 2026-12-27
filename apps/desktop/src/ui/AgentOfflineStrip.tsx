// Said once, where the next message is written: the coding agent cannot run, so this employee cannot work, and here is
// the way out. Retinue has no "start" of its own: the button runs the same check that brings a coding agent back.
import { useState } from 'react'
import { CircleAlert } from 'lucide-react'
import type { Runtime } from '../types'
import { Button } from './parts'
import { providerBrand } from './providerBrand'
import { runtimeProblem } from './RuntimeProblemMarker'
import './agentOffline.css'

export type AgentOffline = { text: string; action: string | null }

/** What to say and what to offer, or null when the coding agent can work. A status we do not know stays unnamed. */
export function agentOffline(runtime: Runtime | null | undefined, agentName: string): AgentOffline | null {
  if (!runtime) return { text: `No coding agent is connected, so ${agentName} cannot work.`, action: null }
  const status = String(runtime.status ?? '').toLowerCase()
  if (['online', 'ready', 'available', 'connected'].includes(status)) return null
  const name = providerBrand(runtime.provider).name
  if (status.startsWith('auth') || String(runtime.authState ?? '').toLowerCase() === 'sign_in_failed') return { text: `${name} is signed out, so ${agentName} cannot work.`, action: null }
  if (['offline', 'disconnected', 'stopped'].includes(status)) return { text: `${name} is not running, so ${agentName} cannot work.`, action: `Start ${name}` }
  if (status === 'starting') return { text: `${name} is starting. ${agentName} can work when it is ready.`, action: null }
  const problem = runtimeProblem(runtime)
  return { text: `${name} is not ready, so ${agentName} cannot work.${problem ? ` ${problem.reason}` : ''}`, action: 'Check again' }
}

export function AgentOfflineStrip({ runtime, agentName, onStart, onDetails }: { runtime: Runtime | null | undefined; agentName: string; onStart: () => Promise<unknown>; onDetails: () => void }) {
  const [busy, setBusy] = useState(false)
  const [tried, setTried] = useState(false)
  const state = agentOffline(runtime, agentName)
  if (!state) return null
  const start = async () => {
    setBusy(true)
    try { await onStart() } finally { setBusy(false); setTried(true) }
  }
  return <div className="agent-offline" role="status" data-state="offline">
    <CircleAlert size={14} aria-hidden="true" />
    <p>{state.text}{tried && !busy && state.action ? ' It did not come back; Details says why.' : ''}</p>
    <Button size="s" tone={state.action ? 'quiet' : 'primary'} onClick={onDetails}>Details</Button>
    {state.action && <Button size="s" tone="primary" busy={busy} onClick={() => void start()}>{state.action}</Button>}
  </div>
}
