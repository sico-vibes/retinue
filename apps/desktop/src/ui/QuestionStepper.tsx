// The question card under an installed theme (owner, 10 December 2026): designme.dev's Decision prompt (MIT,
// ui/kits/designme/decision-prompt), one question at a time, number keys to pick and Enter to go on. Haze and Stone keep
// the lettered card in TeamMessages. It is used only when every question takes one answer; a multi-select question keeps
// the lettered card, because the prompt picks one tile per question. A skipped question sends no answer for it, which the
// daemon leaves out of the reply ("the agent decides"), and words typed in the field are sent as the answer.
import { lazy, Suspense, useState } from 'react'
import type { UserQuestion } from '../types'
import type { DecisionAnswer } from './kits/designme/decision-prompt/DecisionPrompt'
import './questionStepper.css'
import './designmeScope.css'

const DecisionPrompt = lazy(() => import('./kits/designme/decision-prompt/DecisionPrompt').then((module) => ({ default: module.DecisionPrompt })))

/** Every question takes one answer, so the one-tile-per-question prompt can ask it. */
export function stepperCanAsk(questions: readonly UserQuestion[]): boolean {
  return questions.length > 0 && questions.every((question) => !question.multiSelect && (question.options.length > 0 || question.allowOther !== false))
}

/** The prompt's answers as `permission.reply` takes them: option labels, or the owner's own words, by question id. */
export function stepperAnswers(questions: readonly UserQuestion[], answers: readonly DecisionAnswer[]): Record<string, string[]> {
  return Object.fromEntries(questions.map((question, index) => {
    const answer = answers[index]
    const text = typeof answer === 'string' ? answer.trim() : typeof answer === 'number' ? question.options[answer]?.label ?? '' : ''
    return [question.id, text ? [text] : []]
  }))
}

/** A short name for a question in the summary: its header, else its first words. */
function summaryLabel(question: UserQuestion): string {
  const header = question.header?.trim()
  if (header && header !== question.question && header.length <= 16) return header
  const words = question.question.trim().split(/\s+/).slice(0, 2).join(' ')
  return words.length > 16 ? words.slice(0, 15) + '…' : words
}

export function QuestionStepper({ questions, title, agentName, onAnswer, onDismiss }: {
  questions: readonly UserQuestion[]
  title?: string
  agentName?: string
  onAnswer: (answers: Record<string, string[]>) => Promise<unknown> | void
  onDismiss: () => void
}) {
  // A failed send draws the prompt again from the first question, so the owner can answer once more.
  const [attempt, setAttempt] = useState(0)
  const complete = async (answers: DecisionAnswer[]) => {
    let sent: unknown = false
    try { sent = await onAnswer(stepperAnswers(questions, answers)) } catch { sent = false }
    // (App's handler reports a failure as false; a handler that returns nothing has sent it)
    if (sent === false) setAttempt((value) => value + 1)
  }
  return <div className="question-stepper dm-retinue" data-question-stepper="" data-style="studio">
    <Suspense fallback={null}>
      <DecisionPrompt
        key={attempt}
        label={title ?? 'Question'}
        questions={questions.map((question) => ({
          question: question.question,
          label: summaryLabel(question),
          allowOther: question.allowOther !== false,
          options: question.options.map((option) => ({ label: option.label, description: option.description })),
        }))}
        skippedLabel={agentName ? `${agentName} decides` : 'Agent decides'}
        startLabel={agentName ? `Sending your answers to ${agentName}` : 'Sending your answers'}
        onComplete={(answers) => void complete(answers)}
        onDismiss={onDismiss}
      />
    </Suspense>
  </div>
}
