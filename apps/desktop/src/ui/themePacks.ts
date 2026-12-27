// Installable themes (owner, 10 December 2026; AGENTS.md amendment of that day). A theme is data, never code: a
// `retinue-theme` JSON package with values for an allowlisted set of Retinue's own tokens, light and dark, optional
// defaults, an optional built-in kit id and a restricted CSS string. The installed packages live in the daemon setting
// `appearance.themes`, the applied one in `appearance.themePack`; localStorage only paints the first frame right.
// Every package is checked here on install and again on apply, so a stored value that slipped past the daemon (an old
// backup, a hand edit) can still never load a remote file or reach outside its own scope.
import { useSyncExternalStore } from 'react'
import { rpc } from '../tauri'
import { FONT_CATALOGUE } from './fonts'
import { CORNER_MAX } from './corners'
import { accentTokens, normalizeAccent } from './appearance'
import { isIconPack, type IconPack } from './icons/iconPackIds'
import libraryPack from './themePacks/library.retinue-theme.json'
import midnightPack from './themePacks/midnight.retinue-theme.json'
import paperPack from './themePacks/paper.retinue-theme.json'
import emberPack from './themePacks/ember.retinue-theme.json'
import forestPack from './themePacks/forest.retinue-theme.json'
import graphitePack from './themePacks/graphite.retinue-theme.json'
import lilacPack from './themePacks/lilac.retinue-theme.json'
import workspacePack from './themePacks/workspace.retinue-theme.json'
import onyxPack from './themePacks/onyx.retinue-theme.json'
import portraitPack from './themePacks/portrait.retinue-theme.json'
import './kits/uilibrary/kit.css'
import './kits/onyx/onyx.css'
import './kits/portrait/portrait.css'

/** Retinue's own tokens a theme may set. Anything else in a package is refused, so a theme can't break layout. */
export const THEME_TOKENS = [
  'accent', 'surface-app', 'surface-sidebar', 'surface-panel', 'surface-raised', 'surface-overlay', 'surface-input', 'surface-hover',
  'surface-selected', 'surface-selected-strong', 'surface-subtle', 'surface-disabled', 'surface-avatar', 'surface-primary-hover',
  'surface-danger', 'surface-warning', 'surface-error-subtle', 'surface-permission', 'surface-permission-icon', 'surface-toggle-off',
  'surface-toggle-knob', 'text-1', 'text-2', 'text-3', 'text-inverse', 'text-avatar', 'line', 'line-soft', 'line-strong', 'line-focus',
  'status-working', 'status-working-text', 'status-danger', 'status-danger-text', 'status-success', 'danger-ink', 'scroll-thumb',
  'code-comment', 'code-string', 'code-keyword', 'code-number', 'code-name', 'tree-line', 'font-ui', 'font-mono', 'font-heading', 'corner', 'shadow-pop',
] as const
// `workspace` (14 December 2026) changes the shell: a list of places at the top of the sidebar (kits/workspace).
// `onyx` (24 December 2026) lays the conversation and details as sheets and puts the employee's card in the details panel.
// `portrait` (25 December 2026) opens the details with the employee's picture and lights the window in their colour.
export const THEME_KITS = ['uilibrary', 'workspace', 'onyx', 'portrait'] as const
export const MOTION_CHOICES = ['reduced', 'slow', 'default', 'fast'] as const
export type ThemeKit = typeof THEME_KITS[number]
export type MotionChoice = typeof MOTION_CHOICES[number]
/** Kits whose details panel opens with the employee and their week, and in which form (EmployeeCard.tsx). */
const EMPLOYEE_FORMS: Partial<Record<ThemeKit, 'card' | 'portrait'>> = { onyx: 'card', portrait: 'portrait' }
/** Kits whose pages have no coloured banner (FlairBanner.tsx). */
const PLAIN_PAGE_KITS: readonly ThemeKit[] = ['onyx', 'portrait']
export type ThemeTokens = Partial<Record<typeof THEME_TOKENS[number], string>>

