// Preview only, at /groups-mock.html: the clickable mock of groups (owner, 14 December 2026).
import ReactDOM from 'react-dom/client'
import '../../ui/theme.css'
import '../../ui/styles.css'
import '../../ui/themes/haze.css'
import '../../ui/themes/haze-zephium.css'
import '../../ui/themes/haze-polish.css'
import './groupsMock.css'
import { GroupsMock } from './GroupsMock'

const theme = new URLSearchParams(location.search).get('theme') === 'light' ? 'light' : 'dark'
document.documentElement.dataset.theme = theme
document.documentElement.dataset.style = 'haze'
ReactDOM.createRoot(document.getElementById('root')!).render(<GroupsMock />)
