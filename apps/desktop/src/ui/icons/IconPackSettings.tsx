import { useId, useState } from 'react'
import { Bell, CircleCheck, FolderOpen, Search, Settings, Trash2 } from 'lucide-react'
import { SettingsGroup, SettingsRow } from '../SettingsParts'
import { IconPreviewContext } from './IconRegion'
import { ICON_COLOR_KEY, ICON_COLORS, ICON_PACK_KEY, ICON_PACK_NAV_KEY, ICON_PACKS, type IconColor, type IconPack, type IconPackKey } from './iconPackIds'
import { hydrateIconColor, hydrateIconPack, useIconPreferences } from './iconPackState'
import { SegmentedControl } from '../SegmentedControl'
import './iconPackSettings.css'

// Samples span the multicolour tones (search, folder, bell, check, trash, settings), so the Kubai colour choice shows.
const samples = [Search, FolderOpen, Bell, CircleCheck, Trash2, Settings]

function PackPicker({ label, value, onChange }: { label: string; value: IconPack; onChange: (id: IconPack) => void }) {
  const group = useId()
  return <fieldset className="icon-pack-picker">
    <legend>{label}</legend>
    <div className="icon-pack-grid">
      {ICON_PACKS.map(({ id, label, detail }) => <label className="icon-pack-choice" key={id} data-pack-choice={id}>
        <input type="radio" name={group} value={id} checked={value === id} onChange={() => onChange(id)} aria-label={label} aria-describedby={`${group}-${id}`} />
        <span className="icon-pack-samples" aria-hidden="true">
          <IconPreviewContext.Provider value={id}>
            {samples.map((Sample, index) => <Sample key={index} size={16} aria-hidden="true" />)}
          </IconPreviewContext.Provider>
        </span>
        <strong>{label}</strong>
        <small id={`${group}-${id}`}>{detail}</small>
      </label>)}
    </div>
  </fieldset>
}

export function IconPackSettings({ save }: { save: (key: IconPackKey | typeof ICON_COLOR_KEY, value: IconPack | IconColor | '') => Promise<void> }) {
  const { content, nav, color } = useIconPreferences()
  const [saving, setSaving] = useState(false)
  const [failed, setFailed] = useState(false)
  const navId = useId()

  const pick = async (key: IconPackKey, value: IconPack | '') => {
    if (saving) return
    setSaving(true)
    setFailed(false)
    try {
      await save(key, value)
      hydrateIconPack(key, value)
    } catch {
      setFailed(true)
    } finally {
      setSaving(false)
    }
  }

  return <SettingsGroup title="Icons">
    <div className="settings-row stacked" aria-busy={saving}><PackPicker label="Window icons" value={content} onChange={(id) => void pick(ICON_PACK_KEY, id)} /></div>
    <SettingsRow label="Mix packs" hint="Choose a separate pack for the sidebar, top bar and settings navigation.">
      <button type="button" className={`toggle${nav ? ' on' : ''}`} role="switch" aria-label="Mix packs" aria-checked={!!nav}
        aria-controls={navId} onClick={() => void pick(ICON_PACK_NAV_KEY, nav ? '' : content)}><i /></button>
    </SettingsRow>
    <div id={navId} className={nav ? 'settings-row stacked' : undefined} aria-busy={saving} hidden={!nav}>
      {nav && <PackPicker label="Navigation icons" value={nav} onChange={(id) => void pick(ICON_PACK_NAV_KEY, id)} />}
    </div>
    {(content === 'kubai-color' || nav === 'kubai-color') && <SettingsRow label="Kubai colour" hint="Accent inks every icon in the accent colour; Multicolour gives each icon its own colour by what it means (files blue, danger red, git orange); Text colour keeps them plain.">
      <SegmentedControl label="Kubai colour" value={color} options={ICON_COLORS.map(({ id, label }) => ({ value: id, label }))} onChange={(value) => {
        if (saving) return
        setSaving(true); setFailed(false)
        void save(ICON_COLOR_KEY, value).then(() => hydrateIconColor(value)).catch(() => setFailed(true)).finally(() => setSaving(false))
      }} />
    </SettingsRow>}
    {failed && <div className="settings-row icon-pack-error" role="alert">Could not save the icon pack. Try again.</div>}
  </SettingsGroup>
}
