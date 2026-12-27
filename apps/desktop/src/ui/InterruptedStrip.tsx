// A restart cut this conversation's work off. Opening it does not start it again by itself (owner, 9 November 2026),
// so the way back is said once, where the next message is written. Sending anything else takes its place.
import { useState } from 'react'
import { RotateCw } from 'lucide-react'
import { rpc } from '../tauri'
import { Button } from './parts'
import './agentOffline.css'

export function InterruptedStrip({ sessionId, onError }: { sessionId: string; onError: (message: string) => void }) {
  const [busy, setBusy] = useState(false)
  const resume = async () => {
    setBusy(true)
    try { await rpc('session.resume', { sessionId }) } catch (reason) { onError(reason instanceof Error ? reason.message : String(reason)); setBusy(false) }
  }
  return <div className="agent-offline" role="status" data-state="interrupted">
    <RotateCw size={14} aria-hidden="true" />
    <p>Retinue restarted before this work was finished.</p>
    <Button size="s" tone="primary" busy={busy} onClick={() => void resume()}>Continue</Button>
  </div>
}
