// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'

const store = vi.hoisted(() => ({ settings: {} as Record<string, unknown>, failOn: '' }))
vi.mock('../tauri', () => ({
  rpc: vi.fn(async (method: string, params?: { key: string; value: unknown }) => {
    if (method === 'settings.get') return { ...store.settings }
    if (params!.key === store.failOn) throw new Error('disk full')
    store.settings[params!.key] = params!.value
    return {}
  }),
}))
vi.mock('./fonts', async (original) => ({ ...await original<typeof import('./fonts')>(), applyFonts: vi.fn(async () => undefined), applyHeadingFont: vi.fn(async () => undefined) }))

import { BEFORE_THEME_KEY, applyThemeWithDefaults, parseBeforeTheme, turnThemeOff } from './beforeTheme'
import { FEATURED_THEMES, hydrateActiveThemePack, hydrateThemePacks } from './themePacks'

const pack = (id: string) => FEATURED_THEMES.find((item) => item.id.includes(id))!
const graphite = pack('graphite'), midnight = pack('midnight')
const mine = { 'appearance.style': 'haze', 'appearance.corners': 'soft', 'appearance.motion': 'slow', 'appearance.font': 'inter', 'appearance.monoFont': '', 'appearance.headingFont': 'inter', 'appearance.iconPack': 'phosphor', 'appearance.iconPackNav': '' }

beforeEach(() => {
  store.settings = { ...mine }; store.failOn = ''
  hydrateThemePacks([graphite, midnight]); hydrateActiveThemePack('')
})

describe('turning a theme off (B-12)', () => {
  it('gives back what the owner had, also after moving between themes', async () => {
    await applyThemeWithDefaults(graphite)
    expect(store.settings).toMatchObject({ 'appearance.corners': 3, 'appearance.motion': 'fast', 'appearance.font': 'geist', 'appearance.iconPack': 'tabler', 'appearance.themePack': graphite.id })
    await applyThemeWithDefaults(midnight)
    expect(store.settings['appearance.themePack']).toBe(midnight.id)
    expect(parseBeforeTheme(store.settings[BEFORE_THEME_KEY])).toMatchObject({ style: 'haze', corners: 'soft', motion: 'slow', font: 'inter', iconPack: 'phosphor' })
    await turnThemeOff()
    expect(store.settings).toMatchObject({ ...mine, 'appearance.themePack': '' })
    expect(store.settings[BEFORE_THEME_KEY]).toBeNull()
  })

  it('puts everything back when the theme goes on only half way', async () => {
    store.failOn = 'appearance.themePack'
    await expect(applyThemeWithDefaults(graphite)).rejects.toThrow('disk full')
    expect(store.settings).toMatchObject(mine)
    expect(store.settings[BEFORE_THEME_KEY]).toBeNull()
  })

  it('leaves the look alone when there is nothing to give back', async () => {
    store.settings = { 'appearance.style': 'stone', 'appearance.corners': 'sharp' }
    await turnThemeOff()
    expect(store.settings).toMatchObject({ 'appearance.style': 'stone', 'appearance.corners': 'sharp', 'appearance.themePack': '' })
  })

  it('does not trust a note it cannot read whole', () => {
    expect(parseBeforeTheme(null)).toBeNull()
    expect(parseBeforeTheme({ style: 'haze' })).toBeNull()
    expect(parseBeforeTheme({ style: 'nope', corners: 'soft', motion: 'slow', iconPack: 'lucide', iconPackNav: '', font: '', monoFont: '', headingFont: '' })).toBeNull()
  })
})
