import { useState } from 'react'
import { createPortal } from 'react-dom'
import { AgentInstallDialog, INSTALL_PROVIDERS } from './AgentInstall'
import { providerBrand } from './providerBrand'
import './modelVisibility.css'

const names = new Intl.ListFormat('en-GB', { type: 'conjunction' })

export function modelsNeedUpdateLine(provider: string, models: readonly string[]) {
  return `${names.format(models)} ${models.length === 1 ? 'needs' : 'need'} a newer ${providerBrand(provider).name}.`
}

/** Newer models the installed coding agent is too old to run, with the update that brings them. */
export function ModelsNeedUpdateNotice({ provider, models, onUpdated }: { provider: string; models: readonly string[]; onUpdated?: () => void }) {
  const [updating, setUpdating] = useState(false)
  if (models.length === 0) return null
  return <div className="model-visibility-notice">
    <span role="status">{modelsNeedUpdateLine(provider, models)}</span>
    {(INSTALL_PROVIDERS as readonly string[]).includes(provider) && <button type="button" className="ghost-button small" onClick={() => setUpdating(true)}>Update {providerBrand(provider).name}</button>}
    {updating && createPortal(<AgentInstallDialog provider={provider} found onClose={() => setUpdating(false)} onChanged={() => onUpdated?.()} />, document.body)}
  </div>
}
