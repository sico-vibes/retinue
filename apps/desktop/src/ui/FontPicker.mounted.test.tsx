// @vitest-environment happy-dom
import { act, useState } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { FontPicker } from './FontPicker'
import { FONT_CATALOGUE } from './fonts'

vi.mock('../tauri', () => ({ previewMode: false }))

;(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
let host: HTMLDivElement
let root: Root
type Loader = () => Promise<{ status: 'ready'; families: string[] }>

const loadFixture = vi.fn(async () => ({ status: 'ready' as const, families: ['Segoe UI', 'Segoe UI', 'Wingdings', 'Inter'] }))

function Harness({ onPick, load = loadFixture }: { onPick: (value: string) => void; load?: Loader }) {
  const [value, setValue] = useState('')
  const [open, setOpen] = useState(false)
  return <FontPicker kind="ui" label="Interface font" value={value} open={open} onOpenChange={setOpen} onPick={(next) => { setValue(next); onPick(next) }} defaultDetail="System font" load={load} />
}

async function mount(onPick: (value: string) => void = vi.fn(), load?: Loader) {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
  await act(async () => root.render(<Harness onPick={onPick} load={load} />))
  return onPick
}
async function open() {
  await act(async () => { host.querySelector<HTMLButtonElement>('[aria-label^="Interface font"]')!.click() })
  await act(async () => { await Promise.resolve() })
}
function search() { return host.querySelector<HTMLInputElement>('.font-search')! }
function names() { return [...host.querySelectorAll('.font-row-name')].map((node) => node.textContent) }
async function typeInto(value: string) {
  const input = search()
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!
  await act(async () => { setter.call(input, value); input.dispatchEvent(new Event('input', { bubbles: true })); await Promise.resolve() })
}
async function press(key: string) {
  await act(async () => { search().dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true })); await Promise.resolve() })
}

beforeEach(() => { loadFixture.mockClear() })
afterEach(() => { if (root) act(() => root.unmount()); host?.remove() })

describe('the font picker', () => {
  it('opens the search field and lists Retinue and installed fonts, deduplicated', async () => {
    await mount()
    expect(loadFixture).not.toHaveBeenCalled()
    expect(host.querySelector('[aria-label="Interface font: default"]')).not.toBeNull()
    await open()
    expect(loadFixture).toHaveBeenCalledTimes(1)
    expect(document.activeElement).toBe(search())
    expect(search().placeholder).toBe('Search fonts…')
    const rows = names()
    expect(rows[0]).toBe('default')
    expect(rows).toContain('Inter')
    expect(rows).toContain('Segoe UI')
    expect(rows.filter((name) => name === 'Inter')).toHaveLength(1)
    expect(host.querySelector('.font-row.selected .font-row-name')?.textContent).toBe('default')
    expect(host.querySelector('.font-group-label')?.textContent).toBe('Retinue')
    expect([...host.querySelectorAll('.font-group-label')].map((node) => node.textContent)).toContain('Installed fonts')
  })

  it('draws a normal name in its own face but a symbol name in the UI font with a sample', async () => {
    await mount(); await open()
    const segoe = [...host.querySelectorAll<HTMLElement>('.font-row')].find((row) => row.querySelector('.font-row-name')?.textContent === 'Segoe UI')!
    expect(segoe.querySelector<HTMLElement>('.font-row-name')!.style.fontFamily).toContain('Segoe UI')
    const wingdings = [...host.querySelectorAll<HTMLElement>('.font-row')].find((row) => row.querySelector('.font-row-name')?.textContent === 'Wingdings')!
    expect(wingdings.querySelector<HTMLElement>('.font-row-name')!.style.fontFamily).toBe('')
    expect(wingdings.querySelector<HTMLElement>('.font-row-sample')!.style.fontFamily).toContain('Wingdings')
  })

  it('searches, and says when nothing matches', async () => {
    await mount(); await open()
    await typeInto('segoe')
    expect(names()).toEqual(['default', 'Segoe UI'])
    await typeInto('missing font')
    expect(names()).toEqual(['default'])
    expect(host.querySelector('.font-list-status')?.textContent).toBe('No fonts match “missing font”.')
  })

  it('moves with the arrow keys, picks with Enter and returns focus to the trigger', async () => {
    const onPick = await mount(); await open()
    await press('ArrowDown')
    await press('Enter')
    expect(onPick).toHaveBeenCalledWith('inter')
    expect(host.querySelector('.font-search')).toBeNull()
    expect(document.activeElement).toBe(host.querySelector('[aria-label^="Interface font"]'))
  })

  it('stores an installed font as its family name', async () => {
    const onPick = await mount(); await open()
    await typeInto('segoe')
    await press('ArrowDown')
    await press('Enter')
    expect(onPick).toHaveBeenCalledWith('Segoe UI')
  })

  it('closes on Escape and returns focus to the trigger', async () => {
    await mount(); await open()
    await press('Escape')
    expect(host.querySelector('.font-search')).toBeNull()
    expect(document.activeElement).toBe(host.querySelector('[aria-label^="Interface font"]'))
  })

  it('renders a page of installed fonts and adds the next page on request', async () => {
    const families = Array.from({ length: 200 }, (_, index) => `Fixture Font ${String(index).padStart(3, '0')}`)
    const load: Loader = async () => ({ status: 'ready', families })
    await mount(vi.fn(), load); await open()
    expect(host.querySelectorAll('.font-row')).toHaveLength(1 + FONT_CATALOGUE.length + 80)
    expect(names()).not.toContain('Fixture Font 199')
    await act(async () => { [...host.querySelectorAll<HTMLButtonElement>('.font-more-row button')][0]!.click(); await Promise.resolve() })
    expect(host.querySelectorAll('.font-row').length).toBeGreaterThan(1 + FONT_CATALOGUE.length + 80)
  })
})
