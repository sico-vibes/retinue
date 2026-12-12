import { describe, expect, it } from 'vitest'
import { noteSessionActivity, resetSessionActivity } from './sessionActivity'
import { QUIET_AFTER_MS, isMovingState, quietFor, quietLine } from './turnQuiet'

const NOW = 1_800_000_000_000

describe('a quiet turn', () => {
  it('counts only states where a turn is meant to be producing something', () => {
    expect(['starting', 'working', 'cancelling'].every(isMovingState)).toBe(true)
    expect(['idle', 'completed', 'error', 'cancelled', 'waiting_permission', ''].some(isMovingState)).toBe(false)
    expect(isMovingState(undefined)).toBe(false)
  })

  it('stays quiet below the threshold and reports the time after it', () => {
    resetSessionActivity()
    noteSessionActivity('s1', NOW - 60_000)
    expect(quietFor('s1', 'working', 0, NOW)).toBeNull()

    noteSessionActivity('s1', NOW - QUIET_AFTER_MS - 90_000)
    expect(quietFor('s1', 'working', 0, NOW)).toBe(QUIET_AFTER_MS + 90_000)
  })

  it('reads nothing into a conversation that is not running a turn', () => {
    resetSessionActivity()
    noteSessionActivity('s2', NOW - 60 * 60_000)
    expect(quietFor('s2', 'idle', 0, NOW)).toBeNull()
    expect(quietFor('s2', 'waiting_permission', 0, NOW)).toBeNull()
    expect(quietFor(undefined, 'working', 0, NOW)).toBeNull()
  })

  it('starts its clock when this window first sees the turn, for a turn that predates the window', () => {
    resetSessionActivity()
    // No activity entry at all: the window opened mid-turn, so the clock starts at `sinceAt`.
    expect(quietFor('fresh', 'working', NOW - 30_000, NOW)).toBeNull()
    expect(quietFor('fresh', 'working', NOW - QUIET_AFTER_MS - 1000, NOW)).toBe(QUIET_AFTER_MS + 1000)
    expect(quietFor('fresh', 'working', 0, NOW)).toBeNull()
  })

  it('takes the later of the last event and the window clock, so a talkative turn is never called quiet', () => {
    resetSessionActivity()
    noteSessionActivity('s3', NOW - 1000)
    expect(quietFor('s3', 'working', NOW - 60 * 60_000, NOW)).toBeNull()
  })

  it('says it in one short sentence', () => {
    expect(quietLine(QUIET_AFTER_MS)).toBe('No word from the agent for 3 minutes. Stop ends it.')
    expect(quietLine(3_600_000)).toBe('No word from the agent for 60 minutes. Stop ends it.')
    expect(quietLine(60_000)).toBe('No word from the agent for a minute. Stop ends it.')
    expect(quietLine(5_000)).toBe('No word from the agent for a while. Stop ends it.')
  })

  it('takes a shorter window for the preview, and nothing else changes', () => {
    resetSessionActivity()
    expect(quietFor('s4', 'working', NOW - 8_000, NOW, 5_000)).toBe(8_000)
    expect(quietFor('s4', 'working', NOW - 4_000, NOW, 5_000)).toBeNull()
    expect(quietFor('s4', 'working', NOW - 8_000, NOW)).toBeNull()
  })
})
