// Settings > Appearance > Themes (owner, 10 December 2026): install a theme from a file or from the featured list,
// apply it, take it off, remove it. The theme market will list more here; today the featured list is one theme.
import { useEffect, useRef, useState, type CSSProperties } from 'react'
import { Check, Trash2, Upload } from 'lucide-react'
import { RowSegments, SettingsGroup, SettingsRow } from './SettingsParts'
import { Button, toast } from './parts'
import { cssFontFamily, resolveFont } from './fonts'
import { isBuiltInTheme, putThemeOn, turnThemeOff } from './beforeTheme'
import { FEATURED_THEMES, installThemePack, removeThemePack, useThemePacks, type MotionChoice, type ThemePack } from './themePacks'
import { setMotion, useMotion } from './motionPrefs'
import { setThinkingLoaders, toggleThinkingLoaderInPool, useThinkingLoaderPool, useThinkingLoaders, type ThinkingLoaderMode } from './thinkingPrefs'
import { ThinkingLoader } from './kits/amicro/thinking-loaders/ThinkingLoaders'
import { THINKING_LOADER_IDS, THINKING_LOADER_LABELS } from './kits/amicro/thinking-loaders/ids'
import { THINKING_LOADER_BY_ACTIVITY, type TurnActivity } from './turnIndicators'
import './thinkingLoaderSettings.css'

/** The colours a card draws its little window in, for the mode the window is in now. A value that names a kit's own
 * variable (the Library theme) can't be read outside the kit, so the card falls back to a neutral page for it. */
function previewColours(pack: ThemePack | null, mode: 'dark' | 'light'): CSSProperties {
  const tokens = { ...pack?.tokens.both, ...pack?.tokens[mode] } as Record<string, string | undefined>
  const pick = (key: string, fallback: string) => { const value = tokens[key]; return value && !value.includes('var(') ? value : fallback }
  const dark = mode === 'dark'
  return {
    '--tc-app': pick('surface-app', dark ? '#0e0e0e' : '#f5f5f5'),
    '--tc-sidebar': pick('surface-sidebar', dark ? '#151515' : '#eeeeee'),
    '--tc-raised': pick('surface-raised', dark ? '#1d1d1d' : '#ffffff'),
    '--tc-bubble': pick('surface-selected', dark ? '#2c2c2c' : '#e2e2e2'),
    '--tc-line': pick('line', dark ? '#ffffff14' : '#00000014'),
    '--tc-text': pick('text-1', dark ? '#f4f4f4' : '#191919'),
    '--tc-text-2': pick('text-3', dark ? '#959595' : '#595959'),
    '--tc-accent': pick('accent', dark ? '#f4f4f4' : '#191919'),
    '--tc-corner': `${Math.min(pack?.defaults?.corners ?? 10, 14) / 2}px`,
  } as CSSProperties
}

const KIT_TAG: Record<string, string> = { uilibrary: 'Components', workspace: 'Changes the layout', onyx: 'Employee card', portrait: 'Employee portrait' }

const problem = (failure: unknown) => failure instanceof Error ? failure.message : String(failure)

/** The little window. A theme that opens the details with the employee shows that panel, since it is what the theme changes. */
function MiniWindow({ kit }: { kit?: string }) {
  const employee = kit === 'onyx' || kit === 'portrait'
  return <span className={`tc-window${employee ? ' has-details' : ''}`} aria-hidden="true">
    {kit === 'workspace'
      ? <span className="tc-sidebar is-places"><i /><i /><i /><i /><b /><i className="tc-face" /><i className="tc-face" /></span>
      : <span className="tc-sidebar"><i className="tc-face" /><i className="tc-face" /><i className="tc-face" /></span>}
    <span className="tc-main"><i className="tc-bubble" /><i className="tc-line" /><i className="tc-line is-short" /><i className="tc-composer"><i className="tc-send" /></i></span>
    {employee && <span className={`tc-details is-${kit}`}><b /><i className="tc-line" /><i className="tc-line is-short" /></span>}
  </span>
}

