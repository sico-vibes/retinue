// The chat background: the layer behind a conversation, and its group in Settings › Appearance.
import { useRef, useState, type CSSProperties } from 'react'
import { ImagePlus } from 'lucide-react'
import { useThemeStyle } from '../blob/retinue'
import { CHAT_BACKGROUND_OPACITY_MAX, CHAT_BACKGROUND_OPACITY_MIN, chooseChatBackground, chooseChatBackgroundPreset, removeChatBackground, updateChatBackgroundPrefs, useChatBackgroundPrefs, useChatBackgroundUrl, type ChatBackgroundScope } from './chatBackgroundStore'
import { CHAT_BACKGROUND_EFFECTS, type ChatBackgroundEffect } from './chatBackgroundEffects'
import { SegmentedControl } from './SegmentedControl'
import { RowSegments, RowSwitch, SettingsFold, SettingsRow } from './SettingsParts'
import { Button } from './parts'
import { AccentPicker } from './AccentPicker'
import { DEFAULT_HAZE, HAZE_LIMITS, resetHazeTuning, updateHazeTuning, useHazeTuning } from './hazeTuning'
import { HomeSky } from './sky/HomeSky'
import { WALLPAPER_CATEGORIES, WALLPAPER_PRESETS, wallpaperPreset, type WallpaperCategory } from './wallpaperPresets'
import './chatBackground.css'

function Layer({ url, effect, opacity, empty, preview = false }: { url: string; effect: ChatBackgroundEffect; opacity: number; empty: boolean; preview?: boolean }) {
  const style = { '--chat-bg-image': `url("${url}")`, opacity } as CSSProperties
  return <div className={`chat-bg effect-${effect}${empty ? ' empty' : ''}${preview ? ' preview' : ''}`} style={style} aria-hidden="true">
    {effect === 'haze' && <><span className="chat-bg-soft" /><span className="chat-bg-strong" /></>}
  </div>
}

/** Behind the conversation, in Haze only, once an image is chosen. */
export function ChatBackgroundLayer({ empty }: { empty: boolean }) {
  const haze = useThemeStyle() === 'haze'
  const prefs = useChatBackgroundPrefs()
  const url = useChatBackgroundUrl(haze)
  // With no picture chosen, an empty conversation shows Retinue's own sky, as Zephium's new tab does.
  if (haze && !url && empty) return <HomeSky />
  if (!haze || !url || (prefs.scope === 'empty' && !empty)) return null
  return <Layer url={url} effect={prefs.effect} opacity={empty ? prefs.emptyOpacity : prefs.sessionOpacity} empty={empty} />
}

function Strength({ label, value, onChange }: { label: string; value: number; onChange: (value: number) => void }) {
  const percent = Math.round(value * 100)
  return <span className="chat-bg-strength">
    <input type="range" aria-label={label} min={Math.round(CHAT_BACKGROUND_OPACITY_MIN * 100)} max={Math.round(CHAT_BACKGROUND_OPACITY_MAX * 100)} value={percent} onChange={(event) => onChange(Number(event.target.value) / 100)} />
    <output>{percent}%</output>
  </span>
}

