// The Portrait theme lights the window in the open employee's colour (25 December 2026): the ground behind them in their
// photo, or their chosen colour while they wear none (an employee with a photo has no colour choice, so the stored one
// would be a stranger to the picture). Either can be anything, near-black and white included, so it is never used as it
// is: the hue is kept and the lightness is fixed. That is what makes the contrast the same for every employee
// (portraitTheme.test.ts checks it).
import { useEffect, useState } from 'react'
import { profilePhotoUrl } from '../blob/photos'
import type { Agent } from '../types'
import { agentColorHex } from './agentColor'
import { photoGround } from './picturePalette'

type Triple = [number, number, number]
const linear = (part: number) => part <= .04045 ? part / 12.92 : ((part + .055) / 1.055) ** 2.4
const encoded = (part: number) => part <= .0031308 ? part * 12.92 : 1.055 * part ** (1 / 2.4) - .055

/** OKLab, the space CSS mixes in: equal steps of lightness look equal. */
export function toOklab(hex: string): Triple {
  const [r, g, b] = [1, 3, 5].map((at) => linear(parseInt(hex.slice(at, at + 2), 16) / 255)) as Triple
  const l = Math.cbrt(.4122214708 * r + .5363325363 * g + .0514459929 * b)
  const m = Math.cbrt(.2119034982 * r + .6806995451 * g + .1073969566 * b)
  const s = Math.cbrt(.0883024619 * r + .2817188376 * g + .6299787005 * b)
  return [.2104542553 * l + .793617785 * m - .0040720468 * s, 1.9779984951 * l - 2.428592205 * m + .4505937099 * s, .0259040371 * l + .7827717662 * m - .808675766 * s]
}

function toRgb([lightness, a, b]: Triple): Triple {
  const l = (lightness + .3963377774 * a + .2158037573 * b) ** 3
  const m = (lightness - .1055613458 * a - .0638541728 * b) ** 3
  const s = (lightness - .0894841775 * a - 1.291485548 * b) ** 3
  return [4.0767416621 * l - 3.3077115913 * m + .2309699292 * s, -1.2684380046 * l + 2.6097574011 * m - .3413193965 * s, -.0041960863 * l - .7034186147 * m + 1.707614701 * s]
}

export function fromOklab(lab: Triple): string {
  return `#${toRgb(lab).map((part) => Math.round(Math.min(1, Math.max(0, encoded(Math.max(0, part)))) * 255).toString(16).padStart(2, '0')).join('')}`
}

/** The same hue at another lightness, as strong as a screen can show it up to `strongest`. A dark colour made lighter is
 *  made stronger with it, or it would turn to grey. */
export function atLightness(hex: string, lightness: number, strongest: number): string {
  const [own, a, b] = toOklab(hex)
  const chroma = Math.hypot(a, b)
  const lifted = Math.min(2, Math.max(1, lightness / Math.max(own, .01)))
  let keep = chroma * lifted > strongest ? strongest / chroma : lifted
  // Out of the screen's range a channel would be cut and the hue would turn, so the colour is made quieter instead.
  while (keep > .02 && toRgb([lightness, a * keep, b * keep]).some((part) => part < -.0005 || part > 1.0005)) keep -= .02
  return fromOklab([lightness, a * keep, b * keep])
}

const known = new Map<string, Record<'--who' | '--who-bright' | '--who-deep', string>>()

/** What the theme paints with: the light itself, a bright one for a dark window and a deep one for a light window. */
export function employeeLight(color: string) {
  const hex = agentColorHex(color)
  let light = known.get(hex)
  if (!light) {
    const own = toOklab(hex)[0]
    light = { '--who': atLightness(hex, Math.min(.76, Math.max(.64, own)), .15), '--who-bright': atLightness(hex, .83, .085), '--who-deep': atLightness(hex, .51, .14) }
    known.set(hex, light)
  }
  return light
}

const grounds = new Map<string, string | null>()
/** The colour behind the person in this photo; null when the picture cannot be read. Each is read once. */
async function groundOf(url: string): Promise<string | null> {
  const held = grounds.get(url)
  if (held !== undefined) return held
  let ground: string | null = null
  try {
    const image = new Image()
    image.src = url
    await image.decode()
    const canvas = document.createElement('canvas')
    canvas.width = 48; canvas.height = 48
    const context = canvas.getContext('2d', { willReadFrequently: true })
    if (context) { context.drawImage(image, 0, 0, 48, 48); ground = photoGround(context.getImageData(0, 0, 48, 48)) }
  } catch { /* The employee's own colour stands in. */ }
  // An uploaded photo is its own long address, so the oldest are let go.
  if (grounds.size >= 200) grounds.delete(grounds.keys().next().value!)
  grounds.set(url, ground)
  return ground
}

/** The light for this employee, or nothing while the theme does not ask for it. */
export function useEmployeeLight(agent: Agent | null | undefined, wanted: boolean): ReturnType<typeof employeeLight> | null {
  const url = wanted && agent ? profilePhotoUrl(agent.look) : null
  const [read, setRead] = useState<{ url: string; ground: string | null } | null>(null)
  useEffect(() => {
    if (!url || grounds.has(url)) return
    let live = true
    void groundOf(url).then((ground) => { if (live) setRead({ url, ground }) })
    return () => { live = false }
  }, [url])
  if (!wanted || !agent) return null
  // Plain for the moment it takes to read a photo the first time, rather than one colour and then another.
  if (url && !grounds.has(url) && read?.url !== url) return null
  const ground = url ? grounds.get(url) ?? (read?.url === url ? read.ground : null) : null
  return employeeLight(ground ?? agent.color)
}
