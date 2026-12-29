// Settings › General › Your profile (owner, 29 November 2026): your name and your own picture. Both stay on this device;
// the name also tells your employees what to call you.
import { useRef, useState } from 'react'
import { ImagePlus, Trash2 } from 'lucide-react'
import { SettingsGroup, SettingsRow } from './SettingsParts'
import { toast } from './parts'
import { profileInitials, readProfileName, saveProfileName } from './ProfileMenu'
import { clearProfilePhoto, saveProfilePhoto, useProfilePhoto } from './profilePhoto'
import './profileSettings.css'

export function ProfileSettings() {
  const photo = useProfilePhoto()
  const [name, setName] = useState(readProfileName)
  const [saved, setSaved] = useState(readProfileName)
  const [problem, setProblem] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const input = useRef<HTMLInputElement>(null)
  const pick = async (file: File | undefined) => {
    if (!file) return
    setProblem(null)
    setBusy(true)
    try { await saveProfilePhoto(file) } catch (reason) { setProblem(reason instanceof Error ? reason.message : 'That image could not be used.') } finally { setBusy(false); if (input.current) input.current.value = '' }
  }
  const initials = profileInitials(name)
  return <SettingsGroup title="Your profile">
    <SettingsRow settingKey="profile.picture" hint="Shown on your profile button. It is kept on this device only." detail={problem && <span className="settings-row-problem" role="alert">{problem}</span>}>
      <span className="profile-photo-field">
        <span className="profile-photo-preview" aria-hidden="true">{photo ? <img src={photo} alt="" /> : <span>{initials || '?'}</span>}</span>
        <input ref={input} type="file" accept="image/png,image/jpeg,image/webp,image/gif" hidden aria-label="Choose a profile picture" onChange={(event) => void pick(event.target.files?.[0])} />
        <button type="button" className="secondary-button small" disabled={busy} onClick={() => input.current?.click()}><ImagePlus size={14} aria-hidden="true" />{photo ? 'Change' : 'Upload'}</button>
        {photo && <button type="button" className="icon-button" aria-label="Remove your picture" title="Remove" disabled={busy} onClick={clearProfilePhoto}><Trash2 size={14} aria-hidden="true" /></button>}
      </span>
    </SettingsRow>
    <SettingsRow settingKey="profile.name" hint="Your employees address you by it.">
      <form className="profile-name-field" onSubmit={(event) => { event.preventDefault(); saveProfileName(name.trim()); setSaved(name.trim()); toast('Name saved') }}>
        <input className="text-input" value={name} maxLength={60} placeholder="Your name" aria-label="Your name" onChange={(event) => setName(event.target.value)} />
        <button type="submit" className="secondary-button small" disabled={name.trim() === saved}>Save</button>
      </form>
    </SettingsRow>
  </SettingsGroup>
}
