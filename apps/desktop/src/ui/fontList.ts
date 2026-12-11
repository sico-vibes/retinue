import { FONT_CATALOGUE, type FontCategory } from './fonts'

/**
 * One row of the font picker. `value` is exactly what `appearance.font`,
 * `appearance.monoFont` or `appearance.headingFont` stores: a bundled font id,
 * an installed family name, or '' for the look's default.
 */
export type FontListEntry = {
  value: string
  label: string
  family: string
  source: 'bundled' | 'system'
  symbol: boolean
  category?: FontCategory
}

/** What `window.queryLocalFonts()` returns, reduced to the one field we read. */
export type LocalFontFace = { family?: string | null }

export type FontList = { bundled: FontListEntry[]; system: FontListEntry[] }

// Symbol faces whose own name cannot be read in their own face (owner, 10 December 2026).
// The sample beside the name shows what the face draws instead.
const SYMBOL_FONT = /^(?:wingdings|webdings|bookshelf symbol|marlett|symbols?|seg(?:oe)? mdl2 assets|segoe fluent icons|segoe ui symbol|noto (?:sans|serif) symbols|apple symbols|material (?:icons|symbols)|font ?awesome|icomoon|dashicons|genericons)\b/i

export function isSymbolFont(family: string): boolean {
  return SYMBOL_FONT.test(family.trim())
}

/** Installed families, deduplicated by family regardless of case, alphabetical. */
export function dedupeFamilies(families: readonly string[]): string[] {
  const seen = new Set<string>()
  const unique: string[] = []
  for (const raw of families) {
    const family = raw.trim()
    if (!family) continue
    const key = family.toLocaleLowerCase()
    if (seen.has(key)) continue
    seen.add(key)
    unique.push(family)
  }
  return unique.sort((left, right) => left.localeCompare(right, undefined, { sensitivity: 'base' }))
}

/** `queryLocalFonts()` returns one record per face; the picker lists families. */
export function parseLocalFonts(faces: readonly LocalFontFace[]): string[] {
  return dedupeFamilies(faces.flatMap((face) => typeof face.family === 'string' ? [face.family] : []))
}

/**
 * The two sections of the picker. A bundled font wins over an installed copy of
 * the same family, because its stored id is the one that already exists.
 * `categories` narrows the bundled section (the code picker keeps Mono and Pixel).
 */
export function fontList(families: readonly string[] = [], categories?: readonly FontCategory[]): FontList {
  const bundled = FONT_CATALOGUE
    .filter((font) => !categories || categories.includes(font.category))
    .map((font): FontListEntry => ({
      value: font.id,
      label: font.label,
      family: font.family,
      source: 'bundled',
      symbol: isSymbolFont(font.family),
      category: font.category,
    }))
  const bundledFamilies = new Set(bundled.map((font) => font.family.toLocaleLowerCase()))
  const system = dedupeFamilies(families)
    .filter((family) => !bundledFamilies.has(family.toLocaleLowerCase()))
    .map((family): FontListEntry => ({
      value: family,
      label: family,
      family,
      source: 'system',
      symbol: isSymbolFont(family),
    }))
  return { bundled, system }
}

/** Case-insensitive substring match on the name and the family, prefix matches first. */
export function searchFonts(entries: readonly FontListEntry[], query: string): FontListEntry[] {
  const needle = query.trim().toLocaleLowerCase()
  if (!needle) return [...entries]
  return entries
    .filter((entry) => entry.label.toLocaleLowerCase().includes(needle) || entry.family.toLocaleLowerCase().includes(needle))
    .sort((left, right) => {
      const leftStarts = left.label.toLocaleLowerCase().startsWith(needle) ? 0 : 1
      const rightStarts = right.label.toLocaleLowerCase().startsWith(needle) ? 0 : 1
      return leftStarts - rightStarts || left.label.localeCompare(right.label, undefined, { sensitivity: 'base' })
    })
}
