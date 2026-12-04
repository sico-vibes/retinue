import {
  listenForTerminalChanged, listenForTerminalExit, listenForTerminalGap, listenForTerminalOutput,
  terminalState, type TerminalChanged, type TerminalExit, type TerminalOutput,
} from '../tauri'

/**
 * One listener set for every terminal, fed by the daemon's live frames.
 *
 * The daemon owns the shell now (28 November 2026), so a view that mounts late, a reloaded page or a
 * second window is repainted from `terminal.state` rather than from a held buffer alone: output can
 * arrive before a view has mounted, so it is held, bounded and only kept if it is newer than the
 * replay the ring already contains. A `terminal.gap` means frames were dropped and the screen is
 * repainted from the ring.
 */
type Sink = { write: (data: string) => void; exit: (exit: TerminalExit) => void }
type Chunk = { seq: number; data: string }
type Attached = { sink: Sink; lastSeq: number }

const HELD_LIMIT = 512 * 1024
const CLEAR_SCREEN = '\u001b[2J\u001b[3J\u001b[H'
const sinks = new Map<string, Attached>()
const held = new Map<string, { chunks: Chunk[]; size: number; exit: TerminalExit | null }>()
const resyncing = new Set<string>()
let started: Promise<void> | null = null

function hold(id: string): { chunks: Chunk[]; size: number; exit: TerminalExit | null } {
  const entry = held.get(id) ?? { chunks: [], size: 0, exit: null }
  held.set(id, entry)
  return entry
}

function route(output: TerminalOutput) {
  const attached = sinks.get(output.id)
  if (attached && !resyncing.has(output.id)) {
    // The ring's snapshot may already contain this frame; the sequence says which is newer.
    if (output.seq <= attached.lastSeq) return
    attached.lastSeq = output.seq
    attached.sink.write(output.data)
    return
  }
  const entry = hold(output.id)
  entry.chunks.push({ seq: output.seq, data: output.data })
  entry.size += output.data.length
  // Drop the oldest output rather than grow without bound while nobody is looking.
  while (entry.size > HELD_LIMIT && entry.chunks.length > 1) entry.size -= entry.chunks.shift()!.data.length
}

function routeExit(exit: TerminalExit) {
  const attached = sinks.get(exit.id)
  if (attached) { sinks.delete(exit.id); attached.sink.exit(exit); return }
  hold(exit.id).exit = exit
}

/** A closed terminal is ended for every window still showing it (another tab, say). */
function routeChanged(change: TerminalChanged) {
  if (change.status !== 'closed') return
  const attached = sinks.get(change.id)
  held.delete(change.id)
  if (!attached) return
  sinks.delete(change.id)
  attached.sink.exit({ id: change.id, exitCode: null })
}

/** Output held while the view was away, kept only if the ring's replay does not already carry it. */
function flushHeld(id: string, attached: Attached) {
  const entry = held.get(id)
  held.delete(id)
  if (!entry) return
  for (const chunk of entry.chunks) {
    if (chunk.seq <= attached.lastSeq) continue
    attached.lastSeq = chunk.seq
    attached.sink.write(chunk.data)
  }
  if (entry.exit) { sinks.delete(id); attached.sink.exit(entry.exit) }
}

/** Repaint one attached view from the ring, after a gap or on a second window's first paint. */
function repaint(id: string) {
  const attached = sinks.get(id)
  if (!attached || resyncing.has(id)) return
  resyncing.add(id)
  void terminalState(id).then((state) => {
    if (sinks.get(id) !== attached) return
    attached.sink.write(CLEAR_SCREEN)
    attached.lastSeq = state.seq
    if (state.history) attached.sink.write(state.history)
    resyncing.delete(id)
    flushHeld(id, attached)
  }).catch(() => undefined).finally(() => {
    if (sinks.get(id) === attached || !sinks.has(id)) resyncing.delete(id)
  })
}

/** Idempotent; the listeners live as long as the window. */
export function startTerminalHub(): Promise<void> {
  if (started) return started
  let pending: Promise<void> | null = null
  pending = (async () => {
    const results = await Promise.allSettled([
      listenForTerminalOutput(route),
      listenForTerminalExit(routeExit),
      listenForTerminalGap((gap) => repaint(gap.id)),
      listenForTerminalChanged(routeChanged),
    ])
    if (results.some((result) => result.status === 'rejected')) {
      for (const result of results) {
        if (result.status === 'fulfilled') result.value()
      }
      if (started === pending) started = null
    }
  })()
  started = pending
  return pending
}

/**
 * Attach one view. The ring's last screen is written first (a reloaded page or a second window sees
 * the real terminal), then anything that arrived while it was being fetched.
 */
export function attachTerminal(id: string, sink: Sink): () => void {
  const attached: Attached = { sink, lastSeq: 0 }
  sinks.set(id, attached)
  resyncing.add(id)
  void terminalState(id).then((state) => {
    if (sinks.get(id) !== attached) { if (!sinks.has(id)) resyncing.delete(id); return }
    attached.lastSeq = state.seq
    if (state.history) sink.write(state.history)
    resyncing.delete(id)
    flushHeld(id, attached)
  }).catch(() => {
    // A terminal the daemon no longer has (a restart) keeps whatever this window already showed.
    if (sinks.get(id) !== attached) { if (!sinks.has(id)) resyncing.delete(id); return }
    resyncing.delete(id)
    flushHeld(id, attached)
  })
  return () => { if (sinks.get(id) === attached) { sinks.delete(id); resyncing.delete(id) } }
}

export function forgetTerminal(id: string) {
  sinks.delete(id)
  held.delete(id)
  resyncing.delete(id)
}
