import { useEffect, useId, useRef, useState } from 'react'
import { parseModelCatalog } from '../executionContract'
import type { Runtime } from '../types'
import { fetchCached, useCachedRpc } from './catalogCache'
import { organizeModels, presentedModelName } from './modelPresentation'
import { hiddenModelIds, isModelHidden, MODEL_SEARCH_THRESHOLD, modelsForPicker, useModelVisibility } from './modelVisibility'
import { Button, LoadError, Switch } from './parts'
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
  // Two quick switches build on each other: the second starts from what the first asked for, not from what is stored so far.
  const asked = useRef<readonly string[] | null>(null)
  useEffect(() => { asked.current = null }, [hidden])
  const save = async (change: (ids: readonly string[]) => readonly string[]) => {
    const ids = change(asked.current ?? hiddenIds)
    asked.current = ids
    const next = { ...hidden }
    if (ids.length) next[provider] = ids
    else delete next[provider]
    try { return await onSave(JSON.stringify(next)) } catch (reason) { asked.current = null; throw reason }
  }
  const hideNonDefault = () => {
    if (defaultModel) void save((ids) => [...new Set([...ids, ...(models ?? []).map((model) => model.id)])].filter((id) => id !== defaultModel.id)).catch(() => undefined)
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
        <Button tone="quiet" size="s" disabled={unavailable || hiddenIds.length === 0} onClick={() => void save(() => []).catch(() => undefined)}>Show all</Button>
        <Button tone="quiet" size="s" aria-describedby={defaultModel ? undefined : defaultHint} disabled={unavailable || !defaultModel || (shown === 1 && !isModelHidden(defaultModel, provider, hidden))} onClick={hideNonDefault}>Hide all but default</Button>
      </div>}
    </div>
    {loading || retrying ? <p className="settings-empty" role="status">Loading models…</p>
      : !models ? <LoadError title="Couldn’t load the model list." detail="Your choices are safe. The coding agent did not answer just now." onRetry={() => void retry()} busy={retrying} />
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
            return <div key={model.id} className="settings-row">
              <span className="settings-row-copy"><strong>{name}</strong>{model.isDefault && <small>Default model</small>}</span>
              <span className="settings-row-control"><Switch label={`Show ${name}`} settingKey="models.hidden" checked={checked} disabled={unavailable} onSave={(on) => save((ids) => on ? ids.filter((id) => id !== model.id) : [...ids, model.id])} /></span>
            </div>
          })}
        </div>
      </>}
  </section>
}
