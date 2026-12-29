// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { ContextualHints, HINT_PRIORITY, anchorOnScreen } from './ContextualHints'
import { markHintSeen, resetHints } from '../uiPrefs'

let root: Root | null = null
let host: HTMLDivElement | null = null
const added: HTMLElement[] = []

function anchor(selectorKind: 'tour' | 'class', value: string, y: number) {
  const element = document.createElement('div')
  if (selectorKind === 'tour') element.dataset.tour = value
  else element.className = value
  element.getBoundingClientRect = () => ({ x: 40, y, width: 200, height: 40, top: y, left: 40, right: 240, bottom: y + 40, toJSON: () => ({}) }) as DOMRect
  document.body.append(element)
  added.push(element)
}
const flush = async (ms = 700) => { await act(async () => { await new Promise((resolve) => setTimeout(resolve, ms)) }) }
const titles = () => [...document.querySelectorAll('.coach.hint .coach-title')].map((node) => node.textContent)

beforeEach(() => { try { localStorage.clear() } catch { /* ignore */ } resetHints() })
afterEach(() => {
  if (root) act(() => root?.unmount())
  host?.remove(); added.splice(0).forEach((element) => element.remove()); document.querySelectorAll('.coach').forEach((node) => node.remove())
  root = null; host = null
})

describe('ContextualHints', () => {
  it('shows only the highest-priority hint when several anchors are on screen, then the next after dismissal', async () => {
    anchor('class', 'plan-card', 120)
    anchor('class', 'team-chip', 320)
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    act(() => root!.render(<ContextualHints enabled />))
    await flush()
    expect(titles()).toEqual(['This is the plan'])
    await act(async () => { document.querySelector<HTMLButtonElement>('.coach.hint button')!.click() })
    await flush()
    expect(titles()).toEqual(['Employees can work together'])
  })

  it('shows nothing when disabled or when the tour is on screen', async () => {
    anchor('class', 'plan-card', 120)
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    act(() => root!.render(<ContextualHints enabled={false} />))
    await flush()
    expect(titles()).toEqual([])
    const tour = document.createElement('div'); tour.className = 'coach modal'; document.body.append(tour); added.push(tour)
    act(() => root!.render(<ContextualHints enabled />))
    await flush()
    expect(titles()).toEqual([])
  })

  it('stops measuring the page once every hint has been read', async () => {
    anchor('class', 'plan-card', 120)
    let measured = 0
    const box = added[0].getBoundingClientRect
    added[0].getBoundingClientRect = () => { measured += 1; return box() }
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    act(() => root!.render(<ContextualHints enabled />))
    await flush()
    expect(measured).toBeGreaterThan(0)
    act(() => HINT_PRIORITY.forEach(markHintSeen))
    measured = 0
    await flush(1200)
    expect(measured).toBe(0)
  })

  it('waits while its anchor is scrolled out of the window', async () => {
    anchor('class', 'team-chip', -200)
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    act(() => root!.render(<ContextualHints enabled />))
    await flush()
    expect(titles()).toEqual([])
  })
})

describe('anchorOnScreen', () => {
  const box = (top: number, height = 40) => ({ x: 0, y: top, width: 200, height, top, left: 0, right: 200, bottom: top + height, toJSON: () => ({}) }) as DOMRect
  it('needs the anchor inside the window and inside the conversation list it scrolls in', () => {
    const list = document.createElement('section'); list.className = 'message-list'
    list.getBoundingClientRect = () => box(100, 500)
    const row = document.createElement('div'); list.append(row); document.body.append(list); added.push(list)
    row.getBoundingClientRect = () => box(300)
    expect(anchorOnScreen(row, 800)).toBe(true)
    row.getBoundingClientRect = () => box(20)
    expect(anchorOnScreen(row, 800)).toBe(false)
    row.getBoundingClientRect = () => box(-80)
    expect(anchorOnScreen(row, 800)).toBe(false)
    expect(anchorOnScreen(null, 800)).toBe(false)
  })
})
