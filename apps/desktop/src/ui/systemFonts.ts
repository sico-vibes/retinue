import { previewMode } from '../tauri'
import { parseLocalFonts, type LocalFontFace } from './fontList'

export type SystemFontResult = { status: 'ready' | 'unavailable'; families: string[] }

type QueryLocalFonts = () => Promise<LocalFontFace[]>

declare global {
  interface Window { queryLocalFonts?: QueryLocalFonts }
}

/**
 * Installed fonts through the Local Font Access API (owner, 10 December 2026).
 * The browser asks for permission when this runs, so only the picker calls it,
 * never the Appearance page on mount. A missing API, a refusal or an empty
 * answer all fall back to Retinue's own list.
 */
export async function querySystemFonts(): Promise<SystemFontResult> {
  if (previewMode) {
    const mode = new URLSearchParams(location.search).get('demo-fonts')
    if (mode === 'denied') return { status: 'unavailable', families: [] }
    if (mode === 'installed') {
      const { PREVIEW_FONT_FAMILIES } = await import('../preview/fixtureFonts')
      return { status: 'ready', families: parseLocalFonts(PREVIEW_FONT_FAMILIES.map((family) => ({ family }))) }
    }
    return { status: 'unavailable', families: [] }
  }
  const target = typeof window === 'undefined' ? undefined : window
  const query = target?.queryLocalFonts
  if (!target || !query) return { status: 'unavailable', families: [] }
  try {
    const fonts = await query.call(target)
    return { status: 'ready', families: parseLocalFonts(fonts) }
  } catch {
    return { status: 'unavailable', families: [] }
  }
}

let cached: Promise<SystemFontResult> | null = null
/** One answer per window: reopening a picker or opening another does not ask twice. */
export function loadSystemFonts(): Promise<SystemFontResult> {
  cached ??= querySystemFonts()
  return cached
}
