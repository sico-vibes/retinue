// OpenUI mounts its own Inspect widget (a floating dog button) in development builds; Retinue never shows it.
;(globalThis as Record<symbol, unknown>)[Symbol.for('openui.devtools.autoMount')] = true
import { platform, setPlatform } from './transport/platform'
import React, { Suspense } from 'react'
import ReactDOM from 'react-dom/client'
import { App } from './ui/App'
import { DictationBubble } from './ui/DictationBubble'
import { WindowFrame } from './ui/WindowFrame'
import { startWindowBackdrop } from './ui/windowBackdrop'
import { watchFrameStrain } from './ui/frameStrain'
import { inDesktop, mainWindowReady, platformCapabilities, previewMode } from './tauri'
import './ui/hazeTuning'
import './ui/fonts/system/system.css'
import './ui/theme.css'
import './ui/styles.css'
import './ui/approval.css'
import './ui/accent.css'
import './ui/shell.css'
import './ui/density.css'
import './ui/headingFont.css'
import './ui/themePacks'
import { watchShiftAtStart } from './ui/themeHold'
import './ui/motionPrefs'
import './ui/skeleton.css'
import './ui/composer.css'
import './ui/usage.css'
import './ui/team.css'
import './ui/blobPage.css'
import './ui/mediaPreview.css'
import './ui/companion.css'
import './ui/settings.css'
import './ui/polish.css'
// Vite collapses CSS-only dynamic imports inside a conditional expression into
// one preload of the last branch (beta.35 loaded Dot CSS for Frost and Pop).
// Keep all looks in the entry stylesheet; their rules are scoped by data-style.
import './ui/themes/haze.css'
import './ui/themes/haze-zephium.css'
import './ui/themes/haze-polish.css'
import { installHazeSpotlight } from './ui/hazeSpotlight'
import { applyWorkMode } from './ui/workMode'
import { ErrorBoundary } from './ui/ErrorBoundary'

const dictation = new URLSearchParams(window.location.search).has('dictation')
const companionWindow = new URLSearchParams(window.location.search).has('companion')
// Retinue Web (28 November 2026): the web build (`vite build --mode web`) signs the browser in before the
// main window mounts. The mode is a build-time constant, so the desktop bundle drops this branch and its import.
const WebGate = import.meta.env.MODE === 'web' ? React.lazy(() => import('./web/WebGate')) : null
// The native frosted backdrop belongs to the main window only (the helper also skips the companion).
if (!dictation) startWindowBackdrop()
// What this window system allows (Linux, 28 November 2026): Wayland cannot float or place the companion, so
// its settings say so. A shell too old to answer reports `os: 'web'` and changes nothing.
if (inDesktop) void platformCapabilities().then((caps) => { if (caps.os !== 'web') setPlatform({ kind: platform().kind, windowPlacement: caps.positionWindows && caps.alwaysOnTop }) })
// Haze's frosted sheets use their solid colour while frames are long (frameStrain.ts).
if (!dictation) watchFrameStrain()

if (!dictation && !companionWindow) watchShiftAtStart()
installHazeSpotlight()
applyWorkMode()
ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>{dictation ? <DictationBubble /> : WebGate ? <ErrorBoundary><Suspense fallback={null}><WebGate><App /></WebGate></Suspense></ErrorBoundary> : <>{!companionWindow && <WindowFrame />}<ErrorBoundary><App /></ErrorBoundary></>}</React.StrictMode>,
)

// The fixture bridge alone enables the Demo link. Vite removes it from production.
if (import.meta.env.DEV && previewMode && window.self === window.top && !dictation && !new URLSearchParams(location.search).has('companion')) {
  const demo = document.createElement('a')
  demo.className = 'secondary-button small'
  demo.textContent = 'Demo'
  demo.title = 'Open the preview debug menu'
  demo.href = '/inspector.html'
  Object.assign(demo.style, { position: 'fixed', bottom: '8px', right: '8px', zIndex: '1000' })
  document.body.append(demo)
}

// After the first render: let the shell show the main window (it starts
// hidden so its saved size is restored before anyone sees a frame; 8 November
// 2026), then let the shell's own transitions run. index.html adds `booting`,
// which holds them still so the columns do not slide in on launch. A timer,
// not animation frames: a hidden WebView2 may not run animation frames.
window.setTimeout(() => {
  if (!dictation && !companionWindow) void mainWindowReady()
  window.setTimeout(() => document.documentElement.classList.remove('booting'), 450)
}, 30)
