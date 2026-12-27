import { expect, it } from 'vitest'
import { waitingThere } from './waitingThere'

it('names what waits on another machine, and says nothing for what can be answered here', () => {
  expect(waitingThere([])).toBeNull()
  expect(waitingThere([{ kind: 'command' }])).toBeNull()
  expect(waitingThere([{ kind: 'question' }])).toBe('a question')
  expect(waitingThere([{ kind: 'proposal' }, { kind: 'question' }, { kind: 'proposal' }, { kind: 'command' }])).toBe('a question and 2 proposals')
})
