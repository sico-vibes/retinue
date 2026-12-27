// @vitest-environment happy-dom
import { afterEach, beforeEach, expect, it, vi } from 'vitest'

const { rpc, toast } = vi.hoisted(() => ({ rpc: vi.fn(async () => ({})), toast: vi.fn() }))
vi.mock('../tauri', () => ({ rpc }))
vi.mock('./parts/toast', () => ({ toast }))
vi.mock('../blob/retinue', () => ({ setThemeStyle: vi.fn() }))
import { FEATURED_THEMES, hydrateActiveThemePack, hydrateThemePacks, setActiveThemePack } from './themePacks'
import { watchShiftAtStart } from './themeHold'

const root = document.documentElement, midnight = FEATURED_THEMES.find((pack) => pack.id === 'midnight')!
let stop = () => {}
beforeEach(() => { vi.useFakeTimers(); hydrateThemePacks([midnight]); hydrateActiveThemePack('midnight'); rpc.mockClear(); toast.mockClear() })
afterEach(async () => { stop(); await setActiveThemePack(''); vi.useRealTimers() })
const key = (name: string, repeat = false) => window.dispatchEvent(new KeyboardEvent('keydown', { key: name, repeat }))
const move = (shiftKey: boolean) => window.dispatchEvent(new MouseEvent('pointermove', { shiftKey }))

it('leaves the theme off for this run, says so, and keeps the stored choice', () => {
  expect(root.dataset.pack).toBe('midnight')
  stop = watchShiftAtStart()
  key('Shift')
  expect(root.dataset.pack).toBe('midnight')
  key('Shift', true)
  expect(root.dataset.pack).toBeUndefined()
  expect(document.getElementById('retinue-theme-pack')).toBeNull()
  expect(toast).toHaveBeenCalledWith(expect.stringContaining('Opened without Midnight'), { action: { label: 'Turn it off', run: expect.any(Function) } })
  expect(rpc).not.toHaveBeenCalled()
  expect(JSON.parse(localStorage.getItem('retinue.themePacks')!)).toMatchObject({ active: 'midnight' })
  expect(localStorage.getItem('retinue.themePacks')).not.toContain('skipped')
})

it('reads a held Shift from the pointer too, where the key does not repeat', () => {
  stop = watchShiftAtStart()
  move(false)
  expect(root.dataset.pack).toBe('midnight')
  move(true)
  expect(root.dataset.pack).toBeUndefined()
})

it('stays out of the way once the window is in use, and after the first seconds', () => {
  stop = watchShiftAtStart()
  key('a'); key('Shift', true)
  expect(root.dataset.pack).toBe('midnight')
  stop = watchShiftAtStart()
  vi.advanceTimersByTime(6000)
  move(true)
  expect(root.dataset.pack).toBe('midnight')
})

it('comes back when a theme is chosen again', async () => {
  stop = watchShiftAtStart()
  move(true)
  await setActiveThemePack('midnight')
  expect(root.dataset.pack).toBe('midnight')
})