export interface ThemePack {
  format: 'retinue-theme'
  version: 1
  id: string
  name: string
  author?: string
  description?: string
  experimental?: boolean
  /** The official look it sits on. */
  base: 'stone' | 'haze'
  kit?: ThemeKit
  tokens: { both?: ThemeTokens; dark?: ThemeTokens; light?: ThemeTokens }
  css?: string
  defaults?: { corners?: number; font?: string; headingFont?: string; monoFont?: string; motion?: MotionChoice; iconPack?: IconPack; iconPackNav?: IconPack | '' }
}

export const THEME_CSS_MAX = 64 * 1024
export const THEMES_MAX = 12
const ID = /^[a-z0-9][a-z0-9-]{0,39}$/
// Colours, var(), calc(), color-mix(), font lists and shadows. No url(), no braces, no semicolons, no escapes.
const TOKEN_VALUE = /^[#a-zA-Z0-9 ().,%/+\-*"'_]{1,240}$/
const FORBIDDEN = /@import|expression\s*\(|javascript:|vbscript:|behavior\s*:|-moz-binding|<\/?|\\|@charset|@namespace|@font-face/i
/** The other CSS functions that load a picture. They take the address as plain text, so the `url()` check never sees it. */
const PICTURE_CALL = /(?:^|[^\w-])(?:-webkit-)?(?:image-set|image|cross-fade|element|src)\s*\(/i
const URL_CALL = /url\s*\(\s*(['"]?)([^'")]*)/gi
const DATA_IMAGE = /^data:image\/(png|jpeg|webp|gif|avif|svg\+xml)[;,]/i

/** A theme's CSS, accepted only if it loads nothing and stays inside its own block. */
export function checkThemeCss(css: string): string | null {
  if (css.length > THEME_CSS_MAX) return `The theme's CSS is over ${THEME_CSS_MAX / 1024} KB.`
  if (FORBIDDEN.test(css)) return "The theme's CSS uses something themes may not (an import, a script, an escape or a font file)."
  if (PICTURE_CALL.test(css)) return 'A theme may only use a picture through url(data:image), never image-set() and the like.'
  // Its CSS sits inside the theme's own rule, where an engine drops @keyframes without a word.
  if (/@(?:-webkit-)?keyframes/i.test(css)) return "The theme's CSS may not bring its own animations (@keyframes)."
  for (const match of css.matchAll(URL_CALL)) if (!DATA_IMAGE.test(match[2] ?? '')) return 'A theme may only use images written into it (data:image), never a file from the network.'
  let depth = 0
  for (const char of css) { if (char === '{') depth++; else if (char === '}') { depth--; if (depth < 0) return "The theme's CSS closes more blocks than it opens." } }
  if (depth !== 0) return "The theme's CSS leaves a block open."
  return null
}

function checkTokens(tokens: unknown, where: string): string | null {
  if (tokens === undefined) return null
  if (!tokens || typeof tokens !== 'object' || Array.isArray(tokens)) return `"${where}" must be a set of token values.`
  for (const [key, value] of Object.entries(tokens)) {
    if (!(THEME_TOKENS as readonly string[]).includes(key)) return `"${key}" is not a token a theme can set.`
    if (typeof value !== 'string' || !TOKEN_VALUE.test(value) || /url\s*\(|expression|javascript/i.test(value) || PICTURE_CALL.test(value)) return `The value for "${key}" is not allowed.`
  }
  return null
}

const fontIds = () => new Set(FONT_CATALOGUE.map((font) => font.id))

/** Read and check a package. Returns the pack, or the first reason it is refused, in a sentence for the owner. */
export function parseThemePack(input: unknown): { ok: true; pack: ThemePack } | { ok: false; error: string } {
  let raw = input
  if (typeof raw === 'string') { try { raw = JSON.parse(raw) } catch { return { ok: false, error: 'This file is not a theme (it is not JSON).' } } }
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return { ok: false, error: 'This file is not a theme.' }
  const pack = raw as Record<string, unknown>
  if (pack.format !== 'retinue-theme') return { ok: false, error: 'This file is not a Retinue theme (its "format" is not "retinue-theme").' }
  if (pack.version !== 1) return { ok: false, error: 'This theme was made for a newer Retinue.' }
  if (typeof pack.id !== 'string' || !ID.test(pack.id)) return { ok: false, error: 'The theme has no valid id (lowercase letters, digits and dashes).' }
  if (typeof pack.name !== 'string' || !pack.name.trim() || pack.name.length > 60) return { ok: false, error: 'The theme needs a name of up to 60 characters.' }
  for (const field of ['author', 'description'] as const) if (pack[field] !== undefined && (typeof pack[field] !== 'string' || (pack[field] as string).length > 280)) return { ok: false, error: `The theme's ${field} is too long.` }
  if (pack.base !== 'stone' && pack.base !== 'haze') return { ok: false, error: 'The theme must sit on Stone or Haze ("base").' }
  if (pack.kit !== undefined && !(THEME_KITS as readonly unknown[]).includes(pack.kit)) return { ok: false, error: 'The theme asks for a component kit this Retinue does not have.' }
  const tokens = pack.tokens
  if (!tokens || typeof tokens !== 'object' || Array.isArray(tokens)) return { ok: false, error: 'The theme has no token values.' }
  for (const mode of Object.keys(tokens)) if (!['both', 'dark', 'light'].includes(mode)) return { ok: false, error: `"${mode}" is not a colour mode (both, dark or light).` }
  for (const mode of ['both', 'dark', 'light'] as const) { const error = checkTokens((tokens as Record<string, unknown>)[mode], mode); if (error) return { ok: false, error } }
  if (pack.css !== undefined) { if (typeof pack.css !== 'string') return { ok: false, error: "The theme's CSS must be text." }; const error = checkThemeCss(pack.css); if (error) return { ok: false, error } }
  const defaults = pack.defaults
  if (defaults !== undefined) {
    if (!defaults || typeof defaults !== 'object' || Array.isArray(defaults)) return { ok: false, error: "The theme's defaults are not readable." }
    const value = defaults as Record<string, unknown>
    if (value.corners !== undefined && !(Number.isInteger(value.corners) && (value.corners as number) >= 0 && (value.corners as number) <= CORNER_MAX)) return { ok: false, error: `Corners must be 0 to ${CORNER_MAX} px.` }
    for (const key of ['font', 'headingFont', 'monoFont'] as const) if (value[key] !== undefined && !fontIds().has(String(value[key]))) return { ok: false, error: `The font "${String(value[key])}" is not one Retinue has.` }
    if (value.motion !== undefined && !(MOTION_CHOICES as readonly unknown[]).includes(value.motion)) return { ok: false, error: 'The motion default must be reduced, slow, default or fast.' }
    if (value.iconPack !== undefined && !isIconPack(value.iconPack)) return { ok: false, error: 'The theme asks for an icon pack this Retinue does not have.' }
    if (value.iconPackNav !== undefined && value.iconPackNav !== '' && !isIconPack(value.iconPackNav)) return { ok: false, error: 'The theme asks for a navigation icon pack this Retinue does not have.' }
  }
  return { ok: true, pack: raw as ThemePack }
}

/** Themes offered to install before the market exists. Each is the same data a downloaded file would be. */
export const FEATURED_THEMES: readonly ThemePack[] = [onyxPack, portraitPack, midnightPack, paperPack, emberPack, forestPack, graphitePack, lilacPack, workspacePack, libraryPack] as ThemePack[]

/** `skipped`: this run opened without the theme (themeHold.ts). The stored choice stays as it was. */
type State = { installed: ThemePack[]; active: string; skipped?: boolean }
const CACHE = 'retinue.themePacks'
const listeners = new Set<() => void>()
function readCache(): State {
  try {
    const raw = JSON.parse(localStorage.getItem(CACHE) ?? 'null') as State | null
    if (!raw || !Array.isArray(raw.installed)) return { installed: [], active: '' }
    const installed = raw.installed.flatMap((pack) => { const result = parseThemePack(pack); return result.ok ? [result.pack] : [] })
    return { installed, active: installed.some((pack) => pack.id === raw.active) ? raw.active : '' }
  } catch { return { installed: [], active: '' } }
}
let state: State = readCache()

function tokenBlock(selector: string, tokens: ThemeTokens | undefined) {
  const lines = Object.entries(tokens ?? {}).map(([key, value]) => `--${key}: ${value};`)
  return lines.length ? `${selector} { ${lines.join(' ')} }\n` : ''
}

/** Haze paints from its own ladder (`--z-*`), so a theme that sits on Haze has to reach that ladder too, or it changes nothing. */
const HAZE_LADDER: Partial<Record<typeof THEME_TOKENS[number], readonly string[]>> = {
  'surface-app': ['z-page', 'z-canvas'], 'surface-sidebar': ['z-chrome', 'haze-base'], 'surface-raised': ['z-surface'],
  'surface-selected': ['z-raised', 'haze-glass'], 'surface-overlay': ['z-float', 'z-raised'], 'text-3': ['z-faint'], accent: ['haze-tint'],
}
/** The theme's own accent answers wherever the owner has not picked one: an accent chosen in Settings is set inline and wins. */
function accentBlock(selector: string, tokens: ThemeTokens | undefined): string {
  const accent = normalizeAccent(tokens?.accent)
  if (!accent) return ''
  const { pressed, soft, ink } = accentTokens(accent)
  return `${selector} { --user-accent: ${accent}; --user-accent-pressed: ${pressed}; --user-accent-soft: ${soft}; --user-accent-ink: ${ink}; }\n`
}
function hazeBlock(selector: string, tokens: ThemeTokens | undefined): string {
  const lines = Object.entries(tokens ?? {}).flatMap(([key, value]) => (HAZE_LADDER[key as keyof ThemeTokens] ?? []).map((name) => `--${name}: ${value};`))
  return lines.length ? `${selector} { ${lines.join(' ')} }\n` : ''
}

/** The stylesheet a pack becomes. Dark first, light after; its own CSS nested under the pack, so it can't style the rest. */
export function themePackCss(pack: ThemePack): string {
  const plain = `:root[data-pack="${pack.id}"]`
  // Haze's own token block carries seven classes' worth of weight; a theme on Haze has to outrank it.
  const scope = pack.base === 'haze' ? `:root${`[data-pack="${pack.id}"]`.repeat(8)}` : plain
  const blocks = [[scope, pack.tokens.both], [`${scope}[data-theme="dark"]`, pack.tokens.dark], [`${scope}[data-theme="light"]`, pack.tokens.light]] as const
  // Your own message takes the theme's tone. Haze already mixes it from the theme's accent; a kit draws its own.
  const bubble = (selector: string, tokens: ThemeTokens | undefined) => pack.base === 'stone' && tokens?.['surface-selected'] ? `${selector} { --bubble-user: ${tokens['surface-selected']}; }\n` : ''
  return blocks.map(([selector, tokens]) => tokenBlock(selector, tokens) + bubble(selector, tokens) + accentBlock(selector, tokens) + (pack.base === 'haze' ? hazeBlock(`${selector}[data-style="haze"]`, tokens) : '')).join('')
    + (pack.css && !checkThemeCss(pack.css) ? `${scope} {\n${pack.css}\n}\n` : '')
}

export function applyThemePack(root: HTMLElement = document.documentElement) {
  const pack = state.skipped ? undefined : state.installed.find((item) => item.id === state.active)
  let style = document.getElementById('retinue-theme-pack') as HTMLStyleElement | null
  if (!pack) {
    delete root.dataset.pack; delete root.dataset.kit
    style?.remove()
    return
  }
  if (!style) { style = document.createElement('style'); style.id = 'retinue-theme-pack'; document.head.append(style) }
  style.textContent = themePackCss(pack)
  root.dataset.pack = pack.id
  if (pack.kit) root.dataset.kit = pack.kit; else delete root.dataset.kit
}

function commit(next: State) {
  state = next
  try { localStorage.setItem(CACHE, JSON.stringify({ installed: next.installed, active: next.active })) } catch { /* the daemon keeps it */ }
  applyThemePack()
  for (const listener of listeners) listener()
}

export function useThemePacks(): State {
  return useSyncExternalStore((listener) => { listeners.add(listener); return () => { listeners.delete(listener) } }, () => state, () => state)
}
function useKit(): ThemeKit | undefined {
  const { installed, active, skipped } = useThemePacks()
  if (skipped) return undefined
  return installed.find((pack) => pack.id === active)?.kit
}
/** How the applied theme shows the employee at the top of the details panel, or null for the plain heading. */
export function useEmployeeForm(): 'card' | 'portrait' | null { const kit = useKit(); return (kit && EMPLOYEE_FORMS[kit]) ?? null }
export function usePlainPages(): boolean { const kit = useKit(); return !!kit && PLAIN_PAGE_KITS.includes(kit) }
export function activeThemePack(): ThemePack | null { return state.installed.find((pack) => pack.id === state.active) ?? null }

/** Install (or update) a checked pack. The daemon checks the shape and size again. */
export async function installThemePack(input: unknown): Promise<ThemePack> {
  const result = parseThemePack(input)
  if (!result.ok) throw new Error(result.error)
  const installed = [...state.installed.filter((pack) => pack.id !== result.pack.id), result.pack]
  if (installed.length > THEMES_MAX) throw new Error(`Retinue keeps up to ${THEMES_MAX} themes. Remove one first.`)
  await rpc('settings.set', { key: 'appearance.themes', value: installed })
  commit({ ...state, installed })
  return result.pack
}

export async function removeThemePack(id: string) {
  const installed = state.installed.filter((pack) => pack.id !== id)
  if (state.active === id) await rpc('settings.set', { key: 'appearance.themePack', value: '' })
  await rpc('settings.set', { key: 'appearance.themes', value: installed })
  commit({ ...state, installed, active: state.active === id ? '' : state.active })
}

/** Apply an installed pack ('' for none). Its look and defaults are the caller's to save (see AppearancePage). */
export async function setActiveThemePack(id: string) {
  if (id && !state.installed.some((pack) => pack.id === id)) return
  await rpc('settings.set', { key: 'appearance.themePack', value: id })
  commit({ installed: state.installed, active: id })
}

/** Leave the theme off until the next start. Returns the theme that was left off, or null when none is on. */
export function skipThemeThisRun(): ThemePack | null {
  const pack = activeThemePack()
  if (pack && !state.skipped) commit({ ...state, skipped: true })
  return pack
}

/** Values the daemon sent. Invalid packs are dropped here and never written back. */
export function hydrateThemePacks(value: unknown) {
  if (!Array.isArray(value)) return
  const installed = value.flatMap((pack) => { const result = parseThemePack(pack); return result.ok ? [result.pack] : [] })
  commit({ ...state, installed, active: installed.some((pack) => pack.id === state.active) ? state.active : '' })
}
export function hydrateActiveThemePack(value: unknown) {
  if (typeof value !== 'string') return
  if (value && !state.installed.some((pack) => pack.id === value)) { state = { ...state, active: value }; return }
  if (value !== state.active) commit({ ...state, active: value })
}

if (typeof document !== 'undefined') applyThemePack()
