// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { QuestionCard } from './TeamMessages'
import { QuestionStepper } from './QuestionStepper'

let host: HTMLElement, root: Root
beforeEach(() => { (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true; host = document.body.appendChild(document.createElement('div')); root = createRoot(host) })
afterEach(() => { act(() => root.unmount()); host.remove() })

const options = [{ label: 'Python' }, { label: 'Go' }, { label: 'Rust' }]
const press = (on: Element, key: string, more: KeyboardEventInit = {}) => act(async () => { on.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...more })) })
const show = (questions: object[], onAnswer = vi.fn()) => { act(() => root.render(<QuestionCard request={{ id: 'p1', questions } as never} onAnswer={onAnswer} onDismiss={() => undefined} />)); return onAnswer }

it('picks the answer whose number or letter is pressed', async () => {
  const onAnswer = show([{ id: 'q1', question: 'Which language?', options }])
  const first = host.querySelector('.question-option')!
  expect(document.activeElement).toBe(first)
  await press(first, '9'); await press(first, '2', { ctrlKey: true })
  await press(host.querySelector('input')!, '2')
  expect(onAnswer).not.toHaveBeenCalled()
  await press(first, '2')
  expect(onAnswer).toHaveBeenLastCalledWith({ q1: ['Go'] })
  await press(first, 'c')
  expect(onAnswer).toHaveBeenLastCalledWith({ q1: ['Rust'] })
})

it('answers the question that has the focus when there are several', async () => {
  show([{ id: 'q1', question: 'Which language?', options }, { id: 'q2', question: 'Which database?', options: [{ label: 'Postgres' }, { label: 'SQLite' }] }])
  await press(host.querySelectorAll('.question-block')[1]!.querySelector('.question-option')!, 'b')
  expect([...host.querySelectorAll('.question-option.selected')].map((item) => item.textContent)).toEqual(['BSQLite'])
})

// 24 December 2026 (R2-04): opening another conversation, or Next between two requests, takes the card away, and the
// half-written answer used to go with it.
const type = (input: HTMLInputElement, value: string) => act(async () => { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, value); input.dispatchEvent(new Event('input', { bubbles: true })) })
const card = (id: string, questions: object[], onAnswer: (answers: Record<string, string[]>) => unknown = () => undefined, onDismiss = () => undefined) => act(async () => { root.render(<QuestionCard key={id} request={{ id, questions } as never} onAnswer={onAnswer as never} onDismiss={onDismiss} />) })
const leave = () => act(async () => { root.render(<p />) })
const two = [{ id: 'q1', question: 'Which language?', options }, { id: 'q2', question: 'What should it be called?', options: [] }]
const picked = () => [...host.querySelectorAll('.question-option.selected strong')].map((item) => item.textContent)
const written = () => [...host.querySelectorAll<HTMLInputElement>('.question-other input')].map((item) => item.value)

it('keeps a half-written answer for its own question while the card is away', async () => {
  await card('kept', two)
  await act(async () => { host.querySelectorAll<HTMLButtonElement>('.question-option')[1]!.click() })
  await type(host.querySelectorAll('input')[1]!, 'Ledger, or maybe')
  await leave()
  await card('another', two)
  expect(picked()).toEqual([])
  expect(written()).toEqual(['', ''])
  await card('kept', two)
  expect(picked()).toEqual(['Go'])
  expect(written()).toEqual(['', 'Ledger, or maybe'])
})

it('forgets the draft once the question is answered or dismissed, and keeps it when the answer was refused', async () => {
  const send = () => act(async () => { host.querySelector<HTMLButtonElement>('footer .primary-button')!.click() })
  const fill = async () => { await act(async () => { host.querySelector<HTMLButtonElement>('.question-option')!.click() }); await type(host.querySelectorAll('input')[1]!, 'Ledger') }
  await card('sent', two, () => false)
  await fill(); await send(); await leave()
  await card('sent', two, () => true)
  expect(written()).toEqual(['', 'Ledger'])
  await send(); await leave()
  await card('sent', two)
  expect([picked(), written()]).toEqual([[], ['', '']])
  await fill()
  await act(async () => { host.querySelector<HTMLButtonElement>('.question-dismiss')!.click() }); await leave()
  await card('sent', two)
  expect([picked(), written()]).toEqual([[], ['', '']])
})

