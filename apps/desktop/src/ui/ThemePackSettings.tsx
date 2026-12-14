// Settings > Appearance > Themes (owner, 10 December 2026): install a theme from a file or from the featured list,
// apply it, take it off, remove it. The theme market will list more here; today the featured list is one theme.
import { useEffect, useRef, useState, type CSSProperties } from 'react'
import { Check, Trash2, Upload } from 'lucide-react'
import { rpc } from '../tauri'
import { setThemeStyle } from '../blob/retinue'
import { ExperimentalTag, SettingsGroup, SettingsRow } from './SettingsParts'
import { SegmentedControl } from './SegmentedControl'
import { FEATURED_THEMES, installThemePack, removeThemePack, setActiveThemePack, useThemePacks, type ThemePack } from './themePacks'
import { setCorners } from './corners'
import { setMotion, useMotion } from './motionPrefs'
import { setThinkingLoaders, toggleThinkingLoaderInPool, useThinkingLoaderPool, useThinkingLoaders, type ThinkingLoaderMode } from './thinkingPrefs'
import { ThinkingLoader } from './kits/amicro/thinking-loaders/ThinkingLoaders'
import { THINKING_LOADER_IDS, THINKING_LOADER_LABELS } from './kits/amicro/thinking-loaders/ids'
import { THINKING_LOADER_BY_ACTIVITY, type TurnActivity } from './turnIndicators'
import './thinkingLoaderSettings.css'
import { applyFonts, applyHeadingFont } from './fonts'
import type { MotionChoice } from './themePacks'
import { ICON_PACK_KEY, ICON_PACK_NAV_KEY } from './icons/iconPackIds'
import { hydrateIconPack } from './icons/iconPackState'

function writeCache(key: string, value: string) { try { localStorage.setItem(key, value) } catch { /* the daemon keeps it */ } }
function cached(key: string) { try { return localStorage.getItem(key) ?? '' } catch { return '' } }

/** Put a theme on: its look first, then its defaults, then the theme itself. */
export async function applyThemeWithDefaults(pack: ThemePack) {
  await rpc('settings.set', { key: 'appearance.style', value: pack.base })
  setThemeStyle(pack.base)
  const defaults = pack.defaults ?? {}
  if (defaults.corners !== undefined) setCorners(defaults.corners)
  if (defaults.motion) setMotion(defaults.motion)
  for (const [key, value] of [[ICON_PACK_KEY, defaults.iconPack], [ICON_PACK_NAV_KEY, defaults.iconPackNav]] as const) {
    if (value === undefined) continue
    await rpc('settings.set', { key, value })
    hydrateIconPack(key, value)
  }
  if (defaults.font !== undefined || defaults.monoFont !== undefined) {
    const ui = defaults.font ?? cached('retinue.font'); const mono = defaults.monoFont ?? cached('retinue.monoFont')
    await rpc('settings.set', { key: 'appearance.font', value: ui }); await rpc('settings.set', { key: 'appearance.monoFont', value: mono })
    writeCache('retinue.font', ui); writeCache('retinue.monoFont', mono)
    void applyFonts(ui, mono, pack.base)
  }
  if (defaults.headingFont !== undefined) {
    await rpc('settings.set', { key: 'appearance.headingFont', value: defaults.headingFont }); writeCache('retinue.headingFont', defaults.headingFont)
    void applyHeadingFont(defaults.headingFont)
  }
  await setActiveThemePack(pack.id)
}

/** The colours a card draws its little window in, for the mode the window is in now. A value that names a kit's own
 * variable (the Library theme) can't be read outside the kit, so the card falls back to a neutral page for it. */
function previewColours(pack: ThemePack, mode: 'dark' | 'light'): CSSProperties {
  const tokens = { ...pack.tokens.both, ...pack.tokens[mode] } as Record<string, string | undefined>
  const pick = (key: string, fallback: string) => { const value = tokens[key]; return value && !value.includes('var(') ? value : fallback }
  const dark = mode === 'dark'
  return {
    '--tc-app': pick('surface-app', dark ? '#0e0e0e' : '#f5f5f5'),
    '--tc-sidebar': pick('surface-sidebar', dark ? '#151515' : '#eeeeee'),
    '--tc-raised': pick('surface-raised', dark ? '#1d1d1d' : '#ffffff'),
    '--tc-line': pick('line', dark ? '#ffffff14' : '#00000014'),
    '--tc-text': pick('text-1', dark ? '#f4f4f4' : '#191919'),
    '--tc-text-2': pick('text-3', dark ? '#959595' : '#595959'),
    '--tc-accent': pick('accent', dark ? '#f4f4f4' : '#191919'),
    '--tc-corner': `${Math.min(pack.defaults?.corners ?? 10, 14) / 2}px`,
  } as CSSProperties
}