/** The theme's own interface font, once its file is in; the window's font until then. */
function useThemeFont(pack: ThemePack | null): string | undefined {
  const value = pack?.defaults?.font ?? ''
  const [family, setFamily] = useState<string>()
  useEffect(() => {
    const font = resolveFont(value)
    if (!font) { setFamily(undefined); return }
    let gone = false
    void Promise.resolve(font.load?.()).then(() => { if (!gone) setFamily(`${cssFontFamily(font.family)}, var(--font-ui)`) }, () => undefined)
    return () => { gone = true }
  }, [value])
  return family
}

/** The whole card is the button: press it to put the theme on, press the one that is on to do nothing. No pack is the owner's own look. */
function ThemeCard({ pack, active, mode, busy, onApply, onRemove }: { pack: ThemePack | null; active: boolean; mode: 'dark' | 'light'; busy: boolean; onApply: () => void; onRemove?: () => void }) {
  const fontFamily = useThemeFont(pack), name = pack?.name ?? 'Your own look'
  const facts = pack ? [pack.kit && (KIT_TAG[pack.kit] ?? pack.kit), pack.experimental && 'Experiment'].filter(Boolean).join(' · ') || pack.author : 'No theme'
  return <article className={`theme-card${active ? ' is-active' : ''}`} data-theme-pack={pack?.id ?? ''}>
    <button type="button" className="theme-card-press" aria-pressed={active} aria-label={pack ? active ? `${name} is applied` : `Apply ${name}` : active ? 'Your own look is on' : 'Go back to your own look'} aria-busy={busy || undefined} title={pack?.description} onClick={() => { if (!active && !busy) onApply() }}>
      <span className="theme-card-preview" style={previewColours(pack, mode)}>
        <MiniWindow kit={pack?.kit} />
        {active && <span className="theme-card-check" aria-hidden="true"><Check size={12} /></span>}
      </span>
      <span className="theme-card-body"><strong style={fontFamily ? { fontFamily } : undefined}>{name}</strong>{facts && <small>{facts}</small>}</span>
    </button>
    {pack && onRemove && <button type="button" className="icon-button small theme-card-remove" aria-label={`Remove ${name}`} title="Remove" disabled={busy} onClick={onRemove}><Trash2 size={14} aria-hidden="true" /></button>}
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
  const { installed, active, skipped } = useThemePacks()
  const mode = useColourMode()
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState<string | null>(null)
  const file = useRef<HTMLInputElement>(null)
  // The built-in ones in their own order, then the owner's, so a card never moves when it is applied.
  const packs = [...FEATURED_THEMES.map((pack) => installed.find((item) => item.id === pack.id) ?? pack), ...installed.filter((pack) => !isBuiltInTheme(pack.id))]
  const current = packs.find((pack) => pack.id === active)
  const run = (id: string, work: () => Promise<unknown>) => { setBusy(id); setError(null); void work().catch((failure: unknown) => setError(problem(failure))).finally(() => setBusy(null)) }
  const off = () => run('', async () => { await turnThemeOff(); toast(`${current?.name ?? 'Theme'} turned off. Your own look is back.`) })
  const apply = (pack: ThemePack) => run(pack.id, async () => {
    const before = current
    await putThemeOn(pack, installed)
    toast(`${pack.name} applied`, { action: { label: 'Undo', run: () => run(pack.id, () => before ? putThemeOn(before, [...installed, pack]) : turnThemeOff()) } })
  })
  const remove = (pack: ThemePack) => run(pack.id, async () => { if (pack.id === active) await turnThemeOff(); await removeThemePack(pack.id); toast(`${pack.name} removed`) })
  const onFile = async (input: HTMLInputElement) => {
    const chosen = input.files?.[0]; input.value = ''
    if (!chosen) return
    setError(null)
    if (chosen.size > 600 * 1024) { setError('That file is too large to be a theme.'); return }
    try { const pack = await installThemePack(await chosen.text()); toast(`${pack.name} installed`, { action: { label: 'Apply', run: () => apply(pack) } }) } catch (failure) { setError(problem(failure)) }
  }
  return <SettingsGroup title="Themes" action={<>
    <input ref={file} type="file" accept=".json,application/json" hidden onChange={(event) => void onFile(event.currentTarget)} />
    <Button tone="quiet" size="s" icon={<Upload size={14} aria-hidden="true" />} onClick={() => file.current?.click()}>Install from file</Button>
  </>}>
    <SettingsRow settingKey="appearance.themePack" label={current ? current.name : 'No theme'} hint={current && skipped ? 'Left off for now, because Shift was held while Retinue opened. It is back at the next start.' : current ? 'Turning it off gives back the look, corners, icons and fonts you had.' : 'A theme sets colours, corners, fonts and motion on top of your look.'}>
      {current && <Button size="s" busy={busy === ''} onClick={off}>Turn off</Button>}
    </SettingsRow>
    <div className="theme-gallery" role="list" aria-label="Themes">
      <div role="listitem"><ThemeCard pack={null} active={!current || !!skipped} mode={mode} busy={busy === ''} onApply={off} /></div>
      {packs.map((pack) => <div role="listitem" key={pack.id}><ThemeCard pack={pack} active={pack.id === active && !skipped} mode={mode} busy={busy === pack.id} onApply={() => apply(pack)} onRemove={isBuiltInTheme(pack.id) ? undefined : () => remove(pack)} /></div>)}
    </div>
    {error && <p className="settings-row-problem" role="alert">{error}</p>}
  </SettingsGroup>
}

