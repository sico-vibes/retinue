// What a screen reader hears about the open conversation, once per change: it is working, it needs you, it finished.
import { useEffect, useRef, useState } from 'react'

export type SpokenState = 'working' | 'approval' | 'question' | 'failed' | 'idle' | 'offline'
const WORDS: Record<SpokenState, (name: string) => string> = {
  working: (name) => `${name} is working`,
  approval: (name) => `${name} needs your approval`,
  question: (name) => `${name} asks you a question`,
  failed: (name) => `${name} stopped with an error`,
  idle: (name) => `${name} finished`,
  offline: (name) => `${name} cannot work: its coding agent is not running`,
}

/** Opening a conversation says nothing; only what changes while it is open does. */
export function ConversationStatusLine({ conversationId, name, state }: { conversationId: string; name: string; state: SpokenState }) {
  const [line, setLine] = useState('')
  const last = useRef({ conversationId, state })
  useEffect(() => {
    const before = last.current
    last.current = { conversationId, state }
    if (before.conversationId !== conversationId) { setLine(''); return }
    if (before.state !== state) setLine(WORDS[state](name))
  }, [conversationId, name, state])
  return <p className="sr-only" role="status" aria-live="polite" data-conversation-status={state}>{line}</p>
}
