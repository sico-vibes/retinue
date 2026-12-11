// A hire proposal's avatar. It reads the preset catalogue, so it loads only
// when a hire card is on screen rather than with the rest of the conversation.
import { BlobCanvas } from '../blob/BlobCanvas'
import { asPhoto } from '../blob/photos'
import { PRESETS } from '../team/presets'
import { agentColorHex } from './agentColor'

export function PresetHireAvatar({ presetId, color, photo, label }: { presetId: string; color: string; photo: string; label: string }) {
  const preset = PRESETS.find((item) => item.id === presetId)
  return <BlobCanvas color={agentColorHex(color || preset?.color || 'violet')} size={44} look={{ shape: 'circle', photo: asPhoto(photo || preset?.photo) }} label={label || 'Employee'} decorative />
}
