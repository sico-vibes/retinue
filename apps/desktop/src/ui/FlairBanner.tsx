// An animated announcement banner (owner, 10 December 2026: "the banners and the animations that play on the
// banners … in settings or usage … a little bit of flair"). It is designme.dev's Banner (MIT, ui/kits/designme),
// loaded only when a page shows one, and only while an installed theme is on, so Haze and Stone stay as they are.
// A dismissed banner stays dismissed on this device.
import { lazy, Suspense, useState } from 'react'
import { useThemePacks } from './themePacks'
import type { BannerProps } from './kits/designme/banner/Banner'
import './flairBanner.css'

const Banner = lazy(() => import('./kits/designme/banner/Banner').then((module) => ({ default: module.Banner })))
const KEY = 'retinue.flairDismissed'
function dismissed(): string[] { try { const value = JSON.parse(localStorage.getItem(KEY) ?? '[]'); return Array.isArray(value) ? value.filter((id) => typeof id === 'string') : [] } catch { return [] } }

export function FlairBanner({ id, ...props }: { id: string } & Omit<BannerProps, 'onDismiss' | 'open' | 'defaultOpen' | 'onOpenChange'>) {
  const { active } = useThemePacks()
  const [hidden, setHidden] = useState(() => dismissed().includes(id))
  if (!active || hidden) return null
  const dismiss = () => {
    setHidden(true)
    try { localStorage.setItem(KEY, JSON.stringify([...dismissed().filter((item) => item !== id), id].slice(-40))) } catch { /* this device only */ }
  }
  return <div className="flair-banner" data-flair={id}>
    <Suspense fallback={null}><Banner {...props} undo={false} onDismiss={dismiss} /></Suspense>
  </div>
}
