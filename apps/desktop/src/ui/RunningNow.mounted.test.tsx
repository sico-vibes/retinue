// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Agent, Session } from '../types'
import { RunningNow, runningRows } from './RunningNow'

const sessionRailCss = readFileSync(resolve(process.cwd(), 'src/ui/sessionRail.css'), 'utf8')
const workingBotsCss = readFileSync(resolve(process.cwd(), 'src/ui/workingBotsPanel.css'), 'utf8')

const agent = { id: 'a1', name: 'Ada', runtimeId: 'rt', color: 'mint' } as Agent
let root: Root
let host: HTMLDivElement
beforeEach(() => { vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true) })
afterEach(() => { if (root) act(() => root.unmount()); host?.remove(); vi.unstubAllGlobals() })

const session = (extra: Partial<Session> = {}): Session => ({ id: 's1', agentId: 'a1', title: 'Fix the build', state: 'working', createdAt: '2026-11-30T10:00:00.000Z', updatedAt: '2026-11-30T10:00:00.000Z', ...extra } as Session)

function mount(sessions: Session[], handlers: { onOpenSession?: (id: string) => void; onStop?: (id: string) => void; onWatchTool?: (target: { sessionId: string; toolId: string; label: string; agentName: string }) => void } = {}) {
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

  it('offers a live watch button beside Stop for running tools, not for pre-tool rows', async () => {
    const onWatchTool = vi.fn()
    const onStop = vi.fn()
    await mount([
      session({ id: 's1', tools: [{ id: 't1', state: 'running', kind: 'bash', detail: { label: 'Ran cargo test', input: { command: 'cargo test --lib' } } }] }),
      session({ id: 's2', state: 'starting', tools: [] })
    ], { onWatchTool, onStop })
    const watchButtons = host.querySelectorAll<HTMLButtonElement>('.running-now-watch')
    expect(watchButtons).toHaveLength(1)
    await act(async () => watchButtons[0]!.click())
    expect(onWatchTool).toHaveBeenCalledWith({ sessionId: 's1', toolId: 't1', label: 'Running cargo test', agentName: 'Ada' })
    expect(onStop).not.toHaveBeenCalled()
  })

  it('lists what runs beside a finished turn, and stops only that', async () => {
    let settle: () => void = () => undefined
    const onStop = vi.fn(), onStopBackground = vi.fn(() => new Promise<void>((resolve) => { settle = resolve }))
    const work = { id: 'b1', kind: 'command' as const, title: 'npm run dev', startedAt: new Date(Date.now() - 125_000).toISOString() }
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(() => root.render(<RunningNow sessions={[session({ state: 'completed', tools: [] })]} agents={[agent]} selectedId={null} onStop={onStop} background={{ s1: [work], gone: [work] }} onStopBackground={onStopBackground} />))
    expect(host.querySelectorAll('li')).toHaveLength(1)
    expect(host.querySelector('.running-now-heading')?.textContent).toContain('1')
    expect(host.textContent).toContain('npm run dev')
    expect(host.textContent).toContain('In the background · Ada')
    expect(host.querySelector('time')?.textContent).toMatch(/^2m \d+s$/)
    const stop = () => host.querySelector<HTMLButtonElement>('.running-now-stop')!
    await act(async () => stop().click())
    expect(onStopBackground).toHaveBeenCalledWith('s1', 'b1')
    expect(onStop).not.toHaveBeenCalled()
    expect(stop().disabled).toBe(true)
    // It was not stopped after all: the row is still there and can be asked again.
    await act(async () => { settle(); await Promise.resolve() })
    expect(stop().disabled).toBe(false)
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

  it('drops steps a finished turn left marked running, with no Stop (issue #17)', async () => {
    const stale = Array.from({ length: 12 }, (_, i) => ({ id: `t${i}`, state: 'running', kind: 'read', title: `file ${i}`, startedAt: '2026-12-08T01:00:00.000Z' }))
    for (const state of ['idle', 'completed', 'failed', 'cancelled']) {
      expect(runningRows([session({ state, tools: stale })])).toEqual([])
    }
    await mount([session({ state: 'idle', tools: stale })], { onStop: vi.fn() })
    expect(host.querySelector('.running-now-stop')).toBeNull()
    expect(host.textContent).toBe('')
  })

  it('shows one row per live turn: its newest step and how many more run (issue #17)', async () => {
    const onStop = vi.fn()
    await mount([session({ state: 'working', tools: [
      { id: 't1', state: 'running', kind: 'bash', title: 'npm test', startedAt: '2026-12-13T10:00:00.000Z' },
      { id: 't2', state: 'running', kind: 'bash', title: 'cargo test', startedAt: '2026-12-13T10:00:05.000Z' },
      { id: 't3', state: 'done', kind: 'bash', title: 'ls', startedAt: '2026-12-13T09:59:00.000Z' }
    ] })], { onStop })
    expect(host.querySelectorAll('.running-now-row')).toHaveLength(1)
    expect(host.querySelectorAll('.running-now-stop')).toHaveLength(1)
    expect(host.querySelector('.running-now-line')?.textContent).toMatch(/cargo test.* · 1 more$/)
  })

  it('clamps a long single-token label inside the rail instead of widening the panel', async () => {
    const style = document.createElement('style')
    style.textContent = `${sessionRailCss}\n${workingBotsCss}`
    document.head.append(style)
    try {
      const longPattern = '*fn\\.*title|title_for|initial_title|very_long_single_token_regex_without_spaces'
      host = document.createElement('div')
      document.body.append(host)
      root = createRoot(host)
      await act(() => root.render(
        <div className="session-rail">
          <RunningNow sessions={[session({ tools: [{ id: 't1', state: 'running', kind: 'search', detail: { pattern: longPattern } }] })]} agents={[agent]} selectedId={null} onStop={() => undefined} />
        </div>
      ))
      const rail = host.querySelector<HTMLElement>('.session-rail')!
      const section = host.querySelector<HTMLElement>('.running-now')!
      const row = host.querySelector<HTMLElement>('.running-now-row')!
      const open = host.querySelector<HTMLButtonElement>('.running-now-open')!
      const copy = host.querySelector<HTMLElement>('.running-now-copy')!
      const line = host.querySelector<HTMLElement>('.running-now-line')!

      expect(sessionRailCss).toMatch(/\.session-rail\s*\{[^}]*grid-template-columns:\s*minmax\(0,\s*1fr\)/)
      expect(sessionRailCss).toMatch(/\.rail-card-body\s*\{[^}]*grid-template-columns:\s*minmax\(0,\s*1fr\)/)
      expect(sessionRailCss).toMatch(/\.rail-note\s*\{[^}]*overflow-wrap:\s*anywhere/)
      expect(getComputedStyle(rail).overflowX).toBe('hidden')
      expect(getComputedStyle(section).minWidth).toMatch(/^0(px)?$/)
      expect(getComputedStyle(row).minWidth).toMatch(/^0(px)?$/)
      expect(getComputedStyle(open).minWidth).toMatch(/^0(px)?$/)
      expect(getComputedStyle(copy).minWidth).toMatch(/^0(px)?$/)
      expect(getComputedStyle(line).overflow).toBe('hidden')
      expect(getComputedStyle(line).textOverflow).toBe('ellipsis')
      expect(getComputedStyle(line).whiteSpace).toBe('nowrap')
      expect(open.title).toContain('Searching for “*fn\\.*title|title_for')
      expect(workingBotsCss).not.toContain('var(--corner))')
    } finally {
      style.remove()
    }
  })
})
