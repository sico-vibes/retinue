// Stopping a turn, with the answer shown (10 December 2026, reliability audit
// item 5). The main composer went through `doRpc`, which already puts a refusal
// in the window's error line; the companion and the session rail chained
// `.then()` with no catch (an unhandled rejection), and four call sites
// duplicated the logic. One helper now owns the call, reports a failure once,
// and returns whether the daemon accepted the stop.
import { messageOf } from './appText'

export type StopDeps = {
  /** The daemon call, injected so this stays testable without a window. */
  rpc: (method: string, params: Record<string, unknown>) => Promise<unknown>
  /** Reload the snapshot; a failure here is not a failed stop. */
  refresh: () => Promise<unknown> | unknown
  /** Show a failure to the owner (the window's error line in production). */
  report: (message: string) => void
  /** Refresh the tray menu, where one exists. */
  refreshTray?: () => Promise<unknown> | unknown
}

/** Stop a conversation's turn. Returns whether the daemon accepted the stop. */
export async function stopTurn(sessionId: string, deps: StopDeps): Promise<boolean> {
  try {
    await deps.rpc('session.cancel', { sessionId })
  } catch (reason) {
    deps.report(messageOf(reason))
    return false
  }
  // Neither of these decides whether the stop worked: the daemon already said yes,
  // and the next event (or the reconnect poll) settles the snapshot.
  try { await deps.refreshTray?.() } catch { /* chrome */ }
  try { await deps.refresh() } catch { /* the next event settles it */ }
  return true
}
