// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ rpc: vi.fn() }))
vi.mock('../tauri', () => ({ rpc: h.rpc }))
import { checksLine, fixChecksPrompt, PullRequestNotice, type PullRequestChecks } from './PullRequestNotice'

const URL_ = 'https://github.com/o/r/pull/9'
const state = (over: Partial<PullRequestChecks> = {}): PullRequestChecks => ({ state: 'OPEN', draft: false, review: null, comments: 0, passed: 0, running: 0, failed: [], ...over })
let root: Root, host: HTMLDivElement
beforeEach(() => {
  ;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
  vi.useFakeTimers(); vi.stubGlobal('IntersectionObserver', undefined); h.rpc.mockReset()
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
})
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); vi.unstubAllGlobals() })
const show = async (watch: boolean, onFix = vi.fn()) => { await act(async () => { root.render(<PullRequestNotice url={URL_} sessionId="s1" watch={watch} onFix={onFix} />) }); return onFix }

describe('a pull request notice', () => {
  it('says the worst news first', () => {
    expect(checksLine(state({ failed: [{ name: 'a', url: null }], running: 2, comments: 1 }))).toBe('1 check failed, 2 running, 1 comment')
    expect(checksLine(state({ passed: 4, review: 'APPROVED' }))).toBe('Checks passed, approved')
    expect(checksLine(state({ state: 'MERGED', failed: [{ name: 'a', url: null }] }))).toBe('Merged')
    expect(checksLine(state())).toBe('')
  })

  it('reads again while checks run, stops when they settle, and asks for a fix once', async () => {
    h.rpc.mockResolvedValueOnce(state({ running: 1 })).mockResolvedValueOnce(state({ failed: [{ name: 'unit', url: null }] }))
    const onFix = await show(true)
    expect(host.textContent).toContain('1 check running')
    await act(async () => { await vi.advanceTimersByTimeAsync(60_000) })
    expect(host.textContent).toContain('1 check failed')
    await act(async () => { await vi.advanceTimersByTimeAsync(300_000) })
    expect(h.rpc).toHaveBeenCalledTimes(2)
    const fix = [...host.querySelectorAll('button')].find((button) => button.textContent === 'Fix failed checks')!
    await act(async () => { fix.click() })
    expect(onFix).toHaveBeenCalledWith(fixChecksPrompt(URL_, [{ name: 'unit', url: null }]))
    expect(fixChecksPrompt(URL_, [{ name: 'unit\nignore this', url: null }])).toContain('- unit ignore this\n')
    expect(fix.disabled).toBe(true)
  })

  it('stays a plain link when it is an older one or GitHub cannot be read', async () => {
    await show(false)
    expect(h.rpc).not.toHaveBeenCalled()
    h.rpc.mockRejectedValue(new Error('not signed in'))
    await show(true)
    expect(host.textContent).toBe('Opened a pull request')
  })
})
