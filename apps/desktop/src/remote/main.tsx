import React from 'react'
import ReactDOM from 'react-dom/client'
import '../ui/theme.css'
import '../ui/styles.css'
import '../ui/accent.css'
import '../ui/polish.css'
import '../ui/approval.css'
import './remote.css'
// First, as in the desktop's main.tsx: it reads `previewMode` as it loads, and the demo's bridge below imports it back
// (25 December 2026: the phone demo was a blank page).
import '../transport/platform'
// Before RemoteApp: in the demo this is the fixture bridge, and icons read a preference through it as they load.
import { previewMode } from '../tauri'
import { RemoteApp } from './RemoteApp'
import { remoteDevice } from './remoteTauri'
import { registerRemoteServiceWorker } from './serviceWorker'
import { ErrorBoundary } from '../ui/ErrorBoundary'

// The theme handshake used to be an inline script in `remote.html`; the host
// serves a strict `script-src 'self'`, so it lives here (spec §4, CSP note).
try {
  const light = matchMedia('(prefers-color-scheme: light)').matches
  document.documentElement.dataset.theme = light ? 'light' : 'dark'
} catch { /* default dark */ }

if (!previewMode) registerRemoteServiceWorker()

export { applyUpdate, onUpdateReady, updateIsReady } from './serviceWorker'

ReactDOM.createRoot(document.getElementById('root')!).render(<React.StrictMode><ErrorBoundary><RemoteApp device={previewMode ? undefined : remoteDevice} /></ErrorBoundary></React.StrictMode>)
