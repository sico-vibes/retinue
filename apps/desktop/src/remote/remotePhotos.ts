// The phone build's stand-in for `blob/photos` (1 December 2026).
//
// `blob/photos.ts` eagerly bundles all 80 preset profile pictures (674 kB) into
// whichever build imports it. In the desktop app that is fine; in the remote PWA
// it was 45% of the precache, and the phone bundle's own size gate says the
// shell should stay "comfortably under 1 MB". So the remote build aliases the
// module to this file: the preset pictures are not shipped there, and an
// employee without an uploaded picture shows the blank silhouette.
//
// Uploaded pictures still work: they are `data:image/webp` URLs carried in the
// look, not files, so nothing needs to be shipped for them. The picture picker
// is a desktop screen; on the phone this list is simply empty.

export interface ProfilePhoto {
  readonly id: `photo-${string}`
  readonly url: string
}

/** No preset pictures in the phone bundle. */
export const PROFILE_PHOTOS: readonly ProfilePhoto[] = []

/** An uploaded picture is kept small: 256px square, under this many characters. */
export const MAX_UPLOAD_LENGTH = 160_000
const UPLOAD = /^data:image\/(webp|png|jpeg);base64,[A-Za-z0-9+/=]+$/

export type PhotoValue = ProfilePhoto['id'] | `data:image/${string}`

export function isUploadedPhoto(value: unknown): value is `data:image/${string}` {
  return typeof value === 'string' && value.length <= MAX_UPLOAD_LENGTH && UPLOAD.test(value)
}

export function isProfilePhoto(value: unknown): value is PhotoValue {
  return isUploadedPhoto(value)
}

/** The value as a photo a look can wear, or undefined when it is not one. */
export function asPhoto(value: unknown): PhotoValue | undefined {
  return isProfilePhoto(value) ? value : undefined
}

/** The picture a look wears: an uploaded one, or null for the blank silhouette. */
export function profilePhotoUrl(look: { photo?: unknown } | null | undefined): string | null {
  return isUploadedPhoto(look?.photo) ? look.photo : null
}

/** Read an uploaded image, crop its centre to a square and shrink it to 256px WebP. */
export async function photoFromFile(file: File): Promise<`data:image/${string}`> {
  if (!file.type.startsWith('image/')) throw new Error('Choose a picture: PNG, JPEG, WebP or GIF.')
  if (file.size > 20 * 1024 * 1024) throw new Error('That picture is over 20 MB. Choose a smaller one.')
  const bitmap = await createImageBitmap(file)
  const side = Math.min(bitmap.width, bitmap.height)
  const canvas = document.createElement('canvas')
  canvas.width = 256
  canvas.height = 256
  const context = canvas.getContext('2d')
  if (!context) throw new Error('That picture could not be read.')
  context.imageSmoothingQuality = 'high'
  context.drawImage(bitmap, (bitmap.width - side) / 2, (bitmap.height - side) / 2, side, side, 0, 0, 256, 256)
  bitmap.close()
  for (const quality of [0.86, 0.72, 0.6]) {
    const url = canvas.toDataURL('image/webp', quality)
    if (isUploadedPhoto(url)) return url
  }
  throw new Error('That picture could not be made small enough.')
}
