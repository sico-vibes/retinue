// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'

const { rpc, toast } = vi.hoisted(() => ({ rpc: vi.fn(async (_method: string, _params?: unknown) => ({} as unknown)), toast: vi.fn() }))
vi.mock('../tauri', async (original) => ({ ...await original<typeof import('../tauri')>(), rpc }))
vi.mock('./parts', async (original) => ({ ...await original<typeof import('./parts')>(), toast }))
import { ThemePackSettings } from './ThemePackSettings'
import { FEATURED_THEMES, hydrateActiveThemePack, hydrateThemePacks, skipThemeThisRun } from './themePacks'

;(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
const portrait = FEATURED_THEMES.find((pack) => pack.id === 'portrait')!
let host: HTMLDivElement, root: Root
beforeEach(() => { host = document.createElement('div'); document.body.append(host); root = createRoot(host); rpc.mockClear() })
afterEach(() => { act(() => root.unmount()); host.remove(); hydrateActiveThemePack('') })
const card = (id: string) => host.querySelector<HTMLElement>(`[data-theme-pack="${id}"]`)!
const press = (id: string) => card(id).querySelector<HTMLButtonElement>('.theme-card-press')!

it('opens with your own look, marked while no theme is on', async () => {
  await act(async () => root.render(<ThemePackSettings />))
  const cards = [...host.querySelectorAll<HTMLElement>('.theme-card')]
  expect(cards[0]!.dataset.themePack).toBe('')
  expect(cards).toHaveLength(FEATURED_THEMES.length + 1)
  expect(press('').getAttribute('aria-pressed')).toBe('true')
  expect(press('').getAttribute('aria-label')).toBe('Your own look is on')
})

it('goes back to your own look from its card', async () => {
  hydrateThemePacks([portrait]); hydrateActiveThemePack('portrait')
  await act(async () => root.render(<ThemePackSettings />))
  expect(press('').getAttribute('aria-pressed')).toBe('false')
  await act(async () => press('').click())
  expect(rpc).toHaveBeenCalledWith('settings.set', { key: 'appearance.themePack', value: '' })
  expect(press('').getAttribute('aria-pressed')).toBe('true')
})

it('draws the part a theme changes: the details with the employee', async () => {
  await act(async () => root.render(<ThemePackSettings />))
  expect(card('portrait').querySelector('.tc-details.is-portrait')).not.toBeNull()
  expect(card('onyx').querySelector('.tc-details.is-onyx')).not.toBeNull()
  expect(card('midnight').querySelector('.tc-details')).toBeNull()
})

it('says when the theme was left off for this run, and still offers to turn it off', async () => {
  hydrateThemePacks([portrait]); hydrateActiveThemePack('portrait')
  await act(async () => root.render(<ThemePackSettings />))
  act(() => { skipThemeThisRun() })
  expect(host.textContent).toContain('Shift was held')
  expect(press('portrait').getAttribute('aria-pressed')).toBe('false')
  expect([...host.querySelectorAll('button')].some((button) => button.textContent === 'Turn off')).toBe(true)
})
