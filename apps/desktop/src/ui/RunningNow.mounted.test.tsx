// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Agent, Session } from '../types'
import { RunningNow, runningRows } from './RunningNow'

const agent = { id: 'a1', name: 'Ada', runtimeId: 'rt', color: 'mint' } as Agent
let root: Root
let host: HTMLDivElement
beforeEach(() => { vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true) })
afterEach(() => { if (root) act(() => root.unmount()); host?.remove(); vi.unstubAllGlobals() })

const session = (extra: Partial<Session> = {}): Session => ({ id: 's1', agentId: 'a1', title: 'Fix the build', state: 'working', createdAt: '2026-11-30T10:00:00.000Z', updatedAt: '2026-11-30T10:00:00.000Z', ...extra } as Session)

function mount(sessions: Session[], handlers: { onOpenSession?: (id: string) => void; onStop?: (id: string) => void } = {}) {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
  return act(() => root.render(<RunningNow sessions={sessions} agents={[agent]} selectedId={null} {...handlers} />))
}

describe('running now', () => {
  it('lists a running tool with its conversation and elapsed time', async () => {
    const started = new Date(Date.now() - 65_000).toISOString()
    await mount([session({ tools: [{ id: 't1', state: 'running', kind: 'bash', detail: { label: 'Ran cargo test' }, startedAt: started }] })])
    expect(host.textContent).toContain('Running cargo test')
    expect(host.textContent).toContain('Ada · Fix the build')
    expect(host.querySelector('time')?.textContent).toMatch(/^1m \d+s$/)
  })

  it('stops the conversation the row belongs to', async () => {
    const onStop = vi.fn()
    await mount([session({ tools: [{ id: 't1', state: 'running', kind: 'bash', title: 'cargo test' }] })], { onStop })
    const stop = host.querySelector<HTMLButtonElement>('.running-now-stop')!
    await act(async () => stop.click())
    expect(onStop).toHaveBeenCalledWith('s1')
  })

  it('shows a busy conversation before its first tool and nothing when idle', async () => {
    await mount([session({ state: 'starting', tools: [] })])
    expect(host.textContent).toContain('Starting')
    await act(async () => root.render(<RunningNow sessions={[session({ state: 'idle', tools: [{ id: 't1', state: 'done', kind: 'bash', title: 'cargo test' }] })]} agents={[agent]} selectedId={null} />))
    expect(host.textContent).toBe('')
  })

  it('counts only tools still in flight', () => {
    const rows = runningRows([
      session({ id: 'a', tools: [{ id: 't1', state: 'running', title: 'one' }, { id: 't2', state: 'done', title: 'two' }] }),
      session({ id: 'b', state: 'idle', tools: [] })
    ])
    expect(rows.map((row) => row.sessionId)).toEqual(['a'])
  })
})
