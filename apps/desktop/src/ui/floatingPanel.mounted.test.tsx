// @vitest-environment happy-dom
import { act, useRef } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { useFloatingPanel } from './floatingPanel'

;(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
let host: HTMLDivElement
let root: Root
afterEach(() => { if (root) act(() => root.unmount()); host?.remove() })

function Panel({ floating, onClose }: { floating: boolean; onClose: () => void }) {
  const toggle = useRef<HTMLButtonElement>(null)
  useFloatingPanel(true, '.panel', toggle, onClose)
  return <><button ref={toggle}>Details</button><p>Outside</p><textarea /><aside className="panel" style={{ position: floating ? 'fixed' : 'static' }}><button>In</button></aside></>
}
const mount = (floating: boolean) => {
  const onClose = vi.fn()
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
  act(() => root.render(<Panel floating={floating} onClose={onClose} />))
  return onClose
}
const esc = () => act(() => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })) })
const press = (target: Element) => act(() => { target.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0 })) })

describe('useFloatingPanel', () => {
  it('closes with Esc and gives the keyboard back to its button, only while it floats', () => {
    const close = mount(true)
    esc()
    expect(close).toHaveBeenCalledOnce()
    expect(document.activeElement?.textContent).toBe('Details')
    act(() => root.unmount()); host.remove()
    const beside = mount(false)
    esc(); press(host.querySelector('p')!)
    expect(beside).not.toHaveBeenCalled()
  })
  it('closes with a click outside, not with a click in it, on its button or in a dialog', () => {
    const close = mount(true)
    press(host.querySelector('.panel button')!)
    press(host.querySelector('button')!)
    const dialog = document.createElement('div'); dialog.setAttribute('role', 'dialog'); document.body.append(dialog)
    press(dialog); dialog.remove()
    expect(close).not.toHaveBeenCalled()
    press(host.querySelector('p')!)
    expect(close).toHaveBeenCalledOnce()
  })
})
