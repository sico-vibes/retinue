// A page's banner (owner, 10 December 2026: "the banners and the animations that play on the banners … a little bit of
// flair", then "those banners shouldn't be closable … embedded … part of that page"). It is designme.dev's Banner (MIT,
// ui/kits/designme) with a drawing about the page it heads (flairArt), loaded only when a page shows one, and only while
// an installed theme is on, so Haze and Stone stay as they are. It has no close button: it is part of the page.
import { lazy, Suspense, useMemo } from 'react'
import { useThemePacks } from './themePacks'
import type { BannerProps } from './kits/designme/banner/Banner'
import { FLAIR_ART, type FlairArtName } from './flairArt'
import './flairBanner.css'
import './designmeScope.css'

const Banner = lazy(() => import('./kits/designme/banner/Banner').then((module) => ({ default: module.Banner })))

export function FlairBanner({ id, drawing, ...props }: { id: string; drawing: FlairArtName } & Omit<BannerProps, 'art' | 'onDismiss' | 'dismissible' | 'open' | 'defaultOpen' | 'onOpenChange' | 'undo'>) {
  const { active } = useThemePacks()
  const art = useMemo(() => FLAIR_ART[drawing](), [drawing])
  if (!active) return null
  return <div className="flair-banner dm-retinue" data-flair={id} data-style="studio">
    <Suspense fallback={null}><Banner {...props} art={art} dismissible={false} undo={false} /></Suspense>
  </div>
}
