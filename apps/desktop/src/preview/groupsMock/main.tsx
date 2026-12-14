// Preview only, at /groups-mock.html: the clickable mock of groups (owner, 14 December 2026).
import ReactDOM from 'react-dom/client'
// The same stylesheets the app's entry loads (main.tsx), so the shell, rail and conversation column look as they ship.
import '../../ui/fonts/system/system.css'
import '../../ui/theme.css'
import '../../ui/styles.css'
import '../../ui/approval.css'
import '../../ui/accent.css'
import '../../ui/shell.css'
import '../../ui/density.css'
import '../../ui/headingFont.css'
import '../../ui/composer.css'
import '../../ui/usage.css'
import '../../ui/team.css'
import '../../ui/polish.css'
import '../../ui/conversationsPanel.css'
import '../../ui/professional.css'
import '../../ui/projectsSidebar.css'
import '../../blob/photos.css'
import '../../ui/themes/haze.css'
import '../../ui/themes/haze-zephium.css'
import '../../ui/themes/haze-polish.css'
import './groupsMock.css'
import { GroupsMock } from './GroupsMock'

const theme = new URLSearchParams(location.search).get('theme') === 'light' ? 'light' : 'dark'
document.documentElement.dataset.theme = theme
document.documentElement.dataset.style = 'haze'
ReactDOM.createRoot(document.getElementById('root')!).render(<GroupsMock />)
