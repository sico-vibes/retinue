import { lazy, Suspense } from 'react'
import { canPaintMetal } from './MetallicMark'
const GradientASCII = lazy(() => import('./reactbits/GradientASCII'))

export function LaunchBackdrop({ dim = false }: { dim?: boolean }) {
  return <div className="launch-backdrop" data-dim={dim ? 'true' : 'false'} aria-hidden="true">
    {canPaintMetal() && <Suspense fallback={null}><div className="launch-ascii"><GradientASCII intro shape="horizon" lightMode={document.documentElement.dataset.theme === 'light'} colors={launchColours()} mouseInteraction clickEffect="wave" /></div></Suspense>}
  </div>
}

function launchColours() {
  const accent = getComputedStyle(document.documentElement).getPropertyValue('--user-accent').trim()
  return document.documentElement.dataset.theme === 'light' ? ['#3a3f4a', '#8a93a3', accent || '#5d6b85', '#c9ced8'] : ['#2a2e36', '#8a93a3', accent || '#b7c0d0', '#e6e9ee']
}
