import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
const h = vi.hoisted(() => ({ rpc: vi.fn(), toast: vi.fn(), dismissToast: vi.fn() }))
vi.mock('../tauri', () => ({ rpc: h.rpc, listenForDaemonEvents: vi.fn() }))
vi.mock('./parts', () => ({ toast: h.toast, dismissToast: h.dismissToast }))
import { createAgentNotices, readChange, readPointer } from './agentNotices'

const change = (id: number, more = {}) => readChange({ id, client: 'codex', who: { kind: 'client', name: 'codex' }, summary: `renamed ${id}`, ...more })!
beforeEach(() => { let id = 0; h.toast.mockImplementation(() => ++id); h.rpc.mockResolvedValue({}) })
afterEach(() => vi.clearAllMocks())

describe('agent notices', () => {
  it('says who changed what, and undoes it with the call the daemon gave', async () => {
    const undo = { method: 'session.rename', params: { sessionId: 's', title: 'Before' } }
    createAgentNotices({ onSeeAll: vi.fn() }).change(change(1, { undo }))
    const [words, options] = h.toast.mock.calls[0]!
    expect(words).toBe('Codex: renamed 1'); expect(options.action.label).toBe('Undo')
    options.action.run(); await Promise.resolve()
    expect(h.rpc).toHaveBeenCalledWith('session.rename', undo.params)
  })
  it('never makes a call it does not know, whatever the event says', () => {
    expect(change(1, { undo: { method: 'agent.purge', params: {} } }).undo).toBeNull()
  })
  it('turns the fourth change in a minute into one line for all, and starts again after a quiet minute', () => {
    let time = 0
    const onSeeAll = vi.fn(), notices = createAgentNotices({ onSeeAll, now: () => time })
    for (let id = 1; id <= 4; id++) { notices.change(change(id)); time += 1000 }
    expect(h.dismissToast).toHaveBeenCalledTimes(3)
    expect(h.toast.mock.lastCall![0]).toBe('Codex made 4 changes in the last minute')
    h.toast.mock.lastCall![1].action.run(); expect(onSeeAll).toHaveBeenCalledOnce()
    time += 61_000; notices.change(change(9))
    expect(h.toast.mock.lastCall![0]).toBe('Codex: renamed 9')
  })
  it('reads a request to look at something only when it names one thing', () => {
    expect(readPointer({ client: 'codex', why: 'The plan is ready', open: { conversationId: 's1' } })).toEqual({ name: 'Codex', why: 'The plan is ready', open: { conversationId: 's1' } })
    expect(readPointer({ client: 'codex', why: 'Both', open: { conversationId: 's1', page: 'team' } })).toBeNull()
    expect(readPointer({ client: 'codex', open: { page: 'team' } })).toBeNull()
  })
})