export function ChatBackgroundSettings() {
  const prefs = useChatBackgroundPrefs()
  const url = useChatBackgroundUrl(true)
  const [busy, setBusy] = useState(false)
  const [problem, setProblem] = useState<string | null>(null)
  const input = useRef<HTMLInputElement>(null)
  const [category, setCategory] = useState<WallpaperCategory>(() => wallpaperPreset(prefs.preset)?.category ?? 'anime')
  const pickPreset = async (id: string) => {
    setBusy(true); setProblem(null)
    setProblem(await chooseChatBackgroundPreset(id))
    setBusy(false)
  }
  const pick = async (file: File | undefined) => {
    if (!file) return
    setBusy(true); setProblem(null)
    setProblem(await chooseChatBackground(file))
    setBusy(false)
  }
  const remove = async () => {
    setBusy(true); setProblem(null)
    try { await removeChatBackground() } catch { setProblem('The image could not be removed.') }
    setBusy(false)
  }
  return <SettingsFold settingKey="window.chatBackground" hint="A picture behind the conversation." value={prefs.hasImage ? 'On' : 'None'}>
    <input ref={input} type="file" accept="image/*" hidden tabIndex={-1} aria-hidden="true" onChange={(event) => { const file = event.currentTarget.files?.[0]; event.currentTarget.value = ''; void pick(file) }} />
    <div className="settings-row stacked chat-bg-source">
      {prefs.hasImage
        ? <div className="chat-bg-preview">{url && <Layer url={url} effect={prefs.effect} opacity={prefs.emptyOpacity} empty preview />}<span>Empty chat at {Math.round(prefs.emptyOpacity * 100)}%</span></div>
        : <button type="button" className="chat-bg-choose" disabled={busy} onClick={() => input.current?.click()}><ImagePlus size={18} aria-hidden="true" />Choose an image</button>}
      {prefs.hasImage && <div className="chat-bg-actions">
        <Button size="s" disabled={busy} onClick={() => input.current?.click()}>Change</Button>
        <Button tone="danger" size="s" disabled={busy} onClick={() => void remove()}>Remove</Button>
      </div>}
      {problem && <p className="chat-bg-problem" role="alert">{problem}</p>}
    </div>
    <div className="settings-row stacked chat-bg-presets">
      <div className="chat-bg-presets-head"><span>Pictures</span><SegmentedControl<WallpaperCategory> label="Picture style" value={category} options={WALLPAPER_CATEGORIES.map(({ value, label }) => ({ value, label }))} onChange={setCategory} /></div>
      <div className="chat-bg-preset-grid" role="radiogroup" aria-label="Preset pictures">{WALLPAPER_PRESETS.filter((preset) => preset.category === category).map((preset, index) => {
        const label = (WALLPAPER_CATEGORIES.find((item) => item.value === category)?.label ?? category) + ' picture ' + (index + 1)
        return <button key={preset.id} type="button" role="radio" aria-checked={prefs.preset === preset.id} aria-label={label} title={label} className="chat-bg-preset" disabled={busy} onClick={() => void pickPreset(preset.id)}><img src={preset.url} alt="" loading="lazy" decoding="async" draggable={false} /></button>
      })}</div>
    </div>
    {prefs.hasImage && <>
      <SettingsRow settingKey="window.chatBackground.matchColors" hint={prefs.palette ? 'Haze takes its mist and accent colours from this picture.' : 'Choose the picture again to read its colours.'}>{prefs.palette && <span className="chat-bg-match"><span className="chat-bg-swatches" aria-hidden="true">{[prefs.palette.d1, prefs.palette.d2, prefs.palette.d3, prefs.palette.accent].map((colour, index) => <i key={index} style={{ background: colour }} />)}</span><RowSwitch checked={prefs.matchColors} onSave={(matchColors) => updateChatBackgroundPrefs({ matchColors })} /></span>}</SettingsRow>
      <SettingsRow settingKey="window.chatBackground.effect"><RowSegments label="Background effect" value={prefs.effect} options={CHAT_BACKGROUND_EFFECTS} onSave={(effect) => updateChatBackgroundPrefs({ effect })} /></SettingsRow>
      <SettingsRow settingKey="window.chatBackground.scope"><RowSegments<ChatBackgroundScope> label="Show background on" value={prefs.scope} options={[{ value: 'empty', label: 'Empty only' }, { value: 'all', label: 'All conversations' }]} onSave={(scope) => updateChatBackgroundPrefs({ scope })} /></SettingsRow>
      <SettingsRow settingKey="window.chatBackground.emptyOpacity"><Strength label="Empty chat background visibility" value={prefs.emptyOpacity} onChange={(emptyOpacity) => updateChatBackgroundPrefs({ emptyOpacity })} /></SettingsRow>
      <SettingsRow settingKey="window.chatBackground.sessionOpacity"><Strength label="Conversation background visibility" value={prefs.sessionOpacity} onChange={(sessionOpacity) => updateChatBackgroundPrefs({ sessionOpacity })} /></SettingsRow>
    </>}
  </SettingsFold>
}

function Slider({ label, value, min, max, onChange, format }: { label: string; value: number; min: number; max: number; onChange: (value: number) => void; format: (value: number) => string }) {
  return <span className="chat-bg-strength">
    <input type="range" aria-label={label} min={Math.round(min * 100)} max={Math.round(max * 100)} value={Math.round(value * 100)} onChange={(event) => onChange(Number(event.target.value) / 100)} />
    <output>{format(value)}</output>
  </span>
}

/** Settings › Appearance › Haze: the backdrop's opacity, mist strength, panel shade and colour (owner, 9 November 2026). */
export function HazeTuningSettings() {
  const tuning = useHazeTuning()
  const changed = tuning.opacity !== DEFAULT_HAZE.opacity || tuning.strength !== DEFAULT_HAZE.strength || tuning.shade !== DEFAULT_HAZE.shade || tuning.tint !== DEFAULT_HAZE.tint
  const percent = (value: number) => `${Math.round(value * 100)}%`
  return <SettingsFold settingKey="window.haze" hint="How see-through, strong and dark the mist is." value={changed ? 'Changed' : 'Default'}>
    <SettingsRow settingKey="window.haze.opacity" hint="Lower lets more of your desktop show through."><Slider label="Haze background opacity" value={tuning.opacity} min={HAZE_LIMITS.opacity[0]} max={HAZE_LIMITS.opacity[1]} format={percent} onChange={(opacity) => updateHazeTuning({ opacity })} /></SettingsRow>
    <SettingsRow settingKey="window.haze.strength" hint="How strong the coloured mist is. 0% is a plain background."><Slider label="Haze strength" value={tuning.strength} min={HAZE_LIMITS.strength[0]} max={HAZE_LIMITS.strength[1]} format={percent} onChange={(strength) => updateHazeTuning({ strength })} /></SettingsRow>
    <SettingsRow settingKey="window.haze.shade" hint="Calms the haze with the base colour."><Slider label="Haze shade" value={tuning.shade} min={HAZE_LIMITS.shade[0]} max={HAZE_LIMITS.shade[1]} format={percent} onChange={(shade) => updateHazeTuning({ shade })} /></SettingsRow>
    <SettingsRow settingKey="window.haze.tint" hint="Neutral follows your accent colour."><AccentPicker value={tuning.tint} onChange={(tint) => updateHazeTuning({ tint })} /></SettingsRow>
    <SettingsRow label="Back to the default haze"><Button size="s" disabled={!changed} onClick={resetHazeTuning}>Reset</Button></SettingsRow>
  </SettingsFold>
}
