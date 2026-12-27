// Onyx (24 December 2026): readable in both modes, still, and unable to change any other look.
import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import pack from './themePacks/onyx.retinue-theme.json'

const css = readFileSync(new URL('./kits/onyx/onyx.css', import.meta.url), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '')
type Rgb = [number, number, number]
const rgba = (hex: string): [...Rgb, number] => {
  const value = hex.slice(1)
  return [0, 2, 4].map((at) => parseInt(value.slice(at, at + 2), 16)).concat(value.length === 8 ? parseInt(value.slice(6), 16) / 255 : 1) as [...Rgb, number]
}
const over = (top: string, under: Rgb): Rgb => { const [r, g, b, a] = rgba(top); return [r, g, b].map((part, index) => part * a + under[index]! * (1 - a)) as Rgb }
const light = (colour: Rgb) => { const [r, g, b] = colour.map((part) => { const value = part / 255; return value <= .04045 ? value / 12.92 : ((value + .055) / 1.055) ** 2.4 }); return .2126 * r! + .7152 * g! + .0722 * b! }
const contrast = (a: Rgb, b: Rgb) => { const [high, low] = [light(a), light(b)].sort((x, y) => y - x); return (high! + .05) / (low! + .05) }

describe('Onyx', () => {
  it.each(['dark', 'light'] as const)('keeps every kind of text readable on every surface, %s', (mode) => {
    const tokens = pack.tokens[mode]
    const grounds = (['surface-app', 'surface-sidebar', 'surface-panel', 'surface-raised', 'surface-overlay', 'surface-input'] as const).map((key) => rgba(tokens[key]).slice(0, 3) as Rgb)
    for (const key of ['text-1', 'text-2', 'text-3', 'accent', 'status-working-text', 'status-danger-text', 'status-success'] as const) for (const ground of grounds) {
      // On the surface itself, and on a row that is picked.
      for (const place of [ground, over(tokens['surface-selected'], ground)]) expect(contrast(rgba(tokens[key]).slice(0, 3) as Rgb, place), `${mode} ${key}`).toBeGreaterThanOrEqual(4.5)
    }
  })

  it('styles nothing outside its own theme', () => {
    const selectors = [...css.matchAll(/([^{}]+)\{/g)].map((match) => match[1]!.trim()).filter((selector) => !selector.startsWith('@media'))
    expect(selectors.length).toBeGreaterThan(50)
    for (const selector of selectors) for (const part of selector.split(/,(?![^()]*\))/)) expect(part.trim()).toMatch(/^:root\[data-kit="onyx"\]/)
  })

  it('holds still, draws no blur and follows the Corners setting', () => {
    expect(css).not.toMatch(/animation|@keyframes|backdrop-filter|filter:\s*blur/)
    expect([...css.matchAll(/border-radius:\s*([^;}]+)/g)].map((match) => match[1]!.trim()).filter((value) => /\dpx/.test(value))).toEqual([])
  })
})
