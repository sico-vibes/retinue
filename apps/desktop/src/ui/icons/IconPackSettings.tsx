import { useId } from 'react'
import { Bell, CircleCheck, FolderOpen, Search, Settings, Trash2 } from 'lucide-react'
import { RowSegments, RowSwitch, SettingsFold, SettingsRow } from '../SettingsParts'
import { toast } from '../parts'
import { IconPreviewContext } from './IconRegion'
import { ICON_COLOR_KEY, ICON_COLORS, ICON_PACK_KEY, ICON_PACK_NAV_KEY, ICON_PACKS, type IconColor, type IconPack, type IconPackKey } from './iconPackIds'
import { hydrateIconColor, hydrateIconPack, useIconPreferences } from './iconPackState'
import './iconPackSettings.css'

// Samples span the multicolour tones (search, folder, bell, check, trash, settings), so the Kubai colour choice shows.
const samples = [Search, FolderOpen, Bell, CircleCheck, Trash2, Settings]

const COLOR_HINTS: Record<IconColor, string> = { accent: 'Icons take the accent colour.', multi: 'Each icon takes a colour for what it means: files blue, git orange.', ink: 'Icons stay the colour of the text.' }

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
  const navId = useId()
  const pick = async (key: IconPackKey, value: IconPack | '') => { await save(key, value); hydrateIconPack(key, value) }
  // A card has no line of its own to say that it did not save, so the notice says it.
  const choose = (key: IconPackKey, value: IconPack) => { void pick(key, value).catch(() => toast('Could not save the icon pack. Try again.', { tone: 'danger' })) }
  const name = (id: string) => ICON_PACKS.find((pack) => pack.id === id)?.label ?? ''

  return <SettingsFold settingKey="appearance.iconPack" hint="The set of icons the window draws." value={nav ? `${name(content)}, ${name(nav)}` : name(content)}>
    <div className="settings-row stacked"><PackPicker label="Window icons" value={content} onChange={(id) => choose(ICON_PACK_KEY, id)} /></div>
    <SettingsRow settingKey="appearance.iconPackNav" hint="Use a separate pack for the sidebar, top bar and settings navigation.">
      <RowSwitch checked={!!nav} onSave={(on) => pick(ICON_PACK_NAV_KEY, on ? content : '')} />
    </SettingsRow>
    <div id={navId} className={nav ? 'settings-row stacked' : undefined} hidden={!nav}>
      {nav && <PackPicker label="Navigation icons" value={nav} onChange={(id) => choose(ICON_PACK_NAV_KEY, id)} />}
    </div>
    {(content === 'kubai-color' || nav === 'kubai-color') && <SettingsRow settingKey="appearance.iconColor" hint={COLOR_HINTS[color]}>
      <RowSegments value={color} options={ICON_COLORS.map(({ id, label }) => ({ value: id, label }))} onSave={async (value) => { await save(ICON_COLOR_KEY, value); hydrateIconColor(value) }} />
    </SettingsRow>}
  </SettingsFold>
}
