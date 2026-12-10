import { describe, expect, it } from 'vitest'
import { parseModelCatalog } from '../executionContract'
import { modelsForPicker, modelVisibilityLabel, parseHiddenModels } from './modelVisibility'

const first = { id: 'first' }
const current = { id: 'current', hidden: true }
const custom = { id: 'my/custom-model' }
const models = [first, current, custom]

describe('model visibility', () => {
  it('reads provider-scoped IDs from a JSON string and tolerates older or malformed settings', () => {
    expect(parseHiddenModels('{"codex":["first",null,"first",""],"claude":["first"],"bad":true}')).toEqual({
      codex: ['first'], claude: ['first'],
    })
    for (const value of [undefined, '{}{', null, '["codex"]', { codex: ['first'] }]) {
      expect(parseHiddenModels(value)).toEqual({})
    }
  })

  it('filters within a provider and keeps the selected hidden model in its original position', () => {
    const hidden = { codex: ['current', 'my/custom-model'], claude: ['first'] }
    expect(modelsForPicker(models, 'codex', hidden, current.id)).toEqual({
      shown: [first], choices: [first, current], allHidden: false,
    })
    expect(modelsForPicker(models, 'claude', hidden).choices).toEqual([current, custom])
    expect(modelVisibilityLabel('Current', current, 'codex', hidden)).toBe('Current · Hidden')
  })

  it('preserves the daemon flag and uses it while waiting for the setting', () => {
    const catalog = parseModelCatalog({ runtimeId: 'runtime-codex', provider: 'codex', models })
    expect(catalog?.models[1].hidden).toBe(true)
    expect(modelsForPicker(catalog!.models, 'codex', null).choices.map((model) => model.id)).toEqual([first.id, custom.id])
    expect(modelsForPicker(catalog!.models, 'codex', {}).choices.map((model) => model.id)).toEqual(models.map((model) => model.id))
  })

  it('distinguishes an all-hidden catalogue from one with no models', () => {
    const hidden = { codex: models.map((model) => model.id) }
    expect(modelsForPicker(models, 'codex', hidden, current.id)).toEqual({
      shown: [], choices: [current], allHidden: true,
    })
    expect(modelsForPicker(models, 'codex', hidden).choices).toEqual([])
    expect(modelsForPicker([], 'codex', hidden).allHidden).toBe(false)
  })
})
