import { readFileSync } from 'node:fs'
import { describe, expect, it, vi } from 'vitest'
import { contrastRatio } from './appearance'
import type { ThemePack } from './themePacks'

vi.mock('../tauri', () => ({ rpc: vi.fn(async () => ({})) }))
vi.mock('./kits/uilibrary/kit.css', () => ({}))
vi.mock('./kits/onyx/onyx.css', () => ({}))
vi.mock('./kits/portrait/portrait.css', () => ({}))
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
    expect(parseThemePack({ ...base, tokens: { dark: { 'surface-app': 'image-set("//evil.example/x.png" 1x)' } } })).toMatchObject({ ok: false })
    expect(parseThemePack({ ...base, tokens: { sepia: {} } })).toMatchObject({ ok: false })
  })

  it("never lets a theme's CSS load anything or escape its block", () => {
    expect(checkThemeCss('.card { background: url("data:image/png;base64,AAAA") }')).toBeNull()
    expect(checkThemeCss('.card { background: url(https://example.com/a.png) }')).toMatch(/network/)
    expect(checkThemeCss("@import 'https://example.com/x.css';")).not.toBeNull()
    expect(checkThemeCss('.a { b: \\75 rl(x) }')).not.toBeNull()
    expect(checkThemeCss('@font-face { src: x }')).not.toBeNull()
    for (const call of ['image-set("https://example.com/a.png" 1x)', '-webkit-image-set("https://example.com/a.png" 1x)', 'image("https://example.com/a.png")', 'cross-fade("https://example.com/a.png", red)', 'element(#x)', 'src("https://example.com/a.png")']) {
      expect(checkThemeCss(`.card { background: ${call} }`), call).not.toBeNull()
    }
    expect(checkThemeCss('.my-image(1) { color: red }')).toBeNull()
    expect(checkThemeCss('@keyframes spin { to { rotate: 1turn } }')).toMatch(/animations/)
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

describe('a theme on Haze', () => {
  // 22 December 2026: Ember and Lilac installed, applied and changed nothing, because Haze paints from `--z-*`.
  it('gives its own CSS the same weight, so a rule in the file is not lost under the look', () => {
    const css = themePackCss({ ...(base as unknown as ThemePack), base: 'haze', css: '.composer-box { border: 1px solid red }' })
    expect(css).toContain(`:root${'[data-pack="night"]'.repeat(8)} {\n.composer-box`)
  })
  it('reaches the colours Haze paints with, in both modes, above Haze\'s own weight', () => {
    const haze = FEATURED_THEMES.filter((pack) => pack.base === 'haze')
    expect(haze.length).toBeGreaterThan(0)
    for (const pack of haze) for (const mode of ['dark', 'light'] as const) {
      const css = themePackCss(pack), tokens = pack.tokens[mode]!
      expect(css).toContain(`[data-theme="${mode}"][data-style="haze"] {`)
      expect(css).toContain(`--z-page: ${tokens['surface-app']};`)
      expect(css).toContain(`--z-chrome: ${tokens['surface-sidebar']};`)
      expect(css).toContain(`--z-surface: ${tokens['surface-raised']};`)
      expect(css.match(/\[data-pack="[^"]+"\]/g)!.length).toBeGreaterThanOrEqual(8)
    }
  })

  it('feeds its accent to the accent tokens, with an ink that reads on it', () => {
    for (const pack of FEATURED_THEMES) if (pack.tokens.dark?.accent?.startsWith('#')) {
      expect(themePackCss(pack)).toContain(`--user-accent: ${pack.tokens.dark.accent}`)
      expect(themePackCss(pack)).toMatch(/--user-accent-ink: #[0-9a-f]{6}/)
    }
  })
})

// 25 December 2026: every theme was measured on screen. The quiet text failed on a chosen row in most of them, and Onyx and
// Portrait had an amber nobody could read in light. A new theme is held to the same line here.
describe('every built-in theme can be read', () => {
  const SURFACES = ['surface-app', 'surface-sidebar', 'surface-panel', 'surface-raised', 'surface-overlay', 'surface-input', 'surface-selected', 'surface-selected-strong'] as const
  const hex = (value: string | undefined): value is string => /^#[0-9a-f]{6}$/i.test(value ?? '')
  const worst = (ink: string, on: readonly (string | undefined)[]) => Math.min(...on.filter(hex).map((surface) => contrastRatio(ink, surface)))

  for (const pack of FEATURED_THEMES.filter((item) => item.kit !== 'uilibrary')) for (const mode of ['dark', 'light'] as const) {
    it(`${pack.name}, ${mode}`, () => {
      const tokens = { ...pack.tokens.both, ...pack.tokens[mode] }
      const surfaces = SURFACES.map((name) => tokens[name])
      expect(surfaces.filter(hex).length).toBeGreaterThanOrEqual(6)
      for (const ink of ['text-1', 'text-2', 'text-3'] as const) expect(worst(tokens[ink]!, surfaces), ink).toBeGreaterThanOrEqual(4.5)
      const page = [tokens['surface-app'], tokens['surface-sidebar'], tokens['surface-panel'], tokens['surface-raised']]
      for (const ink of ['accent', 'status-working', 'status-success', 'code-string', 'code-keyword', 'code-number', 'code-name'] as const) {
        const value = tokens[ink]
        if (hex(value)) expect(worst(value, page), ink).toBeGreaterThanOrEqual(4.5)
      }
    })
  }

  it('Library, whose colours are in its kit', () => {
    const css = readFileSync(new URL('./kits/uilibrary/kit.css', import.meta.url), 'utf8')
    const values = (name: string) => [...css.matchAll(new RegExp(`--ul-${name}: (#[0-9a-f]{6});`, 'g'))].map((match) => match[1]!)
    for (const index of [0, 1]) for (const ink of ['fg', 'fg-2', 'fg-3']) {
      expect(worst(values(ink)[index]!, ['bg', 'surface', 'surface-2', 'surface-3'].map((name) => values(name)[index])), `${ink} ${index}`).toBeGreaterThanOrEqual(4.5)
    }
  })
})
