// The owner's own profile picture (owner, 29 November 2026). It lives on this device only, in the window's storage:
// never sent to the daemon, a provider, a backup or a linked device. It is resized to a small square before it is kept.
import { useSyncExternalStore } from 'react'

const KEY = 'retinue.profile.photo'
const SIZE = 256
/** Larger files are refused before they are read. */
export const PROFILE_PHOTO_MAX_BYTES = 8 * 1024 * 1024
const listeners = new Set<() => void>()

export function readProfilePhoto(): string | null {
  try { const value = localStorage.getItem(KEY); return value && value.startsWith('data:image/') ? value : null } catch { return null }
}

function notify() { for (const listener of listeners) listener() }

export function clearProfilePhoto() {
  try { localStorage.removeItem(KEY) } catch { /* nothing kept */ }
  notify()
}

/** Reads an image file, crops it to a centred square, scales it to 256 px and keeps it on this device. */
export async function saveProfilePhoto(file: File): Promise<void> {
  if (!/^image\/(png|jpeg|webp|gif)$/.test(file.type)) throw new Error('Choose a PNG, JPEG, WebP or GIF image.')
  if (file.size > PROFILE_PHOTO_MAX_BYTES) throw new Error('That image is over 8 MB. Choose a smaller one.')
  const url = URL.createObjectURL(file)
  try {
    const image = await new Promise<HTMLImageElement>((resolve, reject) => {
      const element = new Image()
      element.onload = () => resolve(element)
      element.onerror = () => reject(new Error('That image could not be read.'))
      element.src = url
    })
    const side = Math.min(image.naturalWidth, image.naturalHeight)
    if (!side) throw new Error('That image could not be read.')
    const canvas = document.createElement('canvas')
    canvas.width = SIZE
    canvas.height = SIZE
    const context = canvas.getContext('2d')
    if (!context) throw new Error('That image could not be read.')
    context.imageSmoothingQuality = 'high'
    context.drawImage(image, (image.naturalWidth - side) / 2, (image.naturalHeight - side) / 2, side, side, 0, 0, SIZE, SIZE)
    const data = canvas.toDataURL('image/webp', 0.9)
    try { localStorage.setItem(KEY, data.startsWith('data:image/webp') ? data : canvas.toDataURL('image/png')) } catch { throw new Error('There is no room to keep the picture on this device.') }
    notify()
  } finally {
    URL.revokeObjectURL(url)
  }
}

export function useProfilePhoto(): string | null {
  return useSyncExternalStore((listener) => { listeners.add(listener); return () => { listeners.delete(listener) } }, readProfilePhoto, () => null)
}
