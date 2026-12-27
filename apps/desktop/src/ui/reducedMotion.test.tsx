// @vitest-environment happy-dom
// Settings > Appearance > Motion: Reduced promises "Movement stops". Stylesheets keep that promise through
// motionPrefs.css; everything a script moves must ask ui/reducedMotion.ts (24 December 2026: characters, dialogs, the
// outline and smooth scrolling asked only the operating system, so they kept moving).
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { readdirSync, readFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { afterEach, describe, expect, it, vi } from 'vitest'

const src = join(process.cwd(), 'src')
// Every script of the app; the preview's own pages are not part of it.
const HELPER = 'ui/reducedMotion.ts'
const files = (dir: string): string[] => readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
  const path = join(dir, entry.name)
  if (entry.isDirectory()) return files(path)
  return /\.tsx?$/.test(entry.name) && !/\.test\.tsx?$/.test(entry.name) ? [relative(src, path).replaceAll('\\', '/')] : []
})
const holding = (pattern: RegExp) => files(src).filter((path) => path !== HELPER && !path.startsWith('preview') && pattern.test(readFileSync(join(src, path), 'utf8')))

/** A window whose system does not ask for less motion, so only Retinue's own choice can stop anything. */
const lively = () => vi.stubGlobal('matchMedia', vi.fn((media: string) => ({ matches: false, media, addEventListener: vi.fn(), removeEventListener: vi.fn() })))
const idle = () => undefined
const choose = (motion: string) => { document.documentElement.dataset.motion = motion }

afterEach(() => { delete document.documentElement.dataset.motion; vi.unstubAllGlobals(); vi.restoreAllMocks(); document.body.replaceChildren() })

describe('one answer to whether a script may move something', () => {
  it('leaves the system question to the one helper', () => {
    expect(holding(/prefers-reduced-motion/)).toEqual([])
  })
  it('scrolls smoothly only through the helper', () => {
    expect(holding(/behavior:\s*['"]smooth['"]/)).toEqual([])
  })
  it('hears Retinue’s own choice as well as the system’s, and says when either changes', async () => {
    const { onReducedMotionChange, reducedMotion, scrollMotion } = await import('./reducedMotion')
    let system = false
    const heard = new Set<() => void>()
    vi.stubGlobal('matchMedia', () => ({ get matches() { return system }, addEventListener: (_: string, listener: () => void) => heard.add(listener), removeEventListener: (_: string, listener: () => void) => heard.delete(listener) }))
    const changed = vi.fn()
    const stop = onReducedMotionChange(changed)
    expect([reducedMotion(), scrollMotion()]).toEqual([false, 'smooth'])
    choose('reduced')
    expect([reducedMotion(), scrollMotion()]).toEqual([true, 'auto'])
    await vi.waitFor(() => expect(changed).toHaveBeenCalledTimes(1))
    choose('fast')
    expect(reducedMotion()).toBe(false)
    await vi.waitFor(() => expect(changed).toHaveBeenCalledTimes(2))
    system = true
    for (const listener of heard) listener()
    expect(reducedMotion()).toBe(true)
    expect(changed).toHaveBeenCalledTimes(3)
    stop()
    expect(heard.size).toBe(0)
    choose('reduced')
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(changed).toHaveBeenCalledTimes(3)
  })
})

describe('Motion: Reduced in Retinue, with the system asking for nothing', () => {
  const mount = async (node: React.ReactNode) => {
    vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
    const host = document.body.appendChild(document.createElement('div')), root = createRoot(host)
    await act(async () => { root.render(node) })
    return { host, done: () => act(async () => { root.unmount() }) }
  }

  it('stops the effort meter’s sparks, also when it is chosen while they are on screen', async () => {
    lively(); choose('default')
    const { SessionEffortMeter } = await import('./SessionEffortMeter')
    const context = new Proxy({}, { get: (target: Record<string, unknown>, key: string) => target[key] ?? (() => ({ addColorStop: () => undefined })), set: (target, key: string, value) => { target[key] = value; return true } })
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(context as never)
    let next = 0
    const waiting = new Map<number, FrameRequestCallback>()
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation((callback) => { waiting.set(++next, callback); return next })
    vi.spyOn(window, 'cancelAnimationFrame').mockImplementation((id) => { waiting.delete(id) })
    const view = await mount(<SessionEffortMeter trackRef={{ current: null }} style="claude" count={4} position={1} recommendedIndex={1} top={false} dragging={false} settling={false} valueText="Low" disabled={false} onPointerDown={idle} onPointerMove={idle} onPointerUp={idle} onPointerCancel={idle} onLostPointerCapture={idle} onKeyDown={idle} onKeyUp={idle} />)
    expect(waiting.size).toBe(1)
    choose('reduced')
    await vi.waitFor(() => expect(waiting.size).toBe(0))
    choose('default')
    await vi.waitFor(() => expect(waiting.size).toBe(1))
    await view.done()
  })

  it('changes a dialog at once instead of moving its parts', async () => {
    lively(); choose('reduced')
    const { ConfirmDialog } = await import('./ConfirmDialog')
    const animate = vi.fn()
    vi.stubGlobal('Animation', class {})
    Object.defineProperty(HTMLElement.prototype, 'animate', { configurable: true, value: animate })
    vi.spyOn(HTMLButtonElement.prototype, 'setPointerCapture').mockImplementation(() => undefined)
    vi.useFakeTimers()
    try {
      const view = await mount(<ConfirmDialog title="Delete conversation?" body="Gone." confirmLabel="Delete" cancelLabel="Cancel" holdToConfirm onConfirm={() => undefined} onCancel={() => undefined} onComplete={() => undefined} successTitle="Conversation deleted" successBody="Removed." />)
      const button = view.host.querySelector<HTMLButtonElement>('.hold-confirm-button')!
      const pointer = (type: string) => { const event = new Event(type, { bubbles: true }); Object.defineProperty(event, 'pointerId', { value: 1 }); return event }
      await act(async () => { button.dispatchEvent(pointer('pointerdown')); await vi.advanceTimersByTimeAsync(1050); button.dispatchEvent(pointer('pointerup')) })
      expect(view.host.textContent).toContain('Conversation deleted')
      expect(animate).not.toHaveBeenCalled()
      await view.done()
    } finally { vi.useRealTimers(); delete (HTMLElement.prototype as { animate?: unknown }).animate }
  })
})
