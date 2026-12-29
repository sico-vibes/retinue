import { useEffect, useRef, useState, type ReactNode } from 'react'
import { setWorkMode, useWorkMode } from './workMode'
import { rpc } from '../tauri'
import { setThemeStyle, useThemeStyle } from '../blob/retinue'
import { applyFonts, FONT_CATALOGUE, FONT_DEFAULTS } from './fonts'
import { FontPicker } from './FontPicker'
import { THEME_LOOKS } from './appearance'
import { AccentPicker } from './AccentPicker'
import { ChatBackgroundSettings, HazeTuningSettings } from './ChatBackground'
import { useAccentColor, setAccentColor } from '../blob/retinue'
import { RowSegments, SettingsGroup, SettingsRow } from './SettingsParts'
import { settingEntry } from './settingsIndex'
import { toast } from './parts'
import { WINDOW_LAYOUTS, setWindowLayout, useWindowLayout } from './desk/layoutPref'
import { LookPicker } from './LookPicker'
import { applyAppearance, type ThemeChoice, type TextSizeChoice } from './appearance'
import { setDensity as updateDensity, useDensity } from './uiPrefs'
import { CORNER_MAX, CORNER_PRESETS, cornerPx, setCorners, useCorners, type CornerPreset } from './corners'
import { MotionRow, ThemePackSettings, ThinkingLoaderRows } from './ThemePackSettings'
import { useThemePacks } from './themePacks'
import { applyHeadingFont } from './fonts'
import { IconPackSettings } from './icons/IconPackSettings'
import './appearancePage.css'

