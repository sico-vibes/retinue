// Preview only, at /loader-review.html: the dynamic loader for the owner to review (14 December 2026).
// The transport first, as the app's entry does: platform.ts and tauri.ts import each other.
import '../../transport/platform'
import ReactDOM from 'react-dom/client'
import '../../ui/fonts/system/system.css'
import '../../ui/theme.css'
import '../../ui/styles.css'
import '../../ui/shell.css'
import '../../ui/themes/haze.css'
import '../../ui/themes/haze-zephium.css'
import './loaderReview.css'
import { LoaderReview } from './LoaderReview'

const params = new URLSearchParams(location.search)
document.documentElement.dataset.theme = params.get('theme') === 'light' ? 'light' : 'dark'
document.documentElement.dataset.style = params.get('style') === 'stone' ? 'stone' : 'haze'
ReactDOM.createRoot(document.getElementById('root')!).render(<LoaderReview />)
