import { useEffect, useState } from 'react'
import retinueTileDark from '../assets/brand/retinue-tile-dark.png'
import retinueTileLight from '../assets/brand/retinue-tile-light.png'
import { MetallicPaintOverlay } from './MetallicMark'

/** The logo at the top left: the PNG tile with the metal paint always on (owner, 15 November 2026; it played only on hover before). */
/** Follows `<html data-theme>`, so a theme switch repaints the metal in the right ink without a hover or a reload. */
function useLightTheme() {
  const read = () => document.documentElement.dataset.theme === 'light'
  const [light, setLight] = useState(read)
  useEffect(() => {
    const observer = new MutationObserver(() => setLight(read()))
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] })
    return () => observer.disconnect()
  }, [])
  return light
}

export function BrandLockup() {
  const light = useLightTheme()
  // The PNG tile steps back only once the paint has shown real metal, and returns when WebGL is lost or draws one flat
  // colour (22 December 2026: a white square under WSL; 22 November: Chromium's sad face).
  const [painted, setPainted] = useState<'light' | 'dark' | null>(null)
  const ink = light ? 'light' : 'dark'
  return <div className={`brand-lockup${painted === ink ? ' painting' : ''}`}>
    <span className="brand-logo-stack">
      <img className="brand-logo theme-on-dark" src={retinueTileDark} alt="Retinue logo" />
      <img className="brand-logo theme-on-light" src={retinueTileLight} alt="" />
      <MetallicPaintOverlay key={ink} playing light={light} onPainting={() => setPainted(ink)} onUnavailable={() => setPainted(null)} />
    </span>
    <strong>Retinue</strong>
  </div>
}
