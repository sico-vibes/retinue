// A page's banner (owner, 10 December 2026: "the banners and the animations that play on the banners … a little bit of
// flair", then "those banners shouldn't be closable … embedded … part of that page"). It is designme.dev's Banner (MIT,
// ui/kits/designme) with a drawing about the page it heads (flairArt), loaded only when a page shows one, and only while
// an installed theme is on, so Haze and Stone stay as they are. It has no close button: it is part of the page.
//
// Owner, 13 December 2026: "the animation plays every time we view that page from the beginning". The drawing waits,
// undrawn, until the page has settled (not while the settings window is still sliding in), and replays from its first
// line whenever the banner comes back into view or the window comes back to the front.
import { lazy, Suspense, useEffect, useMemo, useRef, useState } from 'react'
import { useThemePacks, usePlainPages } from './themePacks'
import type { BannerProps } from './kits/designme/banner/Banner'
import { FLAIR_ART, FLAIR_HOVER, type FlairArtName } from './flairArt'
import './flairBanner.css'
import './designmeScope.css'

const Banner = lazy(() => import('./kits/designme/banner/Banner').then((module) => ({ default: module.Banner })))

/** How long the page's own entrance runs before the drawing starts, so it is never seen half-drawn. */
const SETTLE_MS = 180

export function FlairBanner({ id, drawing, keepIntro = false, ...props }: { id: string; drawing: FlairArtName; keepIntro?: boolean } & Omit<BannerProps, 'art' | 'onDismiss' | 'dismissible' | 'open' | 'defaultOpen' | 'onOpenChange' | 'undo'>) {
  const { active: applied } = useThemePacks()
  // Onyx and Portrait keep one accent, so their pages open with a title and no coloured banner.
  const plain = usePlainPages()
  const active = applied && !plain
  const art = useMemo(() => FLAIR_ART[drawing](), [drawing])
  const ref = useRef<HTMLDivElement>(null)
  const [run, setRun] = useState(0)
  const [waiting, setWaiting] = useState(true)
  useEffect(() => {
    if (!active) return
    setWaiting(true)
    const timer = window.setTimeout(() => setWaiting(false), SETTLE_MS)
    return () => window.clearTimeout(timer)
  }, [active, id, run])
  useEffect(() => {
    const node = ref.current
    if (!active || !node) return
    let inView = true
    const observer = typeof IntersectionObserver === 'undefined' ? null : new IntersectionObserver(([entry]) => {
      if (entry?.isIntersecting && !inView) setRun((count) => count + 1)
      inView = !!entry?.isIntersecting
    }, { threshold: 0.35 })
    observer?.observe(node)
    const onVisible = () => { if (document.visibilityState === 'visible' && inView) setRun((count) => count + 1) }
    document.addEventListener('visibilitychange', onVisible)
    return () => { observer?.disconnect(); document.removeEventListener('visibilitychange', onVisible) }
  }, [active, id])
  if (!active) return null
  return <div ref={ref} className={`flair-banner dm-retinue${waiting ? ' is-waiting' : ''}${keepIntro ? ' keeps-intro' : ''}`} data-flair={id} data-flair-hover={FLAIR_HOVER[drawing]} data-style="studio">
    <Suspense fallback={null}><Banner key={`${id}-${run}`} {...props} art={art} dismissible={false} undo={false} /></Suspense>
  </div>
}
