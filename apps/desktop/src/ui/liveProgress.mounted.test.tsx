// @vitest-environment happy-dom
import { act, type ReactElement } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ rpc: vi.fn() }))
vi.mock('../tauri', async (original) => ({ ...(await original<typeof import('../tauri')>()), rpc: h.rpc }))

import { ProgressPulse } from './AgentInstall'
import { NewProjectOnMachine } from './MachineRemote'
import { CloneProgress } from './ProjectSources'
import { StepOutputSetting, stepOutputDays, stepOutputLine } from './StepOutputSetting'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
const NOW = Date.parse('2026-12-30T10:00:00.000Z')
const ago = (seconds: number) => new Date(NOW - seconds * 1000).toISOString()
let root: Root, host: HTMLElement
const show = (node: ReactElement) => act(async () => { root.render(node); await Promise.resolve() })
beforeEach(() => { vi.useFakeTimers(); vi.setSystemTime(NOW); host = document.createElement('div'); document.body.append(host); root = createRoot(host); h.rpc.mockReset() })
afterEach(async () => { await act(async () => root.unmount()); host.remove(); vi.useRealTimers() })

describe('a running job on one line', () => {
  it('says how long and how fast, and counts on by itself', async () => {
    await show(<ProgressPulse job={{ startedAt: ago(65), lastActivityAt: ago(1), bytesPerSecond: 3_400_000, stalled: false }} />)
    expect(host.textContent).toBe('1m 05s · 3.4 MB/s')
    await act(async () => { vi.advanceTimersByTime(2000) })
    expect(host.textContent).toBe('1m 07s · 3.4 MB/s')
  })

  it('says for how long nothing has moved, and gives no speed then', async () => {
    await show(<ProgressPulse job={{ startedAt: ago(185), lastActivityAt: ago(95), bytesPerSecond: 3_400_000, stalled: true }} />)
    expect(host.textContent).toBe('Nothing new for 1m 35s. It may be stuck.')
    expect(host.querySelector('.is-stale')).not.toBeNull()
  })

  it('never calls a job stuck when an older daemon sends no times', async () => {
    await show(<ProgressPulse job={{}} />)
    await act(async () => { vi.advanceTimersByTime(120_000) })
    expect(host.textContent).toBe('2m 00s')
  })

  it('shows a clone\'s percentage only when git gave one', async () => {
    await show(<CloneProgress job={{ startedAt: ago(4), lastActivityAt: ago(0) }} />)
    expect(host.textContent).toContain('Cloning…')
    expect(host.querySelector('[role="progressbar"]')).toBeNull()
    await show(<CloneProgress job={{ startedAt: ago(4), lastActivityAt: ago(0), percent: 43.7 }} where="Laptop" />)
    expect(host.textContent).toContain('Cloning on Laptop 43%')
    expect(host.querySelector('[role="progressbar"]')?.getAttribute('aria-valuenow')).toBe('43')
  })
})

describe('a clone on another computer', () => {
  it('drops the warning about a missed answer once the next one arrives', async () => {
    const job = { id: 'j1', url: 'u', target: '/shared/repo', state: 'running', detail: null, project: null, startedAt: ago(4), lastActivityAt: ago(0) }
    let answers = false
    h.rpc.mockImplementation(async (method: string) => {
      if (method === 'machine.project.browse') return { base: '/shared', path: '/shared', parent: null, entries: [], truncated: false }
      if (method === 'machine.clone.status' && !answers) throw new Error('Laptop did not answer in time.')
      return { job }
    })
    const machine = { id: 'm1', name: 'Laptop', bots: [] } as unknown as Parameters<typeof NewProjectOnMachine>[0]['machine']
    await show(<NewProjectOnMachine machine={machine} initialMode="clone" onClose={() => undefined} onStarted={() => undefined} />)
    const input = document.querySelector('input[placeholder^="https://"]') as HTMLInputElement
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, 'https://github.com/o/repo.git')
      input.dispatchEvent(new Event('input', { bubbles: true }))
    })
    await act(async () => { [...document.querySelectorAll('button')].find((button) => button.textContent === 'Clone')!.click(); await Promise.resolve() })
    await act(async () => { await vi.advanceTimersByTimeAsync(2000) })
    expect(document.querySelector('.new-project-error')?.textContent).toContain('did not answer')
    answers = true
    await act(async () => { await vi.advanceTimersByTimeAsync(2000) })
    expect(document.querySelector('.new-project-error')).toBeNull()
    expect(document.querySelector('.machine-clone.running')).not.toBeNull()
  })
})

describe('clearing old step output', () => {
  it('accepts only the daemon\'s own ages', () => {
    expect([0, 7, 30, 90].map(stepOutputDays)).toEqual([0, 7, 30, 90])
    expect([14, '30', null, true].map(stepOutputDays)).toEqual([0, 0, 0, 0])
  })

  it('says what it would free before it is on, and the safety copy that stays', () => {
    expect(stepOutputLine(0, { conversations: 1, rows: 3, bytes: 912_000_000 })).toBe('Would free about 912 MB in 1 conversation idle for 30 days.')
    expect(stepOutputLine(7, { conversations: 2, rows: 3, bytes: 5_000_000, backupBytes: 2_100_000_000 })).toBe('5 MB in 2 conversations idle for 7 days is next to go. One safety copy stays (2.1 GB).')
    expect(stepOutputLine(90, { conversations: 0, rows: 0, bytes: 0 })).toBe('Nothing older than 90 days to clear.')
  })

  it('stays quiet about numbers when the daemon cannot count', async () => {
    h.rpc.mockRejectedValue(new Error('unsupported'))
    await show(<StepOutputSetting days={0} onSave={() => undefined} />)
    expect(h.rpc).toHaveBeenCalledWith('storage.toolOutput.preview', { days: 30 })
    expect(host.textContent).toContain('Clear old step output')
    expect(host.textContent).not.toMatch(/free|MB/)
  })
})
