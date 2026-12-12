import { useId, useState } from 'react'
import { parseModelCatalog } from '../executionContract'
import type { Runtime } from '../types'
import { fetchCached, useCachedRpc } from './catalogCache'
import { organizeModels, presentedModelName } from './modelPresentation'
import { hiddenModelIds, isModelHidden, MODEL_SEARCH_THRESHOLD, modelsForPicker, useModelVisibility } from './modelVisibility'
import { SettingsRow } from './SettingsParts'
import './modelVisibility.css'

function useRuntimeModels(runtime: Runtime, revalidate = false) {
  const query = useCachedRpc('runtime.models', { runtimeId: runtime.id }, { revalidate: revalidate ? [runtime.id] : [] })
  const { hidden, ready } = useModelVisibility()
  const models = parseModelCatalog(query.value)?.models
  const shown = models ? modelsForPicker(models, runtime.provider, hidden).shown.length : null
  return { models, hidden, ready, shown, loading: query.loading }
}

export function ModelVisibilityCount({ runtime }: { runtime: Runtime }) {
  const { models, shown } = useRuntimeModels(runtime)
  if (!models) return null
  return <small>{shown}/{models.length} models shown</small>
}

export function ModelVisibilitySettings({ runtime, saving, onSave }: {
  runtime: Runtime
  saving: boolean
  onSave: (value: string) => Promise<unknown>
}) {
  const { models, hidden, ready, shown, loading } = useRuntimeModels(runtime, true)
  const [query, setQuery] = useState('')
  const [retrying, setRetrying] = useState(false)
  const heading = useId()
  const defaultHint = useId()
  const provider = runtime.provider
  const defaultModel = models?.find((model) => model.isDefault)
  const hiddenIds = hidden ? hiddenModelIds(hidden, provider) : models?.filter((model) => model.hidden).map((model) => model.id) ?? []
  const save = (ids: readonly string[]) => {
    const next = { ...hidden }
    if (ids.length) next[provider] = ids
    else delete next[provider]
    void onSave(JSON.stringify(next))
  }
  const hideNonDefault = () => {
    if (defaultModel) save([...new Set([...hiddenIds, ...(models ?? []).map((model) => model.id)])].filter((id) => id !== defaultModel.id))
  }
  const retry = async () => {
    setRetrying(true)
    try { await fetchCached('runtime.models', { runtimeId: runtime.id }, { force: true }) }
    catch { /* Keep the read error and retry action visible. */ }
    finally { setRetrying(false) }
  }
  const search = query.trim().toLowerCase()
  const filtered = organizeModels(provider, models ?? []).filter((model) =>
    `${presentedModelName(provider, model)} ${model.displayName} ${model.id}`.toLowerCase().includes(search),
  )
  const unavailable = !ready || saving
  return <section className="model-visibility-settings" aria-labelledby={heading} data-model-settings={runtime.id}>
    <div className="model-visibility-head">
      <h4 id={heading} tabIndex={-1}>Models</h4>
      {!!models?.length && <div className="model-visibility-actions">
        <button type="button" className="ghost-button small" disabled={unavailable || hiddenIds.length === 0} onClick={() => save([])}>Show all</button>
        <button type="button" className="ghost-button small" aria-describedby={defaultModel ? undefined : defaultHint} disabled={unavailable || !defaultModel || (shown === 1 && !isModelHidden(defaultModel, provider, hidden))} onClick={hideNonDefault}>Hide all but default</button>
      </div>}
    </div>
    {loading || retrying ? <p className="settings-empty" role="status">Loading models…</p>
      : !models ? <div className="model-visibility-actions"><p className="settings-empty" role="status">Couldn’t load the model list.</p><button type="button" className="ghost-button small" onClick={() => void retry()}>Try again</button></div>
      : models.length === 0 ? <p className="settings-empty">This coding agent hasn’t reported any models.</p>
      : <>
        <p className="settings-empty">Switch off models to hide them from pickers. Current selections still work.</p>
        {!defaultModel && <p className="settings-empty" id={defaultHint}>This coding agent hasn’t reported a default model.</p>}
        {!ready && <p className="settings-empty" role="status">Waiting for model visibility settings.</p>}
        {models.length > MODEL_SEARCH_THRESHOLD && <input className="model-visibility-filter" type="search" aria-label="Filter models" placeholder="Filter models" value={query} onChange={(event) => setQuery(event.target.value)} />}
        {filtered.length === 0 && <p className="settings-empty" role="status">No models match your filter.</p>}
        <div className="model-visibility-list">
          {filtered.map((model) => {
            const name = presentedModelName(provider, model)
            const checked = !isModelHidden(model, provider, hidden)
            return <SettingsRow key={model.id} label={name} detail={model.isDefault ? 'Default model' : undefined}>
              <button type="button" role="switch" className={`toggle ${checked ? 'on' : ''}`} aria-label={`Show ${name}`} aria-checked={checked} disabled={unavailable} onClick={() => save(checked ? [...hiddenIds, model.id] : hiddenIds.filter((id) => id !== model.id))}><i /></button>
            </SettingsRow>
          })}
        </div>
      </>}
  </section>
}
