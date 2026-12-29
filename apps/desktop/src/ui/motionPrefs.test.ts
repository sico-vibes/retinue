// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'

vi.mock('../tauri', () => ({ rpc: vi.fn(async () => ({})) }))
vi.mock('./kits/uilibrary/kit.css', () => ({}))
vi.mock('./kits/onyx/onyx.css', () => ({}))
vi.mock('./kits/portrait/portrait.css', () => ({}))
vi.mock('./motionPrefs.css', () => ({}))
const { MOTION_RATE, hydrateMotion, retime } = await import('./motionPrefs')

describe('motion speed', () => {
  it('sets each animation an element starts to the chosen rate, and leaves Default alone', () => {
    const animations = [{ playbackRate: 1 }, { playbackRate: 1 }]
    const element = document.createElement('div')
    element.getAnimations = () => animations as unknown as Animation[]
    retime(element, MOTION_RATE.fast)
    expect(animations.map((item) => item.playbackRate)).toEqual([1.6, 1.6])
    retime(element, MOTION_RATE.slow)
    expect(animations.map((item) => item.playbackRate)).toEqual([0.6, 0.6])
    retime(null, 2)
    expect(MOTION_RATE.default).toBe(1)
  })

  it('marks the window for Reduced and ignores values that are not a choice', () => {
    hydrateMotion('reduced')
    expect(document.documentElement.dataset.motion).toBe('reduced')
    hydrateMotion('warp')
    expect(document.documentElement.dataset.motion).toBe('reduced')
    hydrateMotion('default')
    expect(document.documentElement.dataset.motion).toBe('default')
  })
})

describe('a hidden window', () => {
  it('marks the root while hidden and clears it when shown', async () => {
    const { watchWindowHidden } = await import('./motionPrefs')
    const root = document.createElement('div')
    let state: DocumentVisibilityState = 'hidden'
    const spy = vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => state)
    const stop = watchWindowHidden(root)
    expect(root.dataset.windowHidden).toBe('true')
    state = 'visible'
    document.dispatchEvent(new Event('visibilitychange'))
    expect(root.dataset.windowHidden).toBeUndefined()
    stop(); spy.mockRestore()
  })
})