const KIT_TAG: Record<string, string> = { uilibrary: 'Components', workspace: 'Changes the layout' }

function ThemeCard({ pack, installed, active, mode, onError }: { pack: ThemePack; installed: boolean; active: boolean; mode: 'dark' | 'light'; onError: (message: string | null) => void }) {
  const [busy, setBusy] = useState(false)
  const run = (work: () => Promise<unknown>) => { setBusy(true); onError(null); void work().catch((error: unknown) => onError(error instanceof Error ? error.message : String(error))).finally(() => setBusy(false)) }
  const apply = () => run(async () => { if (!installed) await installThemePack(pack); await applyThemeWithDefaults(pack) })
  return <article className={`theme-card${active ? ' is-active' : ''}`} data-theme-pack={pack.id} aria-label={pack.name}>
    <button type="button" className="theme-card-preview" style={previewColours(pack, mode)} disabled={busy || active} onClick={apply} aria-label={active ? `${pack.name} is applied` : `Apply ${pack.name}`}>
      <span className="tc-window" aria-hidden="true">
        {pack.kit === 'workspace'
          ? <span className="tc-sidebar is-places"><i /><i /><i /><i /><b /><i className="tc-face" /><i className="tc-face" /></span>
          : <span className="tc-sidebar"><i className="tc-face" /><i className="tc-face" /><i className="tc-face" /></span>}
        <span className="tc-main"><i className="tc-bubble" /><i className="tc-line" /><i className="tc-line is-short" /><i className="tc-composer"><i className="tc-send" /></i></span>
      </span>
      {active && <span className="theme-card-check" aria-hidden="true"><Check size={12} /></span>}
    </button>
    <div className="theme-card-body">
      <div className="theme-card-title">
        <strong>{pack.name}</strong>
        {pack.experimental && <ExperimentalTag />}
        {pack.kit && <span className="theme-pack-tag">{KIT_TAG[pack.kit] ?? pack.kit}</span>}
      </div>
      {pack.description && <p className="theme-card-description" title={pack.description}>{pack.description}</p>}
      <div className="theme-card-actions">
        {active
          ? <button type="button" className="secondary-button small" disabled={busy} onClick={() => run(() => setActiveThemePack(''))}>Turn off</button>
          : <button type="button" className="primary-button small" disabled={busy} onClick={apply}>{installed ? 'Apply' : 'Install and apply'}</button>}
        {pack.author && <small className="theme-card-author" title={pack.author}>{pack.author}</small>}
        {installed && <button type="button" className="icon-button small theme-card-remove" aria-label={`Remove ${pack.name}`} title="Remove" disabled={busy} onClick={() => run(() => removeThemePack(pack.id))}><Trash2 size={14} aria-hidden="true" /></button>}
      </div>
    </div>
  </article>
}

/** The window's colour mode now, for the cards' previews. */
function useColourMode(): 'dark' | 'light' {
  const read = () => (document.documentElement.dataset.theme === 'light' ? 'light' : 'dark') as 'dark' | 'light'
  const [mode, setMode] = useState(read)
  useEffect(() => {
    const observer = new MutationObserver(() => setMode(read()))
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] })
    return () => observer.disconnect()
  }, [])
  return mode
}

export function ThemePackSettings() {
  const { installed, active } = useThemePacks()
  const mode = useColourMode()
  const [error, setError] = useState<string | null>(null)
  const file = useRef<HTMLInputElement>(null)
  const featured = FEATURED_THEMES.filter((pack) => !installed.some((item) => item.id === pack.id))
  const onFile = async (input: HTMLInputElement) => {
    const chosen = input.files?.[0]; input.value = ''
    if (!chosen) return
    setError(null)
    if (chosen.size > 600 * 1024) { setError('That file is too large to be a theme.'); return }
    try { await installThemePack(await chosen.text()) } catch (failure) { setError(failure instanceof Error ? failure.message : String(failure)) }
  }
  // Owner, 14 December 2026: "I don't like how the theming section look." A gallery: each theme drawn as a little window
  // in its own colours, installed ones first, the rest ready to install and apply in one click.
  return <SettingsGroup title="Themes" action={<>
    <input ref={file} type="file" accept=".json,application/json" hidden onChange={(event) => void onFile(event.currentTarget)} />
    <button type="button" className="ghost-button small" onClick={() => file.current?.click()}><Upload size={13} aria-hidden="true" />Install from file</button>
  </>}>
    <div className="settings-row stacked theme-gallery-wrap">
      <p className="theme-pack-intro">A theme sets colours, corners, fonts and motion on top of Haze or Stone, and can switch on a part built into Retinue. Themes are data: they never run code or load anything from the internet.</p>
      {active && <div className="theme-gallery-current"><span>Applied</span><strong>{installed.find((pack) => pack.id === active)?.name}</strong><button type="button" className="ghost-button small" onClick={() => void setActiveThemePack('').catch((failure: unknown) => setError(failure instanceof Error ? failure.message : String(failure)))}>Back to {document.documentElement.dataset.style === 'stone' ? 'Stone' : 'Haze'}</button></div>}
      <div className="theme-gallery" role="list">
        {[...installed.map((pack) => ({ pack, installed: true })), ...featured.map((pack) => ({ pack, installed: false }))].map(({ pack, installed: isInstalled }) =>
          <div role="listitem" key={pack.id}><ThemeCard pack={pack} installed={isInstalled} active={pack.id === active} mode={mode} onError={setError} /></div>)}
      </div>
      {error && <p className="theme-pack-error" role="alert">{error}</p>}
      <p className="theme-pack-soon">The theme market is coming. Until then, install a <code>.json</code> theme file.</p>
    </div>
  </SettingsGroup>
}

