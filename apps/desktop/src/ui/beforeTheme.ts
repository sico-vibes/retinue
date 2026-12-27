// Turning a theme off gives back what the owner had before it (22 December 2026). A theme brings its own look, corners,
// motion, icons and fonts; the first one to go on leaves the old values in `appearance.beforeTheme`, and going back to
// no theme writes them again. Moving from one theme to another keeps the first note.
import { rpc } from '../tauri'
import { setThemeStyle } from '../blob/retinue'
import { isThemeStyle, type ThemeStyle } from './appearance'
import { hydrateCorners, isCorners, type Corners } from './corners'
import { applyFonts, applyHeadingFont } from './fonts'
import { hydrateMotion, isMotionChoice } from './motionPrefs'
import { ICON_PACK_KEY, ICON_PACK_NAV_KEY, isIconPack, type IconPack } from './icons/iconPackIds'
import { currentIconPreferences, hydrateIconPack } from './icons/iconPackState'
import { FEATURED_THEMES, THEMES_MAX, activeThemePack, installThemePack, removeThemePack, setActiveThemePack, type MotionChoice, type ThemePack } from './themePacks'

export const BEFORE_THEME_KEY = 'appearance.beforeTheme'
export interface Wearing { style: ThemeStyle; corners: Corners; motion: MotionChoice; iconPack: IconPack; iconPackNav: IconPack | ''; font: string; monoFont: string; headingFont: string }

function cached(key: string) { try { return localStorage.getItem(key) ?? '' } catch { return '' } }
function writeCache(key: string, value: string) { try { localStorage.setItem(key, value) } catch { /* the daemon keeps it */ } }
const set = (key: string, value: unknown) => rpc('settings.set', { key, value })

/** What the window has on now, from the daemon's own list; a setting that was never saved is at its default. */
function wearing(settings: Record<string, unknown>): Wearing {
  const text = (key: string) => typeof settings[key] === 'string' ? settings[key] as string : ''
  const icons = currentIconPreferences()
  const style = settings['appearance.style'], corners = settings['appearance.corners'], motion = settings['appearance.motion'], pack = settings[ICON_PACK_KEY], nav = settings[ICON_PACK_NAV_KEY]
  return {
    style: isThemeStyle(style) ? style : document.documentElement.dataset.style === 'stone' ? 'stone' : 'haze',
    corners: isCorners(corners) ? corners : 'round', motion: isMotionChoice(motion) ? motion : 'default',
    iconPack: isIconPack(pack) ? pack : icons.content, iconPackNav: isIconPack(nav) ? nav : '',
    font: text('appearance.font'), monoFont: text('appearance.monoFont'), headingFont: text('appearance.headingFont'),
  }
}

/** A stored note, or null when there is none or it cannot be read whole. */
export function parseBeforeTheme(value: unknown): Wearing | null {
  const raw = value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : null
  if (!raw || !isThemeStyle(raw.style) || !isCorners(raw.corners) || !isMotionChoice(raw.motion) || !isIconPack(raw.iconPack)) return null
  if (raw.iconPackNav !== '' && !isIconPack(raw.iconPackNav)) return null
  if (![raw.font, raw.monoFont, raw.headingFont].every((font) => typeof font === 'string')) return null
  return raw as unknown as Wearing
}

/** Save each part and show it. A part that is not given stays as it is. */
async function wear(parts: Partial<Wearing>, style: ThemeStyle) {
  await set('appearance.style', style); setThemeStyle(style)
  if (parts.corners !== undefined) { await set('appearance.corners', parts.corners); hydrateCorners(parts.corners) }
  if (parts.motion !== undefined) { await set('appearance.motion', parts.motion); hydrateMotion(parts.motion) }
  for (const [key, value] of [[ICON_PACK_KEY, parts.iconPack], [ICON_PACK_NAV_KEY, parts.iconPackNav]] as const) {
    if (value === undefined) continue
    await set(key, value); hydrateIconPack(key, value)
  }
  if (parts.font !== undefined || parts.monoFont !== undefined) {
    const ui = parts.font ?? cached('retinue.font'), mono = parts.monoFont ?? cached('retinue.monoFont')
    await set('appearance.font', ui); await set('appearance.monoFont', mono)
    writeCache('retinue.font', ui); writeCache('retinue.monoFont', mono)
    void applyFonts(ui, mono, style)
  }
  if (parts.headingFont !== undefined) {
    await set('appearance.headingFont', parts.headingFont); writeCache('retinue.headingFont', parts.headingFont)
    void applyHeadingFont(parts.headingFont)
  }
}

/** Put a theme on: note what was there, then its look, its defaults and the theme itself. */
export async function applyThemeWithDefaults(pack: ThemePack) {
  const { corners, motion, iconPack, iconPackNav, font, monoFont, headingFont } = pack.defaults ?? {}
  const parts = { corners, motion, iconPack, iconPackNav, font, monoFont, headingFont } as Partial<Wearing>
  if (activeThemePack()) { await wear(parts, pack.base); await setActiveThemePack(pack.id); return }
  const before = wearing(await rpc<Record<string, unknown>>('settings.get') ?? {})
  await set(BEFORE_THEME_KEY, before)
  try { await wear(parts, pack.base); await setActiveThemePack(pack.id) } catch (error) {
    // Half on is worse than not on: give everything back, then say what failed.
    try { await wear(before, before.style); await set(BEFORE_THEME_KEY, null) } catch { /* The note stays, so Turn off can still restore it. */ }
    throw error
  }
}

/** Take the theme off and give back what the owner had. A theme from before this was kept leaves its look on, as it did. */
export async function turnThemeOff() {
  const settings = await rpc<Record<string, unknown>>('settings.get')
  const before = parseBeforeTheme(settings?.[BEFORE_THEME_KEY])
  if (before) await wear(before, before.style)
  await setActiveThemePack('')
  if (settings?.[BEFORE_THEME_KEY] != null) await set(BEFORE_THEME_KEY, null)
}

export const isBuiltInTheme = (id: string) => FEATURED_THEMES.some((pack) => pack.id === id)
/** A theme that comes with Retinue installs itself when it is applied, and makes room for itself the same way. */
export async function putThemeOn(pack: ThemePack, installed: readonly ThemePack[]) {
  if (!installed.some((item) => item.id === pack.id)) {
    const spare = installed.length >= THEMES_MAX ? installed.find((item) => isBuiltInTheme(item.id) && item.id !== activeThemePack()?.id) : undefined
    if (spare) await removeThemePack(spare.id)
    await installThemePack(pack)
  }
  await applyThemeWithDefaults(pack)
}
