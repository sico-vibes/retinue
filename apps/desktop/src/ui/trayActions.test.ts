import { describe, expect, it } from 'vitest'
import { requestPauseAll, sessionsForPauseRequest } from './trayActions'

describe('tray pause request candidates', () => {
  it('includes only active states and leaves terminal sessions untouched', () => {
    const sessions = [
      { id: 'start', state: 'starting' }, { id: 'work', state: 'working' },
      { id: 'permission', state: 'waiting_permission' }, { id: 'input', state: 'waiting_user' },
      { id: 'done', state: 'completed' }, { id: 'error', state: 'error' },
    ]
    expect(sessionsForPauseRequest(sessions as never).map((session) => session.id)).toEqual(['start', 'work', 'permission', 'input'])
  })
})

describe('pause all from the tray', () => {
  const describeReason = (reason: unknown) => reason instanceof Error ? reason.message : String(reason)
  it('says so when scheduled runs could not be paused, and still cancels sessions', async () => {
    const calls: string[] = []
    const call = async (method: string) => {
      calls.push(method)
      if (method === 'settings.set') throw new Error('settings are locked')
      if (method === 'session.list') return { sessions: [{ id: 'a', title: 'Fix it', state: 'working' }] }
      return {}
    }
    const result = await requestPauseAll(call as never, describeReason)
    expect(result.schedulesPaused).toBe(false)
    expect(result.message).toContain('Scheduled runs could not be paused: settings are locked')
    expect(result.message).toContain('Cancellation requested for 1 active sessions.')
    expect(calls).toEqual(['settings.set', 'session.list', 'session.cancel'])
  })
  it('reports paused schedules even when nothing is running', async () => {
    const call = async (method: string) => method === 'session.list' ? { sessions: [{ id: 'd', state: 'completed' }] } : {}
    const result = await requestPauseAll(call as never, describeReason)
    expect(result).toEqual({ schedulesPaused: true, message: 'Scheduled runs are paused. There are no active sessions to cancel.' })
  })
  it('names each session whose cancellation failed', async () => {
    const call = async (method: string, params?: Record<string, unknown>) => {
      if (method === 'session.list') return { sessions: [{ id: 'a', title: 'One', state: 'working' }, { id: 'b', title: 'Two', state: 'starting' }] }
      if (method === 'session.cancel' && params?.sessionId === 'b') throw new Error('gone')
      return {}
    }
    const result = await requestPauseAll(call as never, describeReason)
    expect(result.message).toBe('Scheduled runs are paused. Cancellation requested for 1 of 2 active sessions. Two: gone')
  })
})
