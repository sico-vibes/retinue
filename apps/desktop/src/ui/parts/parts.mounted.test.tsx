// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { Button, Segments, Switch, Toasts, byStatus, dismissToast, employeeStatus, toast } from '.'

let host: HTMLDivElement, root: Root
const render = (node: React.ReactNode) => act(async () => { root.render(node) })
beforeEach(() => { (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true; host = document.createElement('div'); document.body.append(host); root = createRoot(host) })
afterEach(async () => { await act(async () => root.unmount()); host.remove(); vi.useRealTimers() })
const sw = () => host.querySelector<HTMLButtonElement>('[role="switch"]')!

describe('Switch', () => {
  it('flips at once, before the save is back', async () => {
    let done!: () => void
    await render(<Switch label="Close to tray" settingKey="window.closeToTray" checked={false} onSave={() => new Promise<void>((resolve) => { done = resolve })} />)
    await act(async () => { sw().click() })
    expect(sw().getAttribute('aria-checked')).toBe('true')
    expect(sw().dataset.state).toBe('saving')
    expect(sw().disabled).toBe(false)
    await act(async () => { done() })
    expect(sw().dataset.state).toBeUndefined()
    expect(sw().dataset.setting).toBe('window.closeToTray')
  })
  it('flips back and says so when the save fails', async () => {
    await render(<Switch label="Sounds" checked onSave={async () => { throw new Error('offline') }} />)
    await act(async () => { sw().click() })
    expect(sw().getAttribute('aria-checked')).toBe('true')
    expect(host.querySelector('[role="alert"]')?.textContent).toBe('Could not save. Try again.')
  })
  it('keeps the keyboard when the save fails', async () => {
    await render(<Switch label="Sounds" checked onSave={async () => { throw new Error('offline') }} />)
    const before = sw()
    act(() => before.focus())
    await act(async () => { before.click() })
    expect(host.querySelector('[role="alert"]')).not.toBeNull()
    expect(sw()).toBe(before)
    expect(document.activeElement).toBe(before)
  })
  it('follows the stored value when it changes elsewhere', async () => {
    await render(<Switch label="Sounds" checked={false} onSave={() => undefined} />)
    await render(<Switch label="Sounds" checked onSave={() => undefined} />)
    expect(sw().getAttribute('aria-checked')).toBe('true')
  })
})

describe('Segments', () => {
  it('moves the choice with the arrow keys and skips a disabled option', async () => {
    const change = vi.fn()
    await render(<Segments label="Range" value="7d" onChange={change} options={[{ value: '7d', label: '7 days' }, { value: '30d', label: '30 days', disabled: true }, { value: 'all', label: 'All' }]} />)
    await act(async () => { host.querySelector('[data-value="7d"]')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true })) })
    expect(change).toHaveBeenCalledWith('all')
    expect(host.querySelectorAll('[tabindex="0"]').length).toBe(1)
  })
})

describe('Button, status and toasts', () => {
  it('keeps its name and cannot be pressed twice while busy', async () => {
    await render(<Button busy>Save</Button>)
    const button = host.querySelector('button')!
    expect([button.disabled, button.getAttribute('aria-busy'), button.textContent]).toEqual([true, 'true', 'Save'])
  })
  it('puts what needs the owner first', () => {
    expect(employeeStatus({ needsYou: true, working: true })).toBe('needs-you')
    expect(employeeStatus({ working: true, limited: true })).toBe('working')
    expect(employeeStatus({ limited: true, queued: true })).toBe('limited')
    expect(['free', 'working', 'needs-you'].map((status) => ({ status })).sort(byStatus((item) => item.status as 'free')).map((item) => item.status)).toEqual(['needs-you', 'working', 'free'])
  })
  it('never lets routine notices push a failure out', async () => {
    await render(<Toasts />)
    const shown: number[] = []
    await act(async () => { shown.push(toast('Could not save the task', { tone: 'danger' })); for (const text of ['One', 'Two', 'Three', 'Four']) shown.push(toast(text)) })
    expect([...host.querySelectorAll('.part-toast')].length).toBe(3)
    expect(host.textContent).toContain('Could not save the task')
    expect(host.textContent).not.toContain('Two')
    await act(async () => { shown.forEach(dismissToast) })
  })
  it('leaves by itself, except a failure', async () => {
    vi.useFakeTimers()
    await render(<Toasts />)
    let bad = 0
    await act(async () => { toast('Saved'); bad = toast('Could not save', { tone: 'danger' }) })
    expect(host.querySelectorAll('.part-toast').length).toBe(2)
    await act(async () => { vi.advanceTimersByTime(6000) })
    expect(host.textContent).toContain('Could not save')
    expect(host.textContent).not.toContain('Saved')
    await act(async () => { dismissToast(bad) })
    expect(host.querySelectorAll('.part-toast').length).toBe(0)
  })
})
