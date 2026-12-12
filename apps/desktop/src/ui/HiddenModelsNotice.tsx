import { useModelVisibility } from './modelVisibility'
import './modelVisibility.css'

export function HiddenModelsNotice({ runtimeId, menu = false }: { runtimeId: string; menu?: boolean }) {
  const { openSettings } = useModelVisibility()
  return <div className="model-visibility-notice" role={menu ? 'none' : undefined}>
    <span role="status">All models for this coding agent are hidden.</span>
    {openSettings && <button type="button" role={menu ? 'menuitem' : undefined} className={menu ? 'composer-menu-item' : 'ghost-button small'} onClick={() => openSettings(runtimeId)}>Manage model visibility</button>}
  </div>
}