it('picks up where the owner was in the one-at-a-time card a theme draws', async () => {
  await import('./kits/designme/decision-prompt/DecisionPrompt')
  const steps = [{ id: 'q1', question: 'Which language?', options }, { id: 'q2', question: 'What should it be called?', options: [], allowOther: true }] as never[]
  const show = (id: string, onAnswer: (answers: Record<string, string[]>) => unknown) => act(async () => { root.render(<QuestionStepper key={id} requestId={id} questions={steps} onAnswer={onAnswer as never} onDismiss={() => undefined} />); await Promise.resolve() })
  const head = () => host.querySelector('.dm-dpx-k')?.textContent
  const field = () => host.querySelector<HTMLInputElement>('.dm-dpx-other')
  const go = () => act(async () => { host.querySelector<HTMLButtonElement>('.dm-dpx-go')!.click(); await new Promise((resolve) => setTimeout(resolve, 0)) })
  const onAnswer = vi.fn().mockResolvedValueOnce(false).mockResolvedValue(true)
  await show('stepped', onAnswer)
  await act(async () => { host.querySelectorAll<HTMLButtonElement>('.dm-dpx-o')[2]!.click() })
  await leave(); await show('stepped', onAnswer)
  expect(host.querySelector('.dm-dpx-o[aria-checked="true"]')?.textContent).toContain('Rust')
  await vi.waitFor(async () => { if (head() !== 'Question 2 of 2') await go(); expect(head()).toBe('Question 2 of 2') })
  await type(field()!, 'Ledger')
  await leave(); await show('stepped', onAnswer)
  expect(head()).toBe('Question 2 of 2')
  expect(field()?.value).toBe('Ledger')
  // Refused: the last question comes back with its words, ready to send again.
  await vi.waitFor(async () => { if (!onAnswer.mock.calls.length) await go(); expect(onAnswer).toHaveBeenCalledTimes(1) })
  await vi.waitFor(() => expect(field()?.value).toBe('Ledger'))
  expect(head()).toBe('Question 2 of 2')
  await vi.waitFor(async () => { if (onAnswer.mock.calls.length < 2) await go(); expect(onAnswer).toHaveBeenCalledTimes(2) })
  expect(onAnswer).toHaveBeenLastCalledWith({ q1: ['Rust'], q2: ['Ledger'] })
  await leave(); await show('stepped', onAnswer)
  expect(head()).toBe('Question 1 of 2')
})

// 25 December 2026 (R2-05): a note typed first used to be lost when an option was then pressed.
it('sends the note typed first together with the choice', async () => {
  const onAnswer = vi.fn()
  await card('note', [{ id: 'q1', question: 'Which language?', options }], onAnswer)
  await type(host.querySelector('input')!, 'but keep the old name')
  await act(async () => { host.querySelectorAll<HTMLButtonElement>('.question-option')[1]!.click() })
  expect(onAnswer).toHaveBeenCalledTimes(1)
  expect(onAnswer).toHaveBeenLastCalledWith({ q1: ['Go', 'but keep the old name'] })
})

it('sends once one question is answered, and says who decides the rest', async () => {
  const onAnswer = vi.fn()
  await card('rest', [{ id: 'q1', question: 'Which language?', options }, { id: 'q2', question: 'Which database?', options: [{ label: 'Postgres' }] }], onAnswer)
  const send = () => host.querySelector<HTMLButtonElement>('footer .primary-button')!
  expect(send().disabled).toBe(true)
  await act(async () => { host.querySelector<HTMLButtonElement>('.question-option')!.click() })
  expect(send().disabled).toBe(false)
  expect(host.querySelector('.question-rest')?.textContent).toBe('The agent decides the rest')
  await act(async () => { send().click() })
  expect(onAnswer).toHaveBeenLastCalledWith({ q1: ['Python'], q2: [] })
})

it('follows the direction of what is written', () => {
  show([{ id: 'q1', question: 'Which language?', options }])
  expect(host.querySelector('input')!.getAttribute('dir')).toBe('auto')
})
