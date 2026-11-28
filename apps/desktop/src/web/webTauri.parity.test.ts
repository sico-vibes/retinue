// Retinue Web: `webTauri.ts` must export every name `tauri.ts` exports, so the main window links in the web
// build and a new desktop export cannot break it silently. Static, like the phone client's parity test.
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { exportedNames } from '../remote/remoteTauri.parity.test'

const desktop = exportedNames(readFileSync(fileURLToPath(new URL('../tauri.ts', import.meta.url)), 'utf8'))
const webSource = readFileSync(fileURLToPath(new URL('./webTauri.ts', import.meta.url)), 'utf8')
const web = new Set(exportedNames(webSource))

describe('webTauri export parity with tauri.ts', () => {
  it('exports every name tauri.ts exports', () => {
    expect(desktop.filter((name) => !web.has(name)), `webTauri.ts is missing: ${desktop.filter((name) => !web.has(name)).join(', ')}`).toEqual([])
  })
  it('runs the full window against the real daemon, never fixtures, never the Tauri packages', () => {
    expect(webSource).toMatch(/export const inDesktop = true/)
    expect(webSource).toMatch(/export const previewMode = false/)
    expect(webSource).not.toMatch(/@tauri-apps|fixtureBridge|__TAURI/)
  })
})
