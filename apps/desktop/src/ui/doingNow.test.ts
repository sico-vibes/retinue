import { afterEach, describe, expect, it } from 'vitest'
import { doingNowLabel, workingLine } from './doingNow'
import { doingWords } from './doingWords'
import { SILENT_AFTER_MS, deriveCompanionStatus } from './companionStatus'
import { eventSessionId, noteSessionActivity, resetSessionActivity } from './sessionActivity'
import type { Runtime, Session } from '../types'

describe('doing-now line', () => {
  it('says what the running tool does, in plain words', () => {
    expect(doingNowLabel({ kind: 'exec', title: 'Bash', detail: { label: 'Ran npm test' } })).toBe('Running npm test')
    expect(doingNowLabel({ kind: 'edit', title: 'Edit', detail: { path: 'C:/repo/src/ui/App.tsx' } })).toBe('Editing App.tsx')
    expect(doingNowLabel({ kind: 'edit', title: 'Edit', detail: { path: 'a.ts', fileCount: 3 } })).toBe('Editing 3 files')
    expect(doingNowLabel({ kind: 'read', title: 'Read', detail: { path: '/repo/README.md' } })).toBe('Reading README.md')
    expect(doingNowLabel({ kind: 'search', title: 'Grep', detail: { pattern: 'retry' } })).toBe('Searching for “retry”')
    expect(doingNowLabel({ kind: 'fetch', title: 'WebFetch', detail: { url: 'https://example.com/docs' } })).toBe('Opening example.com')
    expect(doingNowLabel({ kind: 'other', title: 'mcp · list_blobs' })).toBe('mcp · list_blobs')
    expect(doingNowLabel({ kind: 'other' })).toBe('Working')
  })

  it('keeps long commands short', () => {
    const label = doingNowLabel({ kind: 'exec', detail: { label: `Ran ${'x'.repeat(200)}` } })
    expect(label.length).toBeLessThanOrEqual(48)
    expect(label.endsWith('…')).toBe(true)
  })
})

describe('the one working line (owner, 23 December 2026)', () => {
  const tool = (detail: Record<string, unknown>, state = 'running') => ({ state, kind: 'exec', title: 'Bash', detail })

  it('says what the agent said the command is for, before the command itself', () => {
    expect(doingNowLabel(tool({ purpose: 'Wait for the Rust tests', label: 'Ran sleep 60' }))).toBe('Waiting for the Rust tests')
    expect(doingNowLabel(tool({ subagent: { type: 'general-purpose', description: 'Compare the boards' } }))).toBe('Subagent: Compare the boards')
  })

  it('changes only verbs it knows', () => {
    expect(['Run the tests', 'Write the notes', 'Get the size', 'See what failed', 'Address book import', 'npm test', ''].map(doingWords)).toEqual(['Running the tests', 'Writing the notes', 'Getting the size', 'Seeing what failed', 'Address book import', 'npm test', ''])
  })

  it('goes from the described step to the note, the step, the thought and then the name', () => {
    const note = { text: 'Fixing the parser' }
    expect(workingLine({ tools: [tool({ purpose: 'Run the tests' })], workingNote: note }, 'Ada').label).toBe('Running the tests')
    expect(workingLine({ tools: [tool({ label: 'Ran npm test' })], workingNote: note }, 'Ada')).toEqual({ kind: 'command', label: 'Fixing the parser' })
    expect(workingLine({ tools: [tool({ label: 'Ran npm test' })] }, 'Ada')).toEqual({ kind: 'command', label: 'Running npm test' })
    expect(workingLine({ tools: [tool({ label: 'Ran npm test' }, 'completed')] }, 'Ada', 'The lexer drops a token.')).toEqual({ kind: null, label: 'The lexer drops a token.' })
    expect(workingLine({ messages: [{ role: 'assistant', status: 'streaming' }] }, 'Ada', 'An old thought.').label).toBe('Writing')
    expect(workingLine({ messages: [{ role: 'thinking', status: 'streaming' }] }, 'Ada').label).toBe('Thinking')
    expect(workingLine({}, 'Ada')).toEqual({ kind: null, label: 'Ada is working' })
  })
})

describe('silent waits', () => {
  afterEach(() => resetSessionActivity())
  const runtime = { id: 'rt', provider: 'claude', status: 'online' } as Runtime
  const session = (extra: Partial<Session> = {}) => ({ id: 's1', runtimeId: 'rt', state: 'working', updatedAt: '2026-10-27T10:00:00.000Z', ...extra }) as Session
  const start = Date.parse('2026-10-27T10:00:00.000Z')

  it('names the coding agent after a minute with nothing heard', () => {
    noteSessionActivity('s1', start)
    expect(deriveCompanionStatus({ connected: true, runtime, session: session(), now: start + SILENT_AFTER_MS - 1 }).label).toBe('Typing…')
    expect(deriveCompanionStatus({ connected: true, runtime, session: session(), now: start + SILENT_AFTER_MS }).label).toBe('Waiting for Claude Code…')
  })

  it('counts any event as activity, and a running tool is not a silent wait', () => {
    noteSessionActivity('s1', start + 50_000)
    expect(deriveCompanionStatus({ connected: true, runtime, session: session(), now: start + SILENT_AFTER_MS + 1 }).label).toBe('Typing…')
    const tool = { id: 't', state: 'running', kind: 'exec', detail: { label: 'Ran npm test' } }
    expect(deriveCompanionStatus({ connected: true, runtime, session: session({ tools: [tool] }), now: start + 10 * SILENT_AFTER_MS }).label).toBe('Running npm test')
  })

  it('reads the conversation from either event shape', () => {
    expect(eventSessionId({ sessionId: 'a' })).toBe('a')
    expect(eventSessionId({ session: { id: 'b' } })).toBe('b')
    expect(eventSessionId({ id: 'c' })).toBeNull()
    expect(eventSessionId(null)).toBeNull()
  })
})