const MOTION_OPTIONS: readonly { value: MotionChoice; label: string }[] = [
  { value: 'reduced', label: 'Reduced' }, { value: 'slow', label: 'Slow' }, { value: 'default', label: 'Default' }, { value: 'fast', label: 'Fast' },
]
export function MotionRow() {
  const motion = useMotion()
  return <SettingsRow settingKey="appearance.motion" hint={motion === 'reduced' ? 'Movement stops; spinners still turn slowly.' : "Your system's reduce-motion setting still applies."}>
    <RowSegments value={motion} options={MOTION_OPTIONS} onSave={(value) => setMotion(value)} />
  </SettingsRow>
}

const THINKING_OPTIONS: readonly { value: ThinkingLoaderMode; label: string }[] = [
  { value: 'follow', label: 'Follows the agent' }, { value: 'random', label: 'Random' }, { value: 'off', label: 'Off' },
]
const THINKING_HINTS: Record<ThinkingLoaderMode, string> = {
  follow: 'The mark beside a working turn changes with what the agent is doing.', random: 'Each prompt keeps one mark, picked from the ones you keep lit below.', off: 'A working turn shows the plain status mark.',
}
/** The thinking loaders, beside a working turn in every look (owner, 14 December 2026). The gallery is there to pick from, so it shows only where there is something to pick. */
export function ThinkingLoaderRows() {
  const mode = useThinkingLoaders()
  return <>
    <SettingsRow settingKey="appearance.thinkingLoaders" hint={THINKING_HINTS[mode]}>
      <RowSegments value={mode} options={THINKING_OPTIONS} onSave={(value) => setThinkingLoaders(value)} />
    </SettingsRow>
    {mode === 'random' && <LoaderGallery />}
  </>
}

const ACTIVITY_WORDS: Record<TurnActivity, string> = {
  thinking: 'Thinking', waiting: 'Waiting for you', working: 'Working', starting: 'Starting', command: 'Running a command',
  read: 'Reading files', edit: 'Editing', search: 'Searching', web: 'On the web', tool: 'Using a tool',
}
const FOLLOWS = Object.fromEntries(Object.entries(THINKING_LOADER_BY_ACTIVITY).map(([activity, id]) => [id, ACTIVITY_WORDS[activity as TurnActivity]]))

/** Every loader, moving, so each can be seen before it is kept (owner, 13 December 2026). The last one cannot be taken out. */
function LoaderGallery() {
  const pool = useThinkingLoaderPool()
  return <div className="loader-gallery-wrap" data-setting="appearance.thinkingLoaderPool">
    <ul className="loader-gallery is-pool" aria-label="Loaders the random choice uses">
      {THINKING_LOADER_IDS.map((id) => {
        const kept = pool.includes(id), last = kept && pool.length === 1
        return <li key={id}><button type="button" className={`loader-gallery-tile${kept ? ' is-kept' : ''}`} aria-pressed={kept} disabled={last} title={last ? 'Random needs at least one' : undefined} onClick={() => toggleThinkingLoaderInPool(id)}>
          <span className="loader-gallery-mark"><ThinkingLoader id={id} /></span><span className="loader-gallery-name">{THINKING_LOADER_LABELS[id]}</span><span className="loader-gallery-meta">{FOLLOWS[id] ?? ''}</span>
        </button></li>
      })}
    </ul>
  </div>
}
