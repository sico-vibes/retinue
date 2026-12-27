import { describe, expect, it } from 'vitest'
import type { CatalogModel } from '../executionContract'
import { EARLIER_MODELS, modelsByGeneration } from './modelGenerations'

const model = (id: string, displayName = id, group: string | null = null) => ({ id, displayName, group }) as CatalogModel
const ids = (list: CatalogModel[], group: string | null) => list.filter((item) => item.group === group).map((item) => item.id)

describe('modelsByGeneration', () => {
  it('puts the newest of each Claude family first and the older ones under one heading', () => {
    const list = modelsByGeneration('claude', [model('claude-opus-5-5'), model('claude-haiku-5'), model('claude-opus-5-6'), model('claude-sonnet-5-6'), model('claude-opus-4-8')])
    expect(ids(list, null)).toEqual(['claude-opus-5-6', 'claude-sonnet-5-6', 'claude-haiku-5'])
    expect(ids(list, EARLIER_MODELS)).toEqual(['claude-opus-5-5', 'claude-opus-4-8'])
    expect(list.at(-1)!.group).toBe(EARLIER_MODELS)
  })

  it('treats a GPT number as one generation, and keeps the order inside it', () => {
    const list = modelsByGeneration('codex', [model('gpt-5.6'), model('gpt-6-sol'), model('gpt-6-luna')])
    expect(ids(list, null)).toEqual(['gpt-6-sol', 'gpt-6-luna'])
    expect(ids(list, EARLIER_MODELS)).toEqual(['gpt-5.6'])
  })

  it('never calls a model earlier when its version cannot be read', () => {
    expect(ids(modelsByGeneration('claude', [model('opus', 'Opus'), model('claude-opus-5-6')]), EARLIER_MODELS)).toEqual([])
    const open = [model('go/deepseek-v4', 'DeepSeek V4', 'Go'), model('zen/x', 'X', 'Zen')]
    expect(modelsByGeneration('opencode', open)).toEqual(open)
  })
})
