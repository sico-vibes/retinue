import { useEffect, useState } from 'react'
import type { Session } from '../types'

type IndicatorSession = Pick<Session, 'state' | 'turns' | 'messages'>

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
export function composerPillFor(session: IndicatorSession | null | undefined, now: number): { state: 'working' | 'thinking' | 'waiting'; seconds: number } | null {
  const turn = activeTurn(session)
  if (!session || !turn) return null
  const seconds = elapsedSeconds(turn.createdAt, now)
  if (seconds === null) return null
  const state = session.state === 'waiting_permission' ? 'waiting' : streamingThought(session, turn.id) ? 'thinking' : 'working'
  return { state, seconds }
}

/** The reasoning header needs the current turn's live, timestamped thought and visible copy. */
export function reasoningIndicatorFor(session: IndicatorSession | null | undefined, turnId: string | null | undefined, now: number): number | null {
  if (session?.state !== 'working' || !turnId || activeTurn(session)?.id !== turnId) return null
  const thought = streamingThought(session, turnId)
  if (!(thought?.content ?? thought?.text)?.trim()) return null
  return elapsedSeconds(thought?.createdAt, now)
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
