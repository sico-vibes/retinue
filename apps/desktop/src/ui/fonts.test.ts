// @vitest-environment happy-dom
import { describe, expect, it } from 'vitest'
import { applyFonts, applyHeadingFont, cssFontFamily, FONT_CATALOGUE, FONT_DEFAULTS, resolveFont } from './fonts'
import { THEME_STYLES } from './appearance'

describe('bundled font catalogue', () => {
  it('has unique daemon-safe ids and a default for each look', () => {
    const ids = FONT_CATALOGUE.map((font) => font.id)
    expect(new Set(ids).size).toBe(ids.length)
    expect(ids.every((id) => /^[a-z0-9-]{1,40}$/.test(id))).toBe(true)
    for (const style of THEME_STYLES) expect(FONT_DEFAULTS[style]).toBeDefined()
    expect(FONT_DEFAULTS).toMatchObject({ haze: { ui: '', mono: '' }, stone: { ui: '', mono: '' } })
  })
  it('removes inline font overrides when a look supplies its own stylesheet fonts', async () => {
    document.documentElement.style.setProperty('--font-ui', 'Temporary UI')
    document.documentElement.style.setProperty('--font-mono', 'Temporary mono')
    await applyFonts('', '', 'stone')
    expect(document.documentElement.style.getPropertyValue('--font-ui')).toBe('')
    expect(document.documentElement.style.getPropertyValue('--font-mono')).toBe('')
    document.documentElement.style.setProperty('--font-ui', 'Temporary UI')
    document.documentElement.style.setProperty('--font-mono', 'Temporary mono')
    await applyFonts('', '', 'stone')
    expect(document.documentElement.style.getPropertyValue('--font-ui')).toBe('')
    expect(document.documentElement.style.getPropertyValue('--font-mono')).toBe('')
  })
  it('leaves Haze and Stone on the system font by default (owner, 23 November 2026)', async () => {
    await applyFonts('inter', '', 'haze')
    expect(document.documentElement.style.getPropertyValue('--font-ui')).toContain('Inter')
    await applyFonts('', '', 'haze')
    expect(document.documentElement.style.getPropertyValue('--font-ui')).toBe('')
    expect(document.documentElement.style.getPropertyValue('--font-mono')).toBe('')
    await applyFonts('', '', 'stone')
    expect(document.documentElement.style.getPropertyValue('--font-ui')).toBe('')
    expect(document.documentElement.style.getPropertyValue('--font-mono')).toBe('')
  })
  it('resolves a bundled id or an installed family stored as its own name (10 December 2026)', async () => {
    expect(resolveFont('geist')).toMatchObject({ family: 'Geist' })
    expect(resolveFont('Segoe UI')).toEqual({ family: 'Segoe UI' })
    expect(resolveFont('')).toBeNull()
    await applyFonts('Segoe UI', 'Consolas', 'haze')
    expect(document.documentElement.style.getPropertyValue('--font-ui')).toContain('"Segoe UI"')
    expect(document.documentElement.style.getPropertyValue('--font-mono')).toContain('"Consolas"')
    await applyHeadingFont('Segoe UI')
    expect(document.documentElement.style.getPropertyValue('--font-heading')).toContain('"Segoe UI"')
    expect(document.documentElement.dataset.headingFont).toBe('Segoe UI')
    await applyHeadingFont('')
    expect(document.documentElement.dataset.headingFont).toBeUndefined()
  })
  it('quotes a family and drops characters that could break the value', () => {
    expect(cssFontFamily('Segoe UI')).toBe('"Segoe UI"')
    expect(cssFontFamily('Bad"Font\\Name')).toBe('"BadFontName"')
  })
})
