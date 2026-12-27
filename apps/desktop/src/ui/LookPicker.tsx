import { LookSwatch } from './LookOrb'
import { LookWindow, LOOK_PREVIEW_CAPTIONS } from './LookPreview'
import { LOOKS } from './looks'
import type { ThemeStyle } from './appearance'
import './lookPicker.css'

const ORDER: readonly ThemeStyle[] = ['haze', 'stone']

/**
 * The two looks side by side. `windows` (first run): a small live window each, so the choice is seen rather than named.
 * `cards` (Settings, 14 November 2026): a material swatch each.
 */
export function LookPicker({ value, onChange, disabled = false, label = 'App look', variant = 'windows' }: {
  value: ThemeStyle | null
  onChange: (look: ThemeStyle) => void
  disabled?: boolean
  label?: string
  variant?: 'windows' | 'cards'
}) {
  const windows = variant === 'windows'
  return <div className={windows ? 'look-window-picker' : 'look-card-picker'} role="radiogroup" aria-label={label}>
    {ORDER.map((id) => {
      const look = LOOKS.find((item) => item.id === id)!
      return <button key={id} type="button" className={windows ? 'look-window-choice' : 'look-card-choice'} data-look={id} role="radio" aria-label={look.name} aria-checked={value === id} disabled={disabled} onClick={() => onChange(id)}>
        {windows ? <span className="look-preview"><LookWindow look={id} playing={value === id} /></span> : <span className="look-card-frame"><LookSwatch look={id} /></span>}
        <span className="look-card-name">{look.name}</span>
        {windows && <small>{LOOK_PREVIEW_CAPTIONS[id]}</small>}
      </button>
    })}
  </div>
}
