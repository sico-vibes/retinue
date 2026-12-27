// Does the metal paint really draw the mark? (22 December 2026.) Where WebGL runs in software (WSL, some virtual
// machines) the shader can fill its whole canvas with one colour, and the logo became a plain white square. The
// picture stays until a drawn frame has been read back and looks like metal.
import { useEffect, useRef, type RefObject } from 'react'

export type PaintVerdict = 'blank' | 'flat' | 'metal'
const CLEAR = 8, SOLID = 200, SAME = 10

/** RGBA pixels of one frame. The mark has clear corners and metal of many greys; a full square or a single colour is not it. */
export function paintVerdict(pixels: ArrayLike<number>): PaintVerdict {
  let clear = 0, solid = 0, low = 255, high = 0
  const count = Math.floor(pixels.length / 4)
  for (let at = 0; at < count * 4; at += 4) {
    const alpha = pixels[at + 3]!
    if (alpha <= CLEAR) { clear += 1; continue }
    if (alpha < SOLID) continue
    solid += 1
    const light = (pixels[at]! + pixels[at + 1]! + pixels[at + 2]!) / 3
    if (light < low) low = light
    if (light > high) high = light
  }
  if (!count || clear === count) return 'blank'
  if (clear === 0) return 'flat'
  // The paint pours in over the first second: too little of it to judge is not a fault yet.
  if (solid < count * .02) return 'blank'
  return high - low > SAME ? 'metal' : 'flat'
}

/** Frames looked at before a paint that never shows metal is given up. */
const PATIENCE = 40
const EVERY_MS = 60
/** The answer for this window: once the paint has failed, no other mark tries it. */
let failedHere = false
export function paintFailedHere() { return failedHere }

function readFrame(canvas: HTMLCanvasElement): PaintVerdict {
  const gl = canvas.getContext('webgl2')
  if (!gl || gl.isContextLost()) return 'flat'
  const { drawingBufferWidth: width, drawingBufferHeight: height } = gl
  if (width < 2 || height < 2) return 'blank'
  const pixels = new Uint8Array(width * height * 4)
  gl.readPixels(0, 0, width, height, gl.RGBA, gl.UNSIGNED_BYTE, pixels)
  return paintVerdict(pixels)
}

/** Watches the canvas inside `host` until it shows metal (`true`) or proves it cannot (`false`). */
export function usePaintCheck(host: RefObject<HTMLElement | null>, active: boolean, onAnswer: (good: boolean) => void) {
  const answer = useRef(onAnswer)
  answer.current = onAnswer
  useEffect(() => {
    if (!active) return
    let frame = 0, timer = 0, looks = 0, flat = 0, stopped = false
    const finish = (good: boolean) => { stopped = true; if (!good) failedHere = true; answer.current(good) }
    // The timer between two looks puts this callback after the paint's own in the same frame, while its pixels are still there.
    const next = () => { timer = window.setTimeout(() => { frame = requestAnimationFrame(look) }, EVERY_MS) }
    const look = () => {
      if (stopped) return
      const canvas = host.current?.querySelector('canvas')
      if (canvas) {
        looks += 1
        let verdict: PaintVerdict
        try { verdict = readFrame(canvas) } catch { verdict = 'flat' }
        if (verdict === 'metal') { finish(true); return }
        // Two flat frames in a row: one could be the first moment of the pour.
        flat = verdict === 'flat' ? flat + 1 : 0
        if (flat >= 2 || looks >= PATIENCE) { finish(false); return }
      }
      next()
    }
    next()
    return () => { stopped = true; window.clearTimeout(timer); cancelAnimationFrame(frame) }
  }, [active, host])
}
