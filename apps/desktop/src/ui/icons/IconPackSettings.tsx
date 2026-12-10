import { useId, useState } from 'react'
import { Bell, FolderOpen, Heart, Lock, Search, Settings } from 'lucide-react'
import { SettingsGroup, SettingsRow } from '../SettingsParts'
import { IconPreviewContext } from './IconRegion'
import { ICON_PACK_KEY, ICON_PACK_NAV_KEY, ICON_PACKS, type IconPack, type IconPackKey } from './iconPackIds'
import { hydrateIconPack, useIconPreferences } from './iconPackState'
import './iconPackSettings.css'

const samples = [Search, FolderOpen, Bell, Heart, Lock, Settings]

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

export function IconPackSettings({ save }: { save: (key: IconPackKey, value: IconPack | '') => Promise<void> }) {
  const { content, nav } = useIconPreferences()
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
    {failed && <div className="settings-row icon-pack-error" role="alert">Could not save the icon pack. Try again.</div>}
  </SettingsGroup>
}
