// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { expect, it, vi } from 'vitest'
import { FIRST_TASKS, FirstTasks } from './ProjectSuggestions'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

// 23 December 2026: setup ends at a new CEO, so its empty conversation offers a first piece of work. A card only fills the box.
it('offers a new CEO three first tasks and hands over the text, nothing more', () => {
  const host = document.createElement('div'); document.body.append(host)
  const root = createRoot(host); const onPick = vi.fn()
  act(() => root.render(<FirstTasks onPick={onPick} />))
  const cards = [...host.querySelectorAll('button')]
  expect(cards.map((card) => card.textContent)).toEqual(['Start on a project', 'Plan a small team', 'Fix one thing'])
  act(() => cards[1]!.click())
  expect(onPick.mock.calls).toEqual([[FIRST_TASKS[1].prompt]])
  act(() => root.unmount()); host.remove()
})
