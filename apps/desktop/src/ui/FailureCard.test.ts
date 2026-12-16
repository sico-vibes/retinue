import { describe, expect, it } from 'vitest'
import { ceoChoice, whatRetinueDid, type CeoHealth } from './FailureCard'

const health = (healthy: boolean, reasons: string[], alternative: CeoHealth['alternative']): CeoHealth => ({ ceo: { name: 'Rio', provider: 'codex', healthy, reasons }, alternative })

describe('the failure card', () => {
  it('asks the CEO as today when the CEO is healthy or the daemon cannot say', () => {
    expect(ceoChoice(null, 'Codex')).toEqual({ label: 'Ask the CEO' })
    expect(ceoChoice(health(true, [], null), 'Codex')).toEqual({ label: 'Ask the CEO' })
  })

  it('says why the conversation runs elsewhere when the CEO runs on the failing agent, and leaves the choice to the daemon', () => {
    const choice = ceoChoice(health(false, ['same_provider'], { runtimeId: 'runtime-opencode', label: 'OpenCode' }), 'Codex')
    expect(choice.label).toBe('Ask the CEO')
    expect(choice).not.toHaveProperty('runtimeId')
    expect(choice.hint).toContain('Rio runs on Codex, which is failing')
    expect(choice.fallback).toBeUndefined()
  })

  it("opens the CEO's own conversation when no agent is ready, naming the reason", () => {
    const choice = ceoChoice(health(false, ['signed_out'], null), 'Codex')
    expect(choice).toMatchObject({ label: "Open the CEO's conversation", fallback: true })
    expect(choice.hint).toContain('is signed out of Codex')
  })

  it('lets the daemon look for another model when only the model is paused', () => {
    expect(ceoChoice(health(false, ['model_paused'], null), 'Codex').fallback).toBeUndefined()
  })

  it('says what Retinue did from the turn row, and nothing when the row says nothing', () => {
    expect(whatRetinueDid({})).toEqual([])
    expect(whatRetinueDid({ retryDecision: { decision: 'decline', reason: 'max_attempts' }, delivery: 'acknowledged' })).toEqual([
      'It did not try again: it already tried the most times allowed.',
      'The employee received your message.',
    ])
    expect(whatRetinueDid({ recoveryHandled: true, retryDecision: { decision: 'retry' }, attempt: 1 })).toEqual(['It is trying again on its own.', 'It scheduled try 2.'])
    expect(whatRetinueDid({ retryDecision: { decision: 'decline', reason: 'unheard-of' } })).toEqual(['It did not try again: trying again would not help.'])
  })
})