function cachedValue(key: string, fallback = '') { try { return localStorage.getItem(key) ?? fallback } catch { return fallback } }
function writeCache(key: string, value: string) { try { localStorage.setItem(key, value) } catch { /* The daemon remains the persisted source. */ } }
function savedAppearance() { try { return JSON.parse(localStorage.getItem('retinue.appearance') ?? '{}') as Record<string, unknown> } catch { return {} } }
/** `children` are the rows Settings itself owns (the employee list), placed after the text. */
export function AppearancePage({ children }: { children?: ReactNode }) {
  const workMode = useWorkMode()
  const style = useThemeStyle(); const accent = useAccentColor()
  const [uiFont, setUiFont] = useState(cachedValue('retinue.font'))
  const [monoFont, setMonoFont] = useState(cachedValue('retinue.monoFont'))
  const [headingFont, setHeadingFont] = useState(cachedValue('retinue.headingFont'))
  // A theme going on or off brings its own fonts: show what the window has now.
  const themePack = useThemePacks().active
  const [seenPack, setSeenPack] = useState(themePack)
  if (seenPack !== themePack) { setSeenPack(themePack); setUiFont(cachedValue('retinue.font')); setMonoFont(cachedValue('retinue.monoFont')); setHeadingFont(cachedValue('retinue.headingFont')) }
  const layout = useWindowLayout()
  const [themeChoice, setThemeChoice] = useState<ThemeChoice>(() => { const data = savedAppearance(); return ['system','dark','light'].includes(String(data.theme)) ? data.theme as ThemeChoice : 'system' })
  const [textSize, setTextSize] = useState<TextSizeChoice>(() => { const size = document.documentElement.dataset.textSize; return ['small','default','large','larger'].includes(size ?? '') ? size as TextSizeChoice : 'default' })
  const density = useDensity()
  const [fontOpen, setFontOpen] = useState<'ui' | 'mono' | 'heading' | null>(null)
  const textSection = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const element = textSection.current
    if (!element || typeof IntersectionObserver === 'undefined') return
    const observer = new IntersectionObserver((entries) => {
      if (!entries.some((entry) => entry.isIntersecting)) return
      observer.disconnect()
      for (const font of FONT_CATALOGUE) void font.load()
    }, { rootMargin: '120px' })
    observer.observe(element)
    return () => observer.disconnect()
  }, [])
  const save = async (key: string, value: unknown) => { await rpc('settings.set', { key, value }) }
  const pickLook = async (id: typeof THEME_LOOKS[number]['id']) => { await save('appearance.style', id); setThemeStyle(id); void applyFonts(uiFont, monoFont, id) }
  const pickFont = async (mono: boolean, id: string) => { await save(mono ? 'appearance.monoFont' : 'appearance.font', id); writeCache(mono ? 'retinue.monoFont' : 'retinue.font', id); if (mono) setMonoFont(id); else setUiFont(id); void applyFonts(mono ? uiFont : id, mono ? id : monoFont, style) }
  const pickHeading = async (id: string) => { await save('appearance.headingFont', id); writeCache('retinue.headingFont', id); setHeadingFont(id); void applyHeadingFont(id) }
  const fontDefaultLabel = (mono: boolean) => {
    const selectedDefault = FONT_DEFAULTS[style][mono ? 'mono' : 'ui']
    if (selectedDefault) return FONT_CATALOGUE.find((font) => font.id === selectedDefault)?.label ?? selectedDefault
    return mono ? 'Cascadia Mono' : 'System font'
  }
  const remember = (change: Record<string, unknown>) => { try { localStorage.setItem('retinue.appearance', JSON.stringify({ ...savedAppearance(), ...change })) } catch { /* The daemon remains the persisted source. */ } }
  const pickTheme = async (id: ThemeChoice) => { await save('appearance.theme', id); setThemeChoice(id); document.documentElement.dataset.themeChoice = id; remember({ theme: id }); applyAppearance(document.documentElement, id, textSize) }
  const pickTextSize = async (id: TextSizeChoice) => { await save('appearance.textSize', id); setTextSize(id); remember({ textSize: id }); applyAppearance(document.documentElement, themeChoice, id) }
  const failed = () => toast('Could not save that. Try again.', { tone: 'danger' })
  const fonts = {
    ui: { settingKey: 'appearance.font', value: uiFont, hint: 'Menus, messages and every label.', detail: fontDefaultLabel(false) },
    heading: { settingKey: 'appearance.headingFont', value: headingFont, hint: 'Titles and page headings.', detail: 'Same as interface' },
    mono: { settingKey: 'appearance.monoFont', value: monoFont, hint: 'Code, commands and file paths.', detail: fontDefaultLabel(true) },
  } as const
  const picker = (kind: 'ui' | 'heading' | 'mono') => <FontPicker kind={kind} settingKey={fonts[kind].settingKey} label={settingEntry(fonts[kind].settingKey).label} hint={fonts[kind].hint} value={fonts[kind].value} open={fontOpen === kind} onOpenChange={(open) => setFontOpen(open ? kind : null)} onPick={(id) => void (kind === 'heading' ? pickHeading(id) : pickFont(kind === 'mono', id)).catch(failed)} defaultDetail={fonts[kind].detail} />
  // Dark or light first, then the look, then a theme on top of it, then the text; what few people touch waits under More.
  return <div className="appearance-page">
    <SettingsGroup title="Colour">
      <SettingsRow settingKey="appearance.theme"><RowSegments label="Dark or light" value={themeChoice} options={[{ value: 'system', label: 'System' }, { value: 'dark', label: 'Dark' }, { value: 'light', label: 'Light' }]} onSave={pickTheme} /></SettingsRow>
      <SettingsRow settingKey="appearance.accent" hint={style === 'haze' ? 'Also colours the Haze background.' : undefined}><AccentPicker value={accent} onChange={(next) => { void save('appearance.accent', next).then(() => setAccentColor(next), failed) }} /></SettingsRow>
    </SettingsGroup>
    <SettingsGroup title="Look">
      <div className="settings-row stacked" data-setting="appearance.style"><LookPicker value={style} onChange={(id) => void pickLook(id).catch(failed)} variant="cards" /></div>
      <SettingsRow settingKey="appearance.layout" hint={WINDOW_LAYOUTS.find((option) => option.value === layout)?.hint}><RowSegments value={layout} options={WINDOW_LAYOUTS} onSave={setWindowLayout} /></SettingsRow>
      <SettingsRow settingKey="window.workMode" hint={workMode === 'professional' ? 'A plain list of chats, with provider logos and tabs. Nothing is moved.' : 'Your team, with a character for each employee.'}><RowSegments label="Interface mode" value={workMode} options={[{ value: 'employees', label: 'Employees' }, { value: 'professional', label: 'Professional' }]} onSave={(id) => setWorkMode(id)} /></SettingsRow>
    </SettingsGroup>
    <ThemePackSettings />
    <div ref={textSection} className="appearance-text-section"><SettingsGroup title="Text and spacing">
      <SettingsRow settingKey="appearance.textSize"><RowSegments value={textSize} options={[{ value: 'small', label: 'Small' }, { value: 'default', label: 'Default' }, { value: 'large', label: 'Large' }, { value: 'larger', label: 'Larger' }]} onSave={pickTextSize} /></SettingsRow>
      <SettingsRow settingKey="appearance.density"><RowSegments value={density} options={[{ value: 'compact', label: 'Compact' }, { value: 'default', label: 'Default' }, { value: 'roomy', label: 'Roomy' }]} onSave={async (id) => { await save('appearance.density', id); updateDensity(id) }} /></SettingsRow>
      {picker('ui')}{picker('heading')}{picker('mono')}
    </SettingsGroup></div>
    {children}
    <SettingsGroup title="More">
      {(style === 'haze' || themePack) && <CornerRows />}
      <MotionRow />
      <ThinkingLoaderRows />
      <IconPackSettings save={save} />
      {style === 'haze' && <HazeTuningSettings />}
      {style === 'haze' && <ChatBackgroundSettings />}
    </SettingsGroup>
  </div>
}

/** One corner size, for every control, highlight, card, menu, dialog and tooltip (owner, 29 November 2026). */
function CornerRows() {
  const corners = useCorners()
  const px = cornerPx(corners)
  const preset = typeof corners === 'number' ? 'custom' : corners
  return <SettingsRow settingKey="appearance.corners" hint={preset === 'custom' ? `${px} px on every corner in the app.` : 'One size for every corner in the app.'}>
    {preset === 'custom' && <input className="corner-slider" type="range" min={0} max={CORNER_MAX} step={1} value={px} aria-label="Corner size" aria-valuetext={`${px} pixels`} onChange={(event) => setCorners(Number(event.target.value))} />}
    <RowSegments<CornerPreset | 'custom'> value={preset} options={[...CORNER_PRESETS.map((item) => ({ value: item.value, label: item.label })), { value: 'custom', label: 'Custom' }]} onSave={(id) => setCorners(id === 'custom' ? px : id)} />
  </SettingsRow>
}
