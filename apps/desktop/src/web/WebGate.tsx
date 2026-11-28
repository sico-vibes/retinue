// Retinue Web's front door: the one-time link's credential is exchanged for this browser's session, and the
// main window mounts only once the daemon says this browser is signed in. A revoked or idle session brings
// this screen back. Nothing here is shown in the desktop app (`main.tsx` loads it only in the web build).
import { useEffect, useState, type ReactNode } from 'react'
import { me, onSignedOut, signIn, takeLinkToken } from './webTransport'
import './webGate.css'

type State = { kind: 'checking' } | { kind: 'in' } | { kind: 'out'; note: string | null } | { kind: 'unreachable' }

export default function WebGate({ children }: { children: ReactNode }) {
  const [state, setState] = useState<State>({ kind: 'checking' })
  const [attempt, setAttempt] = useState(0)
  useEffect(() => {
    let live = true
    const token = attempt === 0 ? takeLinkToken() : null
    void (async () => {
      let note: string | null = null
      if (token) {
        try { await signIn(token) } catch { note = 'That sign-in link has expired or was already used. Ask Retinue for a new one.' }
      }
      try {
        const session = await me()
        if (live) setState(session ? { kind: 'in' } : { kind: 'out', note })
      } catch {
        if (live) setState({ kind: 'unreachable' })
      }
    })()
    return () => { live = false }
  }, [attempt])
  useEffect(() => onSignedOut(() => setState({ kind: 'out', note: 'This browser was signed out of Retinue Web.' })), [])

  if (state.kind === 'in') return <>{children}</>
  if (state.kind === 'checking') return <main className="web-gate" aria-busy="true" />
  return <main className="web-gate">
    <section className="web-gate-card" aria-labelledby="web-gate-title">
      <h1 id="web-gate-title">{state.kind === 'unreachable' ? 'Retinue is not reachable' : 'Sign in to Retinue Web'}</h1>
      {state.kind === 'out' && state.note && <p className="web-gate-note" role="status">{state.note}</p>}
      {state.kind === 'unreachable'
        ? <p>Retinue Web runs inside the Retinue app on this computer. Open the app, then try again.</p>
        : <p>Open Retinue on this computer, go to <b>Settings → Web</b> and choose <b>Open in browser</b>. Or run <code>retinued web open</code> in a terminal.</p>}
      <p className="web-gate-small">Each link works once, for five minutes, and only on this computer.</p>
      <button type="button" className="primary-button" onClick={() => { setState({ kind: 'checking' }); setAttempt((value) => value + 1) }}>Try again</button>
    </section>
  </main>
}
