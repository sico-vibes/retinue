// How long a conversation has been working, counted up live (shared by both modes' lists, 29 November 2026).
import { useEffect, useState } from 'react'
import type { Session } from '../types'
import { formatElapsed } from './CompanionPanels'

export function WorkTimer({ since }: { since: string }) {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => { const id = window.setInterval(() => setNow(Date.now()), 1000); return () => window.clearInterval(id) }, [])
  const start = Date.parse(since)
  return <time className="pro-row-time pro-row-timer" dateTime={since} aria-label="Working for">{Number.isFinite(start) ? formatElapsed(Math.max(0, now - start)) : '—'}</time>
}

export const workingSince = (session: Session): string | null => {
  const turn = session.turns?.at(-1) as { createdAt?: unknown; startedAt?: unknown } | undefined
  const value = turn?.startedAt ?? turn?.createdAt ?? session.lastMessageAt ?? session.updatedAt
  return typeof value === 'string' ? value : null
}
