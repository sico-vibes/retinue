// A reply arrives in lumps; it reads better at a steady pace. While a reply is live, what has arrived is shown at a rate
// that follows how much still waits, whole words at a time, so nothing falls behind and nothing jumps.
import { useEffect, useRef, useState } from 'react'
import { reducedMotion } from './reducedMotion'

/** Share of the waiting text shown per frame. */
const RATE = 0.08
/** Less than this shows at once: a short word is not a lump. */
const LUMP = 24

/** Where the next frame ends: about 8% of what waits, never inside a word. */
export function nextReveal(shown: number, text: string): number {
  const waiting = text.length - shown
  if (waiting <= LUMP) return text.length
  let end = shown + Math.max(6, Math.ceil(waiting * RATE))
  while (end < text.length && !/\s/.test(text[end]!)) end += 1
  return Math.min(text.length, end)
}

/** `text` as it should be drawn now. Text that was there when the row appeared, a finished reply and reduced motion are never held back. */
export function useSteadyText(text: string, live: boolean): string {
  const [shown, setShown] = useState(text.length)
  const previous = useRef(text)
  const shownRef = useRef(shown)
  shownRef.current = shown
  // Rewritten, not continued: there is nothing to pace.
  const continues = text.startsWith(previous.current)
  const pacing = live && continues && shown < text.length
  useEffect(() => { previous.current = text }, [text])
  useEffect(() => {
    if (shownRef.current >= text.length && live) return
    if (!live || !continues || reducedMotion() || document.hidden || text.length - shownRef.current <= LUMP) { setShown(text.length); return }
    let frame = 0
    let last = 0
    const step = (now: number) => {
      // Half the frames: the reply is parsed again for each one.
      if (now - last >= 28) { last = now; const next = nextReveal(nextReveal(shownRef.current, text), text); shownRef.current = next; setShown(next); if (next >= text.length) return }
      frame = requestAnimationFrame(step)
    }
    frame = requestAnimationFrame(step)
    return () => cancelAnimationFrame(frame)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [text, live])
  return pacing ? text.slice(0, shown) : text
}
