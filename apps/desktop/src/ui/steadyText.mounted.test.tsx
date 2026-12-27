// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { nextReveal, useSteadyText } from './steadyText'

;(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
let host: HTMLDivElement
let root: Root
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals() })
function Line({ text, live }: { text: string; live: boolean }) { return <p>{useSteadyText(text, live)}</p> }
const show = (text: string, live = true) => act(() => root.render(<Line text={text} live={live} />))
const mount = (text: string, live = true) => { host = document.createElement('div'); document.body.append(host); root = createRoot(host); show(text, live) }
const words = (count: number) => Array.from({ length: count }, (_, index) => `word${index}`).join(' ')

describe('steady reply text', () => {
  it('ends every step at a word and shows a short tail at once', () => {
    mount('')
    const text = words(80)
    let at = 0
    while (at < text.length) { const next = nextReveal(at, text); expect(next).toBeGreaterThan(at); expect(next === text.length || /\s/.test(text[next]!)).toBe(true); at = next }
    expect(nextReveal(text.length - 10, text)).toBe(text.length)
  })
  it('paces a lump, catches up, and never holds a finished or rewritten reply', async () => {
    vi.stubGlobal('matchMedia', () => ({ matches: false }))
    const start = words(3)
    mount(start)
    expect(host.textContent).toBe(start)
    const longer = words(120)
    show(longer)
    expect(host.textContent!.length).toBeLessThan(longer.length)
    expect(longer.startsWith(host.textContent!)).toBe(true)
    for (let turn = 0; turn < 200 && host.textContent !== longer; turn += 1) await act(async () => { await new Promise((resolve) => setTimeout(resolve, 20)) })
    expect(host.textContent).toBe(longer)
    show(words(300))
    show(words(300), false)
    expect(host.textContent).toBe(words(300))
    show('Something else entirely.')
    expect(host.textContent).toBe('Something else entirely.')
  })
  it('does not buffer under reduced motion', () => {
    vi.stubGlobal('matchMedia', () => ({ matches: true }))
    mount('One')
    show(`One ${words(90)}`)
    expect(host.textContent).toBe(`One ${words(90)}`)
  })
})
