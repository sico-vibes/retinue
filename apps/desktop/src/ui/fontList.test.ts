import { describe, expect, it } from 'vitest'
import { dedupeFamilies, fontList, isSymbolFont, parseLocalFonts, searchFonts } from './fontList'

describe('font list', () => {
  it('deduplicates installed families regardless of case and sorts them', () => {
    expect(dedupeFamilies(['Segoe UI', 'segoe ui', ' Arial ', '', 'Arial', 'Wingdings'])).toEqual(['Arial', 'Segoe UI', 'Wingdings'])
  })

  it('reads one family from each installed face', () => {
    expect(parseLocalFonts([{ family: 'Segoe UI' }, { family: 'Segoe UI' }, { family: null }, { family: 'Arial' }])).toEqual(['Arial', 'Segoe UI'])
  })

  it('keeps a bundled font once and lists the rest as installed', () => {
    const list = fontList(['inter', 'Inter', 'Segoe UI'])
    expect(list.bundled.some((entry) => entry.value === 'inter')).toBe(true)
    expect(list.system.map((entry) => entry.value)).toEqual(['Segoe UI'])
  })

  it('keeps only the mono and pixel bundled fonts for the code picker', () => {
    const list = fontList([], ['Mono', 'Pixel'])
    expect(list.bundled.every((entry) => entry.category === 'Mono' || entry.category === 'Pixel')).toBe(true)
    expect(list.bundled.some((entry) => entry.value === 'jetbrains-mono')).toBe(true)
    expect(list.bundled.some((entry) => entry.value === 'inter')).toBe(false)
    // A family whose bundled entry is hidden by the category is still offered as an installed font.
    expect(fontList(['Inter'], ['Mono', 'Pixel']).system.some((entry) => entry.value === 'Inter')).toBe(true)
  })

  it('recognises symbol fonts whose own name is unreadable', () => {
    for (const family of ['Wingdings', 'Wingdings 2', 'Webdings', 'Marlett', 'Symbol', 'Symbols Nerd Font', 'Segoe MDL2 Assets', 'Segoe Fluent Icons', 'Segoe UI Symbol', 'Noto Sans Symbols 2', 'Material Icons']) {
      expect(isSymbolFont(family), family).toBe(true)
    }
    for (const family of ['Inter', 'Segoe UI', 'JetBrains Mono', 'Noto Sans JP']) expect(isSymbolFont(family), family).toBe(false)
  })

  it('searches names and families by case-insensitive substring, prefix first', () => {
    const { bundled } = fontList()
    expect(searchFonts(bundled, 'MONO').map((entry) => entry.label)).toEqual([
      'DM Mono', 'Geist Mono', 'IBM Plex Mono', 'JetBrains Mono', 'Space Mono',
    ].sort((left, right) => left.localeCompare(right, undefined, { sensitivity: 'base' })))
    const system = fontList(['Segoe UI', 'Segoe Script']).system
    expect(searchFonts(system, 'script').map((entry) => entry.value)).toEqual(['Segoe Script'])
    expect(searchFonts(system, 'nothing here')).toEqual([])
    expect(searchFonts(system, '  ')).toHaveLength(system.length)
  })
})
