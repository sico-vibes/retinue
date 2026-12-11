import { describe, expect, it } from 'vitest'
import { renderToStaticMarkup } from 'react-dom/server'
import { ThinkingLoader } from './ThinkingLoaders'
import { THINKING_LOADER_IDS, THINKING_LOADER_LABELS, isThinkingLoaderId } from './ids'

const PIECES: Record<string, number> = { pulse: 3, wave: 5, bounce: 3, bars: 5, lines: 3, ring: 8, grid: 9, sweep: 1, breathe: 1, pulsate: 3 }

describe('ThinkingLoader', () => {
  it('renders each of the ten marks with its own piece count and no live region', () => {
    for (const id of THINKING_LOADER_IDS) {
      const html = renderToStaticMarkup(<ThinkingLoader id={id} />)
      expect(html, id).toContain(`data-loader="${id}"`)
      expect(html, id).toContain(`dm-tl-${id}`)
      expect(html, id).toContain('aria-hidden="true"')
      expect((html.match(/<i><\/i>/g) ?? []).length, id).toBe(PIECES[id])
      expect(html, id).not.toContain('role="status"')
    }
  })

  it('has a label for every pick and accepts only the ten ids', () => {
    expect(THINKING_LOADER_IDS).toHaveLength(10)
    for (const id of THINKING_LOADER_IDS) expect(THINKING_LOADER_LABELS[id]).toBeTruthy()
    expect(isThinkingLoaderId('pulse')).toBe(true)
    expect(isThinkingLoaderId('spinner')).toBe(false)
    expect(isThinkingLoaderId(undefined)).toBe(false)
  })
})
