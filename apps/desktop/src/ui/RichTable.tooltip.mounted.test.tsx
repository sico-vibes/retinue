// @vitest-environment happy-dom
// A table cell the column has to cut shows its whole value on hover or focus;
// a cell that fits shows no tooltip and takes no tab stop.
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { RichTable } from './RichTable'
import type { DataTable } from './richData'

const LONG = 'The whole value of a cell that the column has to cut off'
const SHORT = 'Ada'
// happy-dom has no layout: a cell reports the width of its own text as
// scrollWidth and the column's width as clientWidth.
let column = 200
const textWidth = (element: Element) => (element.textContent ?? '').length * 8

let root: Root | null = null
let host: HTMLDivElement | null = null

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  column = 200
  vi.spyOn(Element.prototype, 'scrollWidth', 'get').mockImplementation(function (this: Element) {
    return this.classList?.contains('rich-cell') ? textWidth(this) : 0
  })
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockImplementation(function (this: HTMLElement) {
    return this.classList?.contains('rich-cell') ? column : 0
  })
})

afterEach(() => {
  if (root) act(() => root?.unmount())
  root = null
  host?.remove()
  host = null
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

const table: DataTable = {
  columns: [{ key: 'name', label: 'Name', kind: 'text' }, { key: 'note', label: 'Note', kind: 'text' }],
  rows: [[SHORT, LONG]],
  truncated: false,
}

function mount(data: DataTable = table) {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  act(() => root?.render(<RichTable table={data} label="Team" />))
}

const cellWith = (value: string) => [...host!.querySelectorAll<HTMLDivElement>('.rich-cell')].find((cell) => cell.textContent === value)!
const bubble = () => document.querySelector<HTMLElement>('.tip-bubble')

describe('rich table cell tooltip', () => {
  it('shows the whole value on hover when the cell is cut, and nothing when it fits', async () => {
    mount()
    const long = cellWith(LONG)
    const short = cellWith(SHORT)
    expect(long.closest('.rich-cell-tip')).not.toBeNull()
    expect(short.closest('.tip')).toBeNull()
    expect(short.getAttribute('tabindex')).toBeNull()

    await act(async () => { long.dispatchEvent(new MouseEvent('mouseover', { bubbles: true, relatedTarget: null })); await Promise.resolve() })
    const tip = bubble()!
    expect(tip.getAttribute('data-open')).toBe('true')
    expect(tip.textContent).toBe(LONG)
    expect(tip.classList.contains('tip-wide')).toBe(true)
  })

  it('opens the whole value on keyboard focus, because only a cut cell is focusable', async () => {
    mount()
    const long = cellWith(LONG)
    expect(long.getAttribute('tabindex')).toBe('0')
    await act(async () => { long.dispatchEvent(new FocusEvent('focusin', { bubbles: true })); await Promise.resolve() })
    expect(bubble()?.getAttribute('data-open')).toBe('true')
    expect(bubble()?.textContent).toBe(LONG)
  })

  it('re-measures on resize, so a cell that is cut after the column narrows gains the tooltip', () => {
    const narrow: DataTable = { columns: [{ key: 'name', label: 'Name', kind: 'text' }], rows: [['Grey']], truncated: false }
    mount(narrow)
    expect(cellWith('Grey').closest('.tip')).toBeNull()
    column = 20
    act(() => { window.dispatchEvent(new Event('resize')) })
    expect(cellWith('Grey').closest('.rich-cell-tip')).not.toBeNull()
    expect(bubble()?.textContent).toBe('Grey')
  })
})
