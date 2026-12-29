// Portrait (25 December 2026): the window takes the open employee's colour, so the text has to be readable in every one of
// them, whatever the owner picked or uploaded. Also: still, square-able, and unable to change any other look.
import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { AGENT_SWATCHES } from './agentColor'
import { atLightness, employeeLight, fromOklab, toOklab } from './employeeLight'
import { photoGround } from './picturePalette'
import pack from './themePacks/portrait.retinue-theme.json'

const css = readFileSync(new URL('./kits/portrait/portrait.css', import.meta.url), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '')
type Rgb = [number, number, number]
const rgba = (hex: string): [...Rgb, number] => {
  const value = hex.slice(1)
  return [0, 2, 4].map((at) => parseInt(value.slice(at, at + 2), 16)).concat(value.length === 8 ? parseInt(value.slice(6), 16) / 255 : 1) as [...Rgb, number]
}
const solid = (hex: string) => rgba(hex).slice(0, 3) as Rgb
const over = (top: string, under: Rgb): Rgb => { const [r, g, b, a] = rgba(top); return [r, g, b].map((part, index) => part * a + under[index]! * (1 - a)) as Rgb }
const light = (colour: Rgb) => { const [r, g, b] = colour.map((part) => { const value = part / 255; return value <= .04045 ? value / 12.92 : ((value + .055) / 1.055) ** 2.4 }); return .2126 * r! + .7152 * g! + .0722 * b! }
const contrast = (a: Rgb, b: Rgb) => { const [high, low] = [light(a), light(b)].sort((x, y) => y - x); return (high! + .05) / (low! + .05) }
/** What `color-mix(in oklab, a share%, b)` gives. */
const mix = (a: string, share: number, b: string) => { const [x, y] = [toOklab(a), toOklab(b)]; return fromOklab(x.map((part, index) => part * share + y[index]! * (1 - share)) as Rgb) }

/** Every colour on offer, and the hard ones an owner could type or a photo could give. */
const COLOURS = [...AGENT_SWATCHES.map((swatch) => swatch.hex), '#000000', '#FFFFFF', '#808080', '#0000FF', '#FFFF00', '#FF0000', '#00FF00', '#1A0033', '#2B3D5C']

/** The shell's own rule for a mode, read from the kit so the test follows it. */
const shell = (mode: 'dark' | 'light') => {
  const start = mode === 'dark' ? ':root[data-kit="portrait"] .app-shell {' : ':root[data-kit="portrait"][data-theme="light"] .app-shell {'
  const block = css.slice(css.indexOf(start) + start.length); return block.slice(0, block.indexOf('}'))
}
const ground = (mode: 'dark' | 'light', name: string, who: string): string => {
  const value = new RegExp(`--${name}: ([^;]+);`).exec(shell(mode))![1]!
  const mixed = /color-mix\(in oklab, var\(--pt-who\) ([\d.]+)%, (.+)\)$/.exec(value)
  if (!mixed) return value
  const base = mixed[2]!.startsWith('var') ? (mode === 'dark' ? '#232328' : '#ffffff') : mixed[2]!
  return mix(who, Number(mixed[1]) / 100, base)
}

