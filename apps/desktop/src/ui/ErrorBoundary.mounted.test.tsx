// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ErrorBoundary } from './ErrorBoundary'

vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
let root: Root | null = null
function Broken(): never { throw new Error('cannot read colour of undefined') }
const render = (node: React.ReactNode) => { const host = document.createElement('div'); document.body.append(host); root = createRoot(host); act(() => root!.render(node)); return host }
beforeEach(() => { vi.spyOn(console, 'error').mockImplementation(() => undefined) })
afterEach(() => { act(() => root?.unmount()); root = null; document.body.innerHTML = ''; vi.restoreAllMocks() })

describe('an error while drawing', () => {
  it('shows a screen with Reload instead of a blank window', () => {
    const host = render(<ErrorBoundary><Broken /></ErrorBoundary>)
    expect(host.textContent).toContain('Retinue could not show this window')
    expect(host.textContent).toContain('cannot read colour of undefined')
    expect([...host.querySelectorAll('button')].map((button) => button.textContent)).toEqual(['Reload', 'Copy details'])
  })
  it('replaces only the part that failed when it has something to show instead', () => {
    const host = render(<><p>Before</p><ErrorBoundary fallback={<p>Plain text</p>}><Broken /></ErrorBoundary><p>After</p></>)
    expect(host.textContent).toBe('BeforePlain textAfter')
  })
})
