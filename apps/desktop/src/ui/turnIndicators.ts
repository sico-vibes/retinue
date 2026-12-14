import { useEffect, useState } from 'react'
import type { Session } from '../types'
import { doingNowStep, type DoingKind } from './doingNow'
import { THINKING_LOADER_IDS, type ThinkingLoaderId } from './kits/amicro/thinking-loaders/ids'
import { thinkingLoaderPool, type ThinkingLoaderMode } from './thinkingPrefs'

type IndicatorSession = Pick<Session, 'state' | 'turns' | 'messages' | 'tools'>

/** What the turn is doing: the composer's three states plus the kind of step a running tool is. */
export type TurnActivity = 'thinking' | 'waiting' | 'working' | 'starting' | DoingKind

/** The loader each real state wears when the setting follows the agent. */
export const THINKING_LOADER_BY_ACTIVITY: Record<TurnActivity, ThinkingLoaderId> = {
  thinking: 'pulse',
  waiting: 'breathe',
  working: 'sweep',
  starting: 'pulsate',
  command: 'bars',
  read: 'lines',
  edit: 'bounce',
  search: 'ring',
  web: 'wave',
  tool: 'grid',
}

function activeTurn(session: IndicatorSession | null | undefined) {
  if (session?.state !== 'working' && session?.state !== 'waiting_permission') return null
  const turn = session.turns?.at(-1)
  if (typeof turn?.id !== 'string' || !turn.id || (turn.state !== 'working' && turn.state !== 'waiting_permission')) return null
  return { id: turn.id, createdAt: turn.createdAt }
}

function streamingThought(session: IndicatorSession, turnId: string) {
  const messages = session.messages ?? []
  for (let index = messages.length - 1; index >= 0; index--) {
    const message = messages[index]
    if (message.turnId !== turnId) continue
    if (message.role === 'assistant') return null
    if (message.role === 'thinking' || message.role === 'reasoning') return message.status === 'streaming' ? message : null
  }
  return null
}

function elapsedSeconds(recordedAt: unknown, now: number): number | null {
  const start = typeof recordedAt === 'string' ? Date.parse(recordedAt) : NaN
  return Number.isFinite(start) && Number.isFinite(now) && now >= start ? Math.floor((now - start) / 1000) : null
}

/** The composer shows elapsed turn time, including while a request is waiting for the owner. */
export function composerPillFor(session: IndicatorSession | null | undefined, now: number): { state: 'working' | 'thinking' | 'waiting'; seconds: number; activity: TurnActivity; turnId: string } | null {
  const turn = activeTurn(session)
  if (!session || !turn) return null
  const seconds = elapsedSeconds(turn.createdAt, now)
  if (seconds === null) return null
  const thinking = Boolean(streamingThought(session, turn.id))
  const step = doingNowStep(session)
  const state = session.state === 'waiting_permission' ? 'waiting' : thinking ? 'thinking' : 'working'
  const activity: TurnActivity = state === 'waiting' ? 'waiting' : thinking ? 'thinking' : step?.kind ?? 'working'
  return { state, seconds, activity, turnId: turn.id }
}

/** The reasoning header needs the current turn's live, timestamped thought and visible copy. */
export function reasoningIndicatorFor(session: IndicatorSession | null | undefined, turnId: string | null | undefined, now: number): number | null {
  if (session?.state !== 'working' || !turnId || activeTurn(session)?.id !== turnId) return null
  const thought = streamingThought(session, turnId)
  if (!(thought?.content ?? thought?.text)?.trim()) return null
  return elapsedSeconds(thought?.createdAt, now)
}

/**
 * One of the ten loaders for a turn id, the same for that turn every time. A small FNV-1a hash,
 * so a resumed or re-rendered prompt keeps its mark and two prompts usually differ.
 */
export function thinkingLoaderForTurn(turnId: string): ThinkingLoaderId {
  let hash = 2166136261
  for (let index = 0; index < turnId.length; index += 1) { hash ^= turnId.charCodeAt(index); hash = Math.imul(hash, 16777619) }
  // Only the loaders the owner keeps in the pool (Settings › Appearance › Loaders).
  const choices = thinkingLoaderPool().length ? thinkingLoaderPool() : THINKING_LOADER_IDS
  return choices[(hash >>> 0) % choices.length]!
}

let forcedLoader: ThinkingLoaderId | null = null
/** Preview only: show one loader whatever the mode, so each pick can be inspected. */
export function setThinkingLoaderOverride(id: ThinkingLoaderId | null) { forcedLoader = id }

/** The mark for this mode and state, or null when the setting is off. */
export function thinkingLoaderFor(mode: ThinkingLoaderMode, activity: TurnActivity, turnId: string | null | undefined): ThinkingLoaderId | null {
  if (mode === 'off') return null
  if (forcedLoader) return forcedLoader
  if (mode === 'random') return turnId ? thinkingLoaderForTurn(turnId) : null
  return THINKING_LOADER_BY_ACTIVITY[activity]
}

export function useIndicatorClock(enabled: boolean): number {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    if (!enabled) return
    const tick = () => setNow(Date.now())
    tick()
    const timer = window.setInterval(tick, 1000)
    return () => window.clearInterval(timer)
  }, [enabled])
  return now
}
