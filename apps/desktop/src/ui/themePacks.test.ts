import { describe, expect, it, vi } from 'vitest'
import type { ThemePack } from './themePacks'

vi.mock('../tauri', () => ({ rpc: vi.fn(async () => ({})) }))
vi.mock('./kits/uilibrary/kit.css', () => ({}))
const { FEATURED_THEMES, checkThemeCss, parseThemePack, themePackCss } = await import('./themePacks')

const base = { format: 'retinue-theme', version: 1, id: 'night', name: 'Night', base: 'stone', tokens: { dark: { 'surface-app': '#000000' } } }

describe('theme packages', () => {
  it('accepts built-in icon pack defaults and an inherited navigation pack', () => {
    expect(parseThemePack({ ...base, defaults: { iconPack: 'kubai-color', iconPackNav: 'tabler' } }).ok).toBe(true)
    expect(parseThemePack({ ...base, defaults: { iconPackNav: '' } }).ok).toBe(true)
    for (const defaults of [{ iconPack: '' }, { iconPack: 'custom' }, { iconPackNav: 1 }, { iconPackNav: 'custom' }]) {
      expect(parseThemePack({ ...base, defaults }).ok).toBe(false)
    }
  })
  it('accepts the featured Library theme as it ships', () => {
    for (const pack of FEATURED_THEMES) expect(parseThemePack(pack)).toMatchObject({ ok: true })
  })

  it('reads a package from JSON text, and refuses what is not a theme', () => {
    expect(parseThemePack(JSON.stringify(base))).toMatchObject({ ok: true, pack: { id: 'night' } })
    expect(parseThemePack('{nope')).toMatchObject({ ok: false })
    expect(parseThemePack({ ...base, format: 't3' })).toMatchObject({ ok: false })
    expect(parseThemePack({ ...base, version: 2 })).toMatchObject({ ok: false })
    expect(parseThemePack({ ...base, id: 'Bad Id' })).toMatchObject({ ok: false })
    expect(parseThemePack({ ...base, base: 'frost' })).toMatchObject({ ok: false })
    expect(parseThemePack({ ...base, kit: 'shadcn' })).toMatchObject({ ok: false })
  })

  it('takes only allowlisted tokens with plain values', () => {
    expect(parseThemePack({ ...base, tokens: { both: { 'surface-app': 'color-mix(in oklab, #fff 40%, var(--line))' } } })).toMatchObject({ ok: true })
    expect(parseThemePack({ ...base, tokens: { dark: { 'z-index': '9' } } })).toMatchObject({ ok: false })
    expect(parseThemePack({ ...base, tokens: { dark: { 'surface-app': 'red; } body { display: none' } } })).toMatchObject({ ok: false })
    expect(parseThemePack({ ...base, tokens: { dark: { 'surface-app': 'url(https://evil.example/x.png)' } } })).toMatchObject({ ok: false })
    expect(parseThemePack({ ...base, tokens: { sepia: {} } })).toMatchObject({ ok: false })
  })

  it("never lets a theme's CSS load anything or escape its block", () => {
    expect(checkThemeCss('.card { background: url("data:image/png;base64,AAAA") }')).toBeNull()
    expect(checkThemeCss('.card { background: url(https://example.com/a.png) }')).toMatch(/network/)
    expect(checkThemeCss("@import 'https://example.com/x.css';")).not.toBeNull()
    expect(checkThemeCss('.a { b: \\75 rl(x) }')).not.toBeNull()
    expect(checkThemeCss('@font-face { src: x }')).not.toBeNull()
    expect(checkThemeCss('} body { display: none } .x {')).not.toBeNull()
    expect(checkThemeCss('.a { color: red')).not.toBeNull()
    expect(checkThemeCss('x'.repeat(64 * 1024 + 1))).not.toBeNull()
  })

  it('checks defaults against what Retinue has', () => {
    expect(parseThemePack({ ...base, defaults: { corners: 10, font: 'geist', motion: 'fast' } })).toMatchObject({ ok: true })
    expect(parseThemePack({ ...base, defaults: { corners: 40 } })).toMatchObject({ ok: false })
    expect(parseThemePack({ ...base, defaults: { font: 'comic-sans' } })).toMatchObject({ ok: false })
    expect(parseThemePack({ ...base, defaults: { motion: 'warp' } })).toMatchObject({ ok: false })
  })

  it('scopes every rule to the pack: both, then dark, then light, then its CSS nested inside', () => {
    const css = themePackCss({ ...(base as unknown as ThemePack), tokens: { both: { line: '#111' }, light: { 'text-1': '#222' } }, css: '.card { color: red }' })
    expect(css).toContain(':root[data-pack="night"] { --line: #111; }')
    expect(css).toContain(':root[data-pack="night"][data-theme="light"] { --text-1: #222; }')
    expect(css).toContain(':root[data-pack="night"] {\n.card { color: red }\n}')
    expect(css.indexOf('--line')).toBeLessThan(css.indexOf('--text-1'))
  })
})
