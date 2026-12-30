// Retinue Web's connection to the daemon (owner, 28 November 2026; AGENTS.md "Retinue Web").
// The page is served by the daemon's own loopback listener, so every call is same-origin:
//   POST /web/signin  {token}            the one-time link's credential, exchanged for an HttpOnly cookie
//   GET  /web/me                         whether this browser is signed in
//   POST /web/signout                    end this browser's session
//   POST /v1/rpc      {v,id,method,params} the daemon's own envelope, the cookie instead of the capability
//   GET  /v1/events   WebSocket, first message {v, afterSequence}, then the daemon's events
// The page never holds a token: the cookie is HttpOnly and the link's credential is read from the URL
// fragment once, sent once, and removed from the address bar before anything else runs.
import type { DaemonEvent, JsonRecord } from '../types'
import { callLimit, HEARTBEAT_EVENT, watchForSilence } from '../eventsHeartbeat'

export const PROTOCOL_VERSION = 1
export type WebConnectionStatus = 'connecting' | 'online' | 'reconnecting' | 'offline' | 'signed_out'
export type WebSession = { id: string; name: string; createdAt: string; lastSeenAt?: string | null }

/** The error a call rejects with: the daemon's code and plain message, as `tauri.ts` callers already read them. */
export class WebRpcError extends Error {
  constructor(readonly code: string, message: string) { super(`${code}: ${message}`) }
}

const signedOutHandlers = new Set<() => void>()
let signedOut = false
function markSignedOut() {
  if (signedOut) return
  signedOut = true
  for (const handler of [...signedOutHandlers]) handler()
}
/** Called when the daemon says this browser's session ended (revoked, idle or signed out elsewhere). */
export function onSignedOut(handler: () => void): () => void {
  signedOutHandlers.add(handler)
  if (signedOut) handler()
  return () => { signedOutHandlers.delete(handler) }
}

async function readJson(response: Response): Promise<JsonRecord> {
  try { return await response.json() as JsonRecord } catch { return {} }
}

/** The credential in `#token=…`, removed from the address bar at once (and so from history). */
export function takeLinkToken(location: Pick<Location, 'hash' | 'pathname' | 'search'> = window.location): string | null {
  const match = /(?:^#|&)token=([A-Za-z0-9_-]{32,128})(?:&|$)/.exec(location.hash)
  if (!location.hash) return null
  try { window.history.replaceState(null, '', `${location.pathname}${location.search}`) } catch { /* the hash stays; it is single use */ }
  return match ? match[1] : null
}

/** Exchange a link's credential for this browser's session cookie. */
export async function signIn(token: string): Promise<WebSession> {
  const response = await fetch('/web/signin', { method: 'POST', credentials: 'same-origin', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ token }) })
  const body = await readJson(response)
  if (!response.ok || body.ok !== true) {
    const error = (body.error ?? {}) as JsonRecord
    throw new WebRpcError(String(error.code ?? 'unauthorized'), String(error.message ?? 'This sign-in link has expired or was already used.'))
  }
  signedOut = false
  return body.session as WebSession
}

export async function me(): Promise<WebSession | null> {
  const response = await fetch('/web/me', { credentials: 'same-origin', cache: 'no-store' })
  const body = await readJson(response)
  if (response.ok && body.signedIn === true) { signedOut = false; return body.session as WebSession }
  return null
}

export async function signOut(): Promise<void> {
  try { await fetch('/web/signout', { method: 'POST', credentials: 'same-origin' }) } finally { markSignedOut() }
}

let nextId = 0
export async function rpc<T>(method: string, params: JsonRecord = {}): Promise<T> {
  const id = `web-${Date.now().toString(36)}-${(nextId += 1)}`
  let response: Response
  try {
    response = await fetch('/v1/rpc', { method: 'POST', credentials: 'same-origin', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ v: PROTOCOL_VERSION, id, method, params }), signal: callLimit() })
  } catch {
    throw new WebRpcError('unavailable', 'Retinue is not reachable. Is the desktop app still running?')
  }
  const body = await readJson(response)
  if (response.status === 401) {
    markSignedOut()
    throw new WebRpcError('unauthorized', 'This browser is signed out of Retinue Web.')
  }
  if (body.ok === true) return body.result as T
  const error = (body.error ?? {}) as JsonRecord
  throw new WebRpcError(String(error.code ?? 'internal'), String(error.message ?? 'The request failed.'))
}

/** Backoff probe clocks (29 December 2026, T3 PR 64147): about once a second, with jitter. */
export const EARLY_PROBE_MS = 1_000
export const EARLY_PROBE_JITTER_MS = 250
/** The fast probe runs only for the first minute after the connection was lost. */
export const EARLY_PROBE_WINDOW_MS = 60_000

