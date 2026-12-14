import { describe, expect, it } from 'vitest'
import { renderToStaticMarkup } from 'react-dom/server'
import { ThinkingLoader } from './ThinkingLoaders'
import { THINKING_LOADER_IDS, THINKING_LOADER_LABELS, isThinkingLoaderId } from './ids'

const PIECES: Record<string, number> = { liquid: 3, popping: 3, grid: 9, triple: 3, 'morph-ring': 4, 'diamond-grid': 4, 'bouncing-square': 2, 'floating-diamonds': 3, 'flip-square': 1, 'morphing-shape': 2, 'spinning-squares': 2, 'square-grid': 4, 'diamond-spin': 1, 'shape-shift': 8 }

describe('ThinkingLoader', () => {
  it('renders each of the fourteen marks with its own piece count and no live region', () => {
    for (const id of THINKING_LOADER_IDS) {
      const html = renderToStaticMarkup(<ThinkingLoader id={id} />)
      expect(html, id).toContain(`data-loader="${id}"`)
      expect(html, id).toContain(`dm-tl-${id}`)
      expect(html, id).toContain('aria-hidden="true"')
      expect((html.match(/<i><\/i>/g) ?? []).length, id).toBe(PIECES[id])
      expect(html, id).not.toContain('role="status"')
    }
  })

  it('has a label for every pick and accepts only the fourteen ids', () => {
    expect(THINKING_LOADER_IDS).toHaveLength(14)
    for (const id of THINKING_LOADER_IDS) expect(THINKING_LOADER_LABELS[id]).toBeTruthy()
    expect(isThinkingLoaderId('liquid')).toBe(true)
    expect(isThinkingLoaderId('spinner')).toBe(false)
    expect(isThinkingLoaderId(undefined)).toBe(false)
    // The retired ten (14 December 2026) are no longer ids; a saved pool of them falls back to all fourteen.
    expect(isThinkingLoaderId('pulse')).toBe(false)
  })

  it('animates only transform and opacity, and never a layout or paint property', async () => {
    const { readFileSync } = await import('node:fs')
    const css = readFileSync(new URL('./thinking-loaders.css', import.meta.url), 'utf8')
    for (const block of css.match(/@keyframes[^{]+\{(?:[^{}]*\{[^}]*\})+\s*\}/g) ?? []) {
      const props = [...block.matchAll(/([a-z-]+)\s*:/g)].map((match) => match[1])
      for (const prop of props) expect(['transform', 'opacity'], `${block.slice(0, 40)} uses ${prop}`).toContain(prop)
    }
  })
})
