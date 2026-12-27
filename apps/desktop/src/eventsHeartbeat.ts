// A page cannot see a WebSocket ping, and after sleep or a network change a dead connection still looks open. The
// daemon therefore sends `daemon.heartbeat` every 15 seconds (23 December 2026). Once one has arrived, silence for
// three of them means the connection is gone. A daemon too old to send any is never judged.
export const HEARTBEAT_EVENT = 'daemon.heartbeat'
export const EVENTS_SILENCE_MS = 45_000
/** The desktop shell's own limit for one call, so a lost connection cannot leave a button busy for ever. */
export const CALL_LIMIT_MS = 60_000

type Timers = { set: (handler: () => void, ms: number) => unknown; clear: (timer: never) => void }
const browserTimers: Timers = { set: (handler, ms) => setTimeout(handler, ms), clear: (timer) => clearTimeout(timer) }

export function watchForSilence(onSilent: () => void, timers: Timers = browserTimers) {
  let armed = false
  let timer: unknown = null
  const stop = () => { if (timer !== null) timers.clear(timer as never); timer = null }
  return {
    /** Call for every message on the socket. */
    heard(type: unknown) {
      if (type === HEARTBEAT_EVENT) armed = true
      if (!armed) return
      stop()
      timer = timers.set(() => { timer = null; onSilent() }, EVENTS_SILENCE_MS)
    },
    stop,
  }
}

/** Ends a call that got no answer in time. Undefined where the browser cannot (then the call waits as before). */
export const callLimit = () => typeof AbortSignal !== 'undefined' && 'timeout' in AbortSignal ? AbortSignal.timeout(CALL_LIMIT_MS) : undefined
