// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'

const { toast } = vi.hoisted(() => ({ toast: vi.fn() }))
vi.mock('./parts/toast', async (original) => ({ ...await original<typeof import('./parts/toast')>(), toast }))
import { RichChart } from './RichChart'
import { chartSvg } from './chartPicture'
import type { ChartSpec } from './richData'

const spec = { kind: 'bar', title: 'Tickets', unit: null, caption: null, truncated: false, categories: ['Mon', 'Tue'], series: [{ name: 'Opened', values: [4, 7] }, { name: 'Closed', values: [3, 9] }] } as unknown as ChartSpec
let host: HTMLDivElement, root: Root
beforeEach(() => { (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true; host = document.body.appendChild(document.createElement('div')); root = createRoot(host); toast.mockClear() })
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals() })
const draw = (embedded = false) => act(async () => root.render(<RichChart spec={spec} label="Tickets" embedded={embedded} />))
const named = (name: string, on: ParentNode = document) => on.querySelector<HTMLButtonElement>(`[aria-label="${name}"]`)
const worded = (words: string) => [...document.querySelectorAll('button')].find((button) => button.textContent === words)

it('opens the same chart large, and closes from its button and from Escape', async () => {
  await draw()
  await act(async () => named('Open the chart large')!.click())
  const dialog = document.querySelector('.chart-dialog')!
  expect([...dialog.querySelectorAll('.rich-legend li')].map((item) => item.textContent)).toEqual(['Opened', 'Closed'])
  expect(dialog.querySelectorAll('.rich-mark')).toHaveLength(4)
  expect(named('Open the chart large', dialog)).toBeNull()
  await act(async () => named('Close chart', dialog)!.click())
  expect(document.querySelector('.chart-dialog')).toBeNull()
  await act(async () => named('Open the chart large')!.click())
  await act(async () => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })) })
  expect(document.querySelector('.chart-dialog')).toBeNull()
})

it('writes the picture as a stand-alone sheet: title, series names and the marks with their colours', async () => {
  await draw()
  const { markup, width, height } = chartSvg(host.querySelector('svg:has(.rich-mark)') as SVGSVGElement, { title: spec.title, series: ['Opened', 'Closed'] })
  const sheet = new DOMParser().parseFromString(markup, 'image/svg+xml').documentElement
  expect(sheet.textContent).toContain('Tickets')
  expect(sheet.textContent).toContain('Closed')
  expect(sheet.querySelectorAll('path')).toHaveLength(4)
  expect(sheet.querySelector('path')!.getAttribute('style')).toContain('fill:')
  expect(sheet.querySelector('.rich-hit')).toBeNull()
  expect(width).toBe(1280)
  expect(height).toBeGreaterThan(504)
})

it('says when the picture could not be copied, and shows no tools on a chart inside something else', async () => {
  vi.stubGlobal('ClipboardItem', class { constructor() { throw new Error('no clipboard') } })
  await draw()
  await act(async () => { worded('Copy picture')!.click(); await Promise.resolve() })
  await vi.waitFor(() => expect(toast).toHaveBeenCalledWith('This chart could not be copied as a picture.', { tone: 'danger' }))
  await draw(true)
  expect(worded('Copy picture')).toBeUndefined()
  expect(named('Open the chart large')).toBeNull()
})
