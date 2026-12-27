// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'

const lanyard = vi.hoisted(() => ({ ready: null as (() => void) | null }))
vi.mock('./reactbits/Lanyard', () => ({ default: ({ onReady }: { onReady?: () => void }) => { lanyard.ready = onReady ?? null; return <div className="rb-lanyard" /> } }))
vi.mock('./MetallicMark', () => ({ canPaintMetal: () => true }))
import { EmployeeBadge } from './EmployeeBadge'

let root: Root
let host: HTMLDivElement
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  // The badge face is drawn on a canvas, which this DOM does not have; pictures "fail" to load at once.
  const context = new Proxy({}, { get: (_target, name) => () => name === 'measureText' ? { width: 10 } : { addColorStop() {} }, set: () => true })
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(context as never)
  vi.spyOn(HTMLCanvasElement.prototype, 'toDataURL').mockReturnValue('data:image/png;base64,AA==')
  vi.stubGlobal('Image', class { onerror: (() => void) | null = null; set src(_value: string) { queueMicrotask(() => this.onerror?.()) } })
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
})
afterEach(() => { act(() => root.unmount()); host.remove(); vi.restoreAllMocks(); vi.unstubAllGlobals() })

it('keeps the flat picture until the 3D badge has drawn, so a start that fails never leaves an empty stage', async () => {
  await act(async () => root.render(<EmployeeBadge photoUrl={null} name="Ada" role="Engineer" colorHex="#3366cc" />))
  await vi.waitFor(() => { if (!host.querySelector('.rb-lanyard')) throw new Error('not loaded') })
  expect(host.querySelector('.employee-badge-still')).not.toBeNull()
  await act(async () => lanyard.ready!())
  expect(host.querySelector('.employee-badge-still')).toBeNull()
  expect(host.querySelector('.rb-lanyard')).not.toBeNull()
})
