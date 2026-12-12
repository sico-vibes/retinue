// Settings > Appearance > Themes (owner, 10 December 2026): install a theme from a file or from the featured list,
// apply it, take it off, remove it. The theme market will list more here; today the featured list is one theme.
import { useRef, useState } from 'react'
import { Check, FlaskConical, Trash2, Upload } from 'lucide-react'
import { rpc } from '../tauri'
import { setThemeStyle } from '../blob/retinue'
import { SettingsGroup, SettingsRow } from './SettingsParts'
import { SegmentedControl } from './SegmentedControl'
import { FEATURED_THEMES, installThemePack, removeThemePack, setActiveThemePack, useThemePacks, type ThemePack } from './themePacks'
import { setCorners } from './corners'
import { setMotion, useMotion } from './motionPrefs'
import { setThinkingLoaders, useThinkingLoaders, type ThinkingLoaderMode } from './thinkingPrefs'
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

function ThemeCard({ pack, installed, active, onError }: { pack: ThemePack; installed: boolean; active: boolean; onError: (message: string | null) => void }) {
  const [busy, setBusy] = useState(false)
  const run = (work: () => Promise<unknown>) => { setBusy(true); onError(null); void work().catch((error: unknown) => onError(error instanceof Error ? error.message : String(error))).finally(() => setBusy(false)) }
  return <div className={`theme-pack-card${active ? ' is-active' : ''}`} data-theme-pack={pack.id}>
    <div className="theme-pack-swatch" aria-hidden="true"><span /><span /><span /></div>
    <div className="theme-pack-copy">
      <strong>{pack.name}{pack.experimental && <span className="theme-pack-tag"><FlaskConical size={11} aria-hidden="true" />Experiment</span>}</strong>
      {pack.description && <small>{pack.description}</small>}
      {pack.author && <small className="theme-pack-author">{pack.author}</small>}
    </div>
    <div className="theme-pack-actions">
      {!installed && <button type="button" className="secondary-button small" disabled={busy} onClick={() => run(() => installThemePack(pack))}>Install</button>}
      {installed && !active && <button type="button" className="primary-button small" disabled={busy} onClick={() => run(() => applyThemeWithDefaults(pack))}>Apply</button>}
      {active && <button type="button" className="secondary-button small" disabled={busy} onClick={() => run(() => setActiveThemePack(''))}><Check size={13} aria-hidden="true" />Applied · Turn off</button>}
      {installed && <button type="button" className="icon-button" aria-label={`Remove ${pack.name}`} title="Remove" disabled={busy} onClick={() => run(() => removeThemePack(pack.id))}><Trash2 size={14} aria-hidden="true" /></button>}
    </div>
  </div>
}

export function ThemePackSettings() {
  const { installed, active } = useThemePacks()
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
  return <SettingsGroup title="Themes" action={<>
    <input ref={file} type="file" accept=".json,application/json" hidden onChange={(event) => void onFile(event.currentTarget)} />
    <button type="button" className="ghost-button small" onClick={() => file.current?.click()}><Upload size={13} aria-hidden="true" />Install from file</button>
  </>}>
    <div className="settings-row stacked theme-pack-list">
      <p className="theme-pack-intro">A theme changes colours, corners, fonts and motion, and can switch on a component kit built into Retinue. Themes are data: they never run code or load anything from the internet.</p>
      {installed.map((pack) => <ThemeCard key={pack.id} pack={pack} installed active={pack.id === active} onError={setError} />)}
      {featured.map((pack) => <ThemeCard key={pack.id} pack={pack} installed={false} active={false} onError={setError} />)}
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
  </SettingsGroup>
}
