import { createContext, useContext } from 'react'

export const HIDDEN_MODELS_SETTING = 'models.hidden'
export const MODEL_SEARCH_THRESHOLD = 8

export type HiddenModels = Readonly<Record<string, readonly string[]>>
type Model = { id: string; hidden?: boolean }

export function parseHiddenModels(value: unknown): HiddenModels {
  if (typeof value !== 'string') return {}
  try {
    const parsed: unknown = JSON.parse(value)
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {}
    return Object.fromEntries(Object.entries(parsed).flatMap(([provider, ids]) =>
      Array.isArray(ids) ? [[provider, [...new Set(ids.filter((id): id is string => typeof id === 'string' && id.length > 0))]]] : [],
    ))
  } catch { return {} }
}

export function hiddenModelIds(hidden: HiddenModels, provider: string): readonly string[] {
  return Object.hasOwn(hidden, provider) ? hidden[provider] : []
}

export function isModelHidden(model: Model, provider: string, hidden: HiddenModels | null): boolean {
  // A live setting can supersede flags in a cached catalogue (including Show all).
  return hidden === null ? model.hidden === true : hiddenModelIds(hidden, provider).includes(model.id)
}

export function modelsForPicker<T extends Model>(models: readonly T[], provider: string, hidden: HiddenModels | null, selectedId?: string | null) {
  const hiddenIds = hidden === null ? null : new Set(hiddenModelIds(hidden, provider))
  const isHidden = (model: T) => hiddenIds ? hiddenIds.has(model.id) : model.hidden === true
  const shown = models.filter((model) => !isHidden(model))
  return {
    shown,
    choices: models.filter((model) => model.id === selectedId || !isHidden(model)),
    allHidden: models.length > 0 && shown.length === 0,
  }
}

export function modelVisibilityLabel(label: string, model: Model, provider: string, hidden: HiddenModels | null) {
  return isModelHidden(model, provider, hidden) ? `${label} · Hidden` : label
}

export const ModelVisibilityContext = createContext<{
  hidden: HiddenModels | null
  ready: boolean
  openSettings?: (runtimeId: string) => void
}>({ hidden: null, ready: true })

export function useModelVisibility() {
  return useContext(ModelVisibilityContext)
}
