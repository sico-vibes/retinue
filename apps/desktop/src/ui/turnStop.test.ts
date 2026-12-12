import { describe, expect, it, vi } from 'vitest'
import { stopTurn } from './turnStop'

const deps = (overrides: Partial<Parameters<typeof stopTurn>[1]> = {}) => ({
  rpc: vi.fn(async () => ({ cancellationRequested: true })),
  refresh: vi.fn(async () => undefined),
  report: vi.fn(),
  refreshTray: vi.fn(async () => undefined),
  ...overrides,
})

describe('stopping a turn', () => {
  it('asks the daemon, then reloads the snapshot and the tray', async () => {
    const d = deps()
    await expect(stopTurn('s1', d)).resolves.toBe(true)
    expect(d.rpc).toHaveBeenCalledWith('session.cancel', { sessionId: 's1' })
    expect(d.refresh).toHaveBeenCalledOnce()
    expect(d.refreshTray).toHaveBeenCalledOnce()
    expect(d.report).not.toHaveBeenCalled()
  })

  it('shows the daemon’s refusal instead of swallowing it', async () => {
    const d = deps({ rpc: vi.fn(async () => { throw new Error('The agent did not confirm the stop. The turn may still be running.') }) })
    await expect(stopTurn('s1', d)).resolves.toBe(false)
    expect(d.report).toHaveBeenCalledWith('The agent did not confirm the stop. The turn may still be running.')
    expect(d.refresh).not.toHaveBeenCalled()
  })

  it('rewrites the model and effort refusals the same way the rest of the window does', async () => {
    const d = deps({ rpc: vi.fn(async () => { throw new Error('thinking is not supported by the selected model') }) })
    await stopTurn('s1', d)
    expect(d.report).toHaveBeenCalledWith(expect.stringContaining('This effort is not available for the selected model.'))
  })

  it('reports a plain failure with the window’s fallback sentence', async () => {
    const d = deps({ rpc: vi.fn(async () => { throw { code: 'internal' } }) })
    await stopTurn('s1', d)
    expect(d.report).toHaveBeenCalledWith('The local daemon request failed.')
  })

  it('keeps the stop successful when only the refresh fails', async () => {
    const d = deps({ refresh: vi.fn(async () => { throw new Error('offline') }) })
    await expect(stopTurn('s1', d)).resolves.toBe(true)
    expect(d.report).not.toHaveBeenCalled()
  })
})