const MOTION_OPTIONS: readonly { value: MotionChoice; label: string }[] = [
  { value: 'reduced', label: 'Reduced' }, { value: 'slow', label: 'Slow' }, { value: 'default', label: 'Default' }, { value: 'fast', label: 'Fast' },
]
export function MotionSettings() {
  const motion = useMotion()
  return <SettingsGroup title="Motion">
    <SettingsRow label="Animations" hint={motion === 'reduced' ? 'Movement stops; spinners still turn slowly.' : "Your system's reduce-motion setting still applies."}>
      <SegmentedControl label="Animations" value={motion} options={MOTION_OPTIONS} onChange={(value) => setMotion(value)} />
    </SettingsRow>
  </SettingsGroup>
}

const THINKING_OPTIONS: readonly { value: ThinkingLoaderMode; label: string }[] = [
  { value: 'follow', label: 'Follows the agent' }, { value: 'random', label: 'Random each prompt' }, { value: 'off', label: 'Off' },
]
/** The ten thinking loaders, only drawn under an installed theme (owner, 11 December 2026). */
export function ThinkingLoaderSettings() {
  const mode = useThinkingLoaders()
  return <SettingsGroup title="Thinking indicator">
    <SettingsRow label="Loader" hint="Under an installed theme, the mark beside a working turn. Follows the agent changes with what it is doing; Random each prompt keeps one mark for the whole turn.">
      <SegmentedControl label="Thinking indicator" value={mode} options={THINKING_OPTIONS} onChange={(value) => setThinkingLoaders(value)} />
    </SettingsRow>
    {mode !== 'off' && <LoaderGallery random={mode === 'random'} />}
  </SettingsGroup>
}

const ACTIVITY_WORDS: Record<TurnActivity, string> = {
  thinking: 'Thinking', waiting: 'Waiting for you', working: 'Working', starting: 'Starting', command: 'Running a command',
  read: 'Reading files', edit: 'Editing', search: 'Searching', web: 'On the web', tool: 'Using a tool',
}
const FOLLOWS = Object.fromEntries(Object.entries(THINKING_LOADER_BY_ACTIVITY).map(([activity, id]) => [id, ACTIVITY_WORDS[activity as TurnActivity]]))

/**
 * Every loader, moving, so each can be seen before it is chosen (owner, 13 December 2026: "add a Loaders section to
 * preview the loader animations … choose which loaders the randomizer cycles through"). On Random each prompt a tile
 * is a switch for whether that loader is in the pool; the last one cannot be taken out.
 */
function LoaderGallery({ random }: { random: boolean }) {
  const pool = useThinkingLoaderPool()
  return <div className="loader-gallery-wrap">
    <p className="settings-row-note">{random ? `Random each prompt picks from the ${pool.length === THINKING_LOADER_IDS.length ? 'ten' : pool.length} you keep lit. Click one to add or remove it.` : 'Each loader stands for what the agent is doing. Choose Random each prompt to pick which ones it uses.'}</p>
    <ul className={`loader-gallery${random ? ' is-pool' : ''}`} aria-label="Loaders">
      {THINKING_LOADER_IDS.map((id) => {
        const kept = pool.includes(id)
        const body = <><span className="loader-gallery-mark"><ThinkingLoader id={id} /></span><span className="loader-gallery-name">{THINKING_LOADER_LABELS[id]}</span><span className="loader-gallery-meta">{FOLLOWS[id] ?? ''}</span></>
        return <li key={id}>{random
          ? <button type="button" className={`loader-gallery-tile${kept ? ' is-kept' : ''}`} aria-pressed={kept} disabled={kept && pool.length === 1} title={kept && pool.length === 1 ? 'The randomizer needs at least one' : undefined} onClick={() => toggleThinkingLoaderInPool(id)}>{body}</button>
          : <div className="loader-gallery-tile is-kept">{body}</div>}</li>
      })}
    </ul>
  </div>
}
