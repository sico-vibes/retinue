// The model menus list the newest generation first and keep the older ones under one heading (22 December 2026). Only a
// version that can be read makes a model "earlier": an alias or a name without one stays where the provider put it.
import type { CatalogModel } from '../executionContract'
import { organizeModels } from './modelPresentation'

export const EARLIER_MODELS = 'Earlier models'

/** What a model replaces: `opus` 5.6 replaces `opus` 5.5. A provider whose versions cannot be read gives null. */
function generation(provider: string, model: CatalogModel): { line: string; version: number } | null {
  const text = `${model.id} ${model.displayName}`.toLowerCase()
  const claude = provider === 'claude' ? /\b(fable|opus|sonnet|haiku)[- ](\d+)(?:[-.](\d{1,2}))?(?!\d)/.exec(text) : null
  if (claude) return { line: claude[1]!, version: Number(claude[2]) + Number(claude[3] ?? 0) / 100 }
  // OpenAI numbers a whole generation, whatever the size: every GPT-6 is newer than every GPT-5.6.
  const gpt = provider === 'codex' ? /\bgpt-(\d+)(?:\.(\d{1,2}))?(?!\d)/.exec(text) : null
  return gpt ? { line: 'gpt', version: Number(gpt[1]) + Number(gpt[2] ?? 0) / 100 } : null
}

export function modelsByGeneration(provider: string, models: CatalogModel[]): CatalogModel[] {
  const kind = provider.toLowerCase()
  const organized = organizeModels(kind, models)
  const read = organized.map((model) => ({ model, made: generation(kind, model) }))
  const newest = new Map<string, number>()
  for (const { made } of read) if (made) newest.set(made.line, Math.max(newest.get(made.line) ?? 0, made.version))
  if (!newest.size) return organized
  const earlier = (made: (typeof read)[number]['made']) => !!made && made.version < newest.get(made.line)!
  return [
    ...read.filter(({ made }) => !earlier(made)).map(({ model }) => ({ ...model, group: null })),
    ...read.filter(({ made }) => earlier(made)).sort((a, b) => a.made!.line === b.made!.line ? b.made!.version - a.made!.version : 0).map(({ model }) => ({ ...model, group: EARLIER_MODELS })),
  ]
}
