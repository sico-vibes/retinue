// @vitest-environment happy-dom
// Settings lies over the open page, so a theme is turned on and off while a banner is mounted. Asking for the kit only when
// a theme was applied changed the order of the hooks, and the whole window fell to the error screen (25 December 2026).
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it, vi } from 'vitest'
import { FlairBanner } from './FlairBanner'
import { FEATURED_THEMES, hydrateActiveThemePack, hydrateThemePacks } from './themePacks'

vi.mock('./kits/designme/banner/Banner', () => ({ Banner: () => <p>Banner</p> }))

it('lives through a theme being turned on, changed and turned off', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  const host = document.createElement('div'); document.body.append(host); const root = createRoot(host)
  await act(async () => { root.render(<FlairBanner id="tasks" drawing="board" tone="green" eyebrow="Tasks" title="Tasks" description="Work" />) })
  expect(host.textContent).toBe('')
  for (const [id, shown] of [['onyx', false], ['midnight', true], ['portrait', false], [null, false]] as const) {
    await act(async () => { hydrateThemePacks([...FEATURED_THEMES].slice(0, 4)); hydrateActiveThemePack(id) })
    await act(async () => { await vi.dynamicImportSettled() })
    expect(host.textContent!.includes('Banner'), String(id)).toBe(shown)
  }
  act(() => root.unmount()); host.remove(); vi.unstubAllGlobals()
})