describe('Portrait', () => {
  it.each(['dark', 'light'] as const)('keeps every kind of text readable outside the window, %s', (mode) => {
    const tokens = pack.tokens[mode]
    for (const key of ['text-1', 'text-2', 'text-3', 'accent', 'status-working-text', 'status-danger-text', 'status-success'] as const) for (const surface of ['surface-app', 'surface-sidebar', 'surface-panel', 'surface-raised', 'surface-overlay', 'surface-input'] as const) {
      const under = solid(tokens[surface])
      for (const place of [under, over(tokens['surface-selected'], under)]) expect(contrast(solid(tokens[key]), place), `${mode} ${key} on ${surface}`).toBeGreaterThanOrEqual(4.5)
    }
  })

  it.each(['dark', 'light'] as const)('keeps it readable in the light of any employee, %s', (mode) => {
    const tokens = pack.tokens[mode]
    for (const colour of COLOURS) {
      const { '--who': who, '--who-bright': bright, '--who-deep': deep } = employeeLight(colour)
      const tint = mode === 'dark' ? bright : deep
      const places = ['surface-app', 'surface-sidebar', 'surface-panel', 'surface-raised', 'surface-selected'].map((name) => [name, solid(ground(mode, name, who))] as const)
      for (const [name, place] of places) {
        for (const key of ['text-1', 'text-2', 'text-3', 'status-working-text', 'status-danger-text'] as const) expect(contrast(solid(tokens[key]), place), `${colour} ${key} on ${name}`).toBeGreaterThanOrEqual(4.5)
        if (name !== 'surface-selected') expect(contrast(solid(tint), place), `${colour} tint on ${name}`).toBeGreaterThanOrEqual(4.5)
      }
      // The words on a button, and the owner's own message.
      expect(contrast(solid(mode === 'dark' ? '#0d0e12' : '#ffffff'), solid(tint)), `${colour} button`).toBeGreaterThanOrEqual(4.5)
      if (mode === 'dark') expect(contrast(solid(tokens['text-1']), solid(mix(who, .26, '#202025'))), `${colour} message`).toBeGreaterThanOrEqual(4.5)
      // Role and status stand in the halo under the portrait, where it has faded to its second stop.
      const halo = Number(new RegExp(`${mode === 'dark' ? '' : 'light"\\][^}]*'}--pt-halo-2: (\\d+)%`).exec(css)![1]) / 100
      const under = solid(mix(who, halo, ground(mode, 'surface-panel', who)))
      for (const key of ['text-1', 'text-2', 'status-working-text'] as const) expect(contrast(solid(tokens[key]), under), `${colour} ${key} in the halo`).toBeGreaterThanOrEqual(4.5)
    }
  })

  it('keeps an employee\'s hue and never leaves the screen\'s range', () => {
    const hue = (hex: string) => { const [, a, b] = toOklab(hex); return Math.atan2(b, a) * 180 / Math.PI }
    for (const swatch of AGENT_SWATCHES) for (const value of Object.values(employeeLight(swatch.key))) {
      expect(value).toMatch(/^#[0-9a-f]{6}$/)
      const turn = Math.abs(hue(value) - hue(swatch.hex)); expect(Math.min(turn, 360 - turn), swatch.key).toBeLessThan(6)
    }
    // A grey stays grey, and a dark blue made lighter is still blue.
    expect(Math.hypot(...toOklab(atLightness('#808080', .83, .085)).slice(1))).toBeLessThan(.002)
    expect(Math.hypot(...toOklab(atLightness('#1e2a40', .7, .15)).slice(1))).toBeGreaterThan(.06)
  })

  it('reads the ground behind a person, not the person', () => {
    const size = 48, data = new Uint8ClampedArray(size * size * 4)
    for (let y = 0; y < size; y++) for (let x = 0; x < size; x++) data.set(Math.hypot(x - 24, y - 28) < 15 ? [240, 150, 60, 255] : [40, 70, 150, 255], (y * size + x) * 4)
    const [r, , b] = solid(photoGround({ width: size, height: size, data }))
    expect(b).toBeGreaterThan(r + 60)
  })

  it('styles nothing outside its own theme', () => {
    const selectors = [...css.matchAll(/([^{}]+)\{/g)].map((match) => match[1]!.trim()).filter((selector) => !selector.startsWith('@media'))
    expect(selectors.length).toBeGreaterThan(50)
    for (const selector of selectors) for (const part of selector.split(/,(?![^()]*\))/)) expect(part.trim()).toMatch(/^:root\[data-kit="portrait"\]/)
  })

  it('holds still, draws no blur and follows the Corners setting', () => {
    expect(css).not.toMatch(/animation|@keyframes|backdrop-filter|filter:\s*blur/)
    expect([...css.matchAll(/border-radius:\s*([^;}]+)/g)].map((match) => match[1]!.trim()).filter((value) => /\dpx/.test(value))).toEqual([])
  })
})