/** One event socket for the page, reconnecting with backoff and resuming after the last sequence it saw. */
export function openEvents(handlers: { onEvent: (event: DaemonEvent) => void; onStatus: (status: WebConnectionStatus) => void; onResync: () => void }, startAfter: () => number): () => void {
  let socket: WebSocket | null = null
  let stopped = false
  let attempt = 0
  let timer: ReturnType<typeof setTimeout> | null = null
  let probeTimer: ReturnType<typeof setTimeout> | null = null
  let after = 0
  /** When the current outage began; null while connected. */
  let lostAt: number | null = null
  const clearProbe = () => { if (probeTimer) { clearTimeout(probeTimer); probeTimer = null } }
  const pageHidden = () => typeof document !== 'undefined' && document.hidden === true
  const pageOffline = () => typeof navigator !== 'undefined' && navigator.onLine === false
  const probeWindowOpen = () => lostAt !== null && Date.now() - lostAt < EARLY_PROBE_WINDOW_MS
  const mayProbe = () => !stopped && !signedOut && socket === null && !pageHidden() && !pageOffline() && probeWindowOpen()
  // A cheap safe read that says whether the daemon answers again. A refused
  // session keeps the backoff; the page hidden or offline stops probing.
  const probe = async (): Promise<'up' | 'refused' | 'wait'> => {
    try {
      const response = await fetch('/web/me', { method: 'GET', credentials: 'same-origin' })
      if (response.status === 401 || response.status === 403) return 'refused'
      if (!response.ok) return 'wait'
      const body = await response.json() as { signedIn?: unknown } | null
      return body && body.signedIn === true ? 'up' : 'wait'
    } catch {
      return 'wait'
    }
  }
  const scheduleProbe = () => {
    clearProbe()
    if (!mayProbe()) return
    const jitter = Math.floor(Math.random() * EARLY_PROBE_JITTER_MS)
    probeTimer = setTimeout(() => {
      probeTimer = null
      if (!mayProbe()) return
      void probe().then((answer) => {
        if (!mayProbe()) return
        if (answer === 'up') {
          if (timer) { clearTimeout(timer); timer = null }
          connect()
        } else if (answer === 'wait') {
          scheduleProbe()
        }
      })
    }, EARLY_PROBE_MS + jitter)
  }
  // Coming back to the page or the network is a wake: start the fast-probe
  // window again instead of staying on the normal backoff for minutes.
  const wake = () => {
    if (stopped || signedOut || socket !== null || pageHidden() || pageOffline()) return
    lostAt = Date.now()
    scheduleProbe()
  }
  const doc = typeof document !== 'undefined' ? document : null
  const win = typeof window !== 'undefined' ? window : null
  doc?.addEventListener?.('visibilitychange', wake)
  win?.addEventListener?.('online', wake)
  const connect = () => {
    if (stopped) return
    clearProbe()
    if (signedOut) { handlers.onStatus('signed_out'); return }
    handlers.onStatus(attempt === 0 ? 'connecting' : 'reconnecting')
    after = Math.max(after, startAfter())
    const url = `${window.location.protocol === 'https:' ? 'wss' : 'ws'}://${window.location.host}/v1/events`
    const next = new WebSocket(url)
    socket = next
    const closed = () => {
      silence.stop()
      if (socket !== next || stopped) return
      socket = null
      // A refused upgrade looks like a close: ask whether the session ended before retrying.
      void me().then((session) => { if (!session) markSignedOut() }).catch(() => undefined).finally(() => {
        if (stopped) return
        if (signedOut) { handlers.onStatus('signed_out'); return }
        attempt += 1
        handlers.onStatus(attempt > 5 ? 'offline' : 'reconnecting')
        if (lostAt === null) lostAt = Date.now()
        timer = setTimeout(connect, Math.min(15_000, 500 * 2 ** Math.min(attempt, 5)))
        scheduleProbe()
      })
    }
    // A dead connection may take minutes to close, so its end is not waited for.
    const silence = watchForSilence(() => { closed(); next.close() })
    next.onopen = () => { attempt = 0; lostAt = null; clearProbe(); next.send(JSON.stringify({ v: PROTOCOL_VERSION, afterSequence: after })); handlers.onStatus('online') }
    next.onmessage = (message) => {
      let event: DaemonEvent
      try { event = JSON.parse(String(message.data)) as DaemonEvent } catch { return }
      if (socket !== next) return
      silence.heard(event.type)
      if (event.type === HEARTBEAT_EVENT) return
      if (event.type === 'replay.gap') { handlers.onResync(); handlers.onEvent(event); return }
      // Lane W (28 November 2026): a live terminal frame carries the current global sequence, not its
      // own; resuming from it would skip persisted events. It is delivered and leaves `after` alone.
      if (event.live !== true && typeof event.sequence === 'number' && event.sequence > after) after = event.sequence
      handlers.onEvent(event)
    }
    next.onclose = closed
  }
  connect()
  return () => {
    stopped = true
    clearProbe()
    if (timer) clearTimeout(timer)
    socket?.close()
    socket = null
    doc?.removeEventListener?.('visibilitychange', wake)
    win?.removeEventListener?.('online', wake)
  }
}
