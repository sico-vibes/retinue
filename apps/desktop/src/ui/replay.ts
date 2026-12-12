// Applying a replay without freezing the window (10 December 2026, reliability
// audit item 14). `events.replay` answers up to 1,000 events; a window that was
// away for a while used to fold all of them into one state update, which is one
// long task on the main thread. The helpers here page through the replay and
// apply it in chunks, publishing between chunks so the browser can paint.
import { applyEvent, type DaemonEvent, type Snapshot } from '../types'

/** Events applied between two paints. Small enough that one chunk is a few milliseconds of reducer. */
export const REPLAY_CHUNK = 200
/** The daemon's own page size for `events.replay` (crates/retinue-daemon/src/router.rs). */
export const REPLAY_PAGE = 1000
/** A replay older than this many pages is treated as "take a snapshot instead". */
export const REPLAY_MAX_PAGES = 50

export type ReplayAnswer = { events?: DaemonEvent[]; replayAvailable?: boolean }
export type ReplayPlan = { events: DaemonEvent[]; freshSnapshot: boolean }

/** Split events into the batches the window applies between paints. */
export function replayChunks(events: readonly DaemonEvent[], size = REPLAY_CHUNK): DaemonEvent[][] {
  if (size <= 0) return events.length ? [[...events]] : []
  const chunks: DaemonEvent[][] = []
  for (let index = 0; index < events.length; index += size) chunks.push(events.slice(index, index + size))
  return chunks
}

/** Fold one batch into the snapshot. The same reducer the live path uses. */
export function reduceReplay(snapshot: Snapshot, events: readonly DaemonEvent[]): Snapshot {
  return events.reduce((state, event) => applyEvent(state, event), snapshot)
}

/**
 * Read every page after `after`. A cursor the daemon has already trimmed asks
 * for a fresh snapshot instead of a replay, and so does a replay that would need
 * more pages than `maxPages` — either way the window must not pretend it caught up.
 */
export async function readReplay(
  read: (after: number) => Promise<ReplayAnswer>,
  after: number,
  maxPages = REPLAY_MAX_PAGES,
): Promise<ReplayPlan> {
  const events: DaemonEvent[] = []
  let cursor = Math.max(0, Math.trunc(after))
  for (let page = 0; page < maxPages; page += 1) {
    const answer = await read(cursor)
    if (answer?.replayAvailable === false) return { events: [], freshSnapshot: true }
    const batch = Array.isArray(answer?.events) ? answer.events : []
    events.push(...batch)
    if (batch.length < REPLAY_PAGE) return { events, freshSnapshot: false }
    const last = batch.at(-1)?.sequence
    cursor = typeof last === 'number' && last > cursor ? last : cursor + batch.length
  }
  return { events: [], freshSnapshot: true }
}

/** Wait for one paint: the next animation frame where there is one. */
export function nextFrame(): Promise<void> {
  if (typeof window !== 'undefined' && typeof window.requestAnimationFrame === 'function') {
    return new Promise((resolve) => { window.requestAnimationFrame(() => resolve()) })
  }
  return new Promise((resolve) => { setTimeout(resolve, 0) })
}

/**
 * Apply a replay in chunks, calling `publish` with each intermediate snapshot so
 * the window paints between them. `each` runs per event for the side effects
 * that hang off an event (loading an open transcript, refreshing an applied
 * model); it is called once per chunk, with that chunk's events.
 */
export async function applyReplay(
  snapshot: Snapshot,
  events: readonly DaemonEvent[],
  publish: (state: Snapshot) => void,
  options: { each?: (events: readonly DaemonEvent[]) => void; yieldFrame?: () => Promise<void>; chunk?: number } = {},
): Promise<Snapshot> {
  const yieldFrame = options.yieldFrame ?? nextFrame
  const chunks = replayChunks(events, options.chunk ?? REPLAY_CHUNK)
  if (!chunks.length) return snapshot
  let state = snapshot
  for (let index = 0; index < chunks.length; index += 1) {
    const chunk = chunks[index]
    state = reduceReplay(state, chunk)
    publish(state)
    options.each?.(chunk)
    if (index < chunks.length - 1) await yieldFrame()
  }
  return state
}
