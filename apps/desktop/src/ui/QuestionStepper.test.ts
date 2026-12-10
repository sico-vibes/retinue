import { describe, expect, it } from 'vitest'
import type { UserQuestion } from '../types'
import { stepperAnswers, stepperCanAsk } from './QuestionStepper'

const scope: UserQuestion = { id: 'q1', header: 'Scope', question: 'How far should this go?', options: [{ label: 'Only the parser' }, { label: 'The whole module' }], multiSelect: false, allowOther: false }
const tests: UserQuestion = { id: 'q2', header: 'Tests', question: 'Should I add tests?', options: [{ label: 'Yes' }, { label: 'No' }], multiSelect: false, allowOther: true }
const notes: UserQuestion = { id: 'q3', header: 'Notes', question: 'Anything else?', options: [], multiSelect: false, allowOther: true }

describe('question stepper', () => {
  it('asks only questions that take one answer', () => {
    expect(stepperCanAsk([scope, tests, notes])).toBe(true)
    expect(stepperCanAsk([scope, { ...tests, multiSelect: true }])).toBe(false)
    expect(stepperCanAsk([{ ...notes, allowOther: false }])).toBe(false)
    expect(stepperCanAsk([])).toBe(false)
  })

  it('sends option labels, the owner’s own words, and nothing for a skipped question', () => {
    expect(stepperAnswers([scope, tests, notes], [1, '  Only for the parser ', null])).toEqual({
      q1: ['The whole module'],
      q2: ['Only for the parser'],
      q3: [],
    })
  })

  it('sends nothing for an index that is not an option or for blank words', () => {
    expect(stepperAnswers([scope, tests], [7, '   '])).toEqual({ q1: [], q2: [] })
  })
})
