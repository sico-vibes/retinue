// A turn that has stopped saying anything (10 December 2026, reliability audit
// item 5). The elapsed timer beside a working bot only ever counts up, so a
// conversation whose agent died, stalled or lost its stream looks exactly like
// one that is thinking hard. This module decides when a live turn has gone
// quiet, and what to say about it. `sessionActivity` holds the last moment each
// conversation said anything in this window; a turn that predates the window
// starts its clock when the window first sees it.
import { useEffect, useRef } from 'react'
import { lastSessionActivity } from './sessionActivity'

/** How long a live turn may say nothing before the composer says so. */
export const QUIET_AFTER_MS = 3 * 60_000

const MOVING_STATES = ['starting', 'working', 'cancelling']

/** Whether a conversation state means a turn is meant to be producing something. */
export function isMovingState(state: string | undefined | null): boolean {
  return MOVING_STATES.includes(String(state ?? '').toLowerCase())
}

/**
 * How long this turn has been quiet, in milliseconds, or null while it is still
 * talking (or not running a turn at all). `sinceAt` is when this window first saw
 * the conversation moving, which covers a conversation that was already working
 * before the window opened and has no activity entry yet.
 */
export function quietFor(sessionId: string | undefined, state: string | undefined | null, sinceAt: number, now: number, threshold = QUIET_AFTER_MS): number | null {
  if (!sessionId || !isMovingState(state)) return null
  const word = Math.max(lastSessionActivity(sessionId) ?? 0, sinceAt > 0 && sinceAt <= now ? sinceAt : 0)
  if (!word) return null
  const quiet = now - word
  return quiet >= threshold ? quiet : null
}

/** One plain sentence, short enough for the composer's status line. */
export function quietLine(quietMs: number): string {
  const minutes = Math.floor(quietMs / 60_000)
  if (minutes < 1) return 'No word from the agent for a while. Stop ends it.'
  return `No word from the agent for ${minutes === 1 ? 'a minute' : `${minutes} minutes`}. Stop ends it.`
}

/**
 * When the open conversation's current moving stretch began, as this window saw
 * it. Zero when no turn is moving, so `quietFor` reads "nothing to measure".
 */
export function useQuietSince(sessionId: string | undefined, state: string | undefined | null): number {
  const since = useRef(0)
  const moving = isMovingState(state)
  useEffect(() => { since.current = moving ? Date.now() : 0 }, [sessionId, moving])
  return since.current
}
