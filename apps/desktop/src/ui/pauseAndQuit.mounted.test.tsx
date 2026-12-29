// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { PausedBanner } from './PausedBanner'
import { QuitDialog, quitImpactCopy } from './QuitDialog'

vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
let root: Root | null = null
const render = (node: React.ReactNode) => {
  const host = document.createElement('div'); document.body.append(host)
  root = createRoot(host); act(() => root!.render(node)); return host
}
afterEach(() => { act(() => root?.unmount()); root = null; document.body.innerHTML = '' })

describe('the paused banner', () => {
  it('shows only while the task queue is held, says what waits, and offers the way back', async () => {
    expect(render(<PausedBanner schedules tasks={false} onResume={async () => {}} />).textContent).toBe('')
    const onResume = vi.fn(async () => {})
    const host = render(<PausedBanner schedules tasks onResume={onResume} />)
    expect(host.textContent).toContain('Everything is paused')
    await act(async () => host.querySelector('button')!.click())
    expect(onResume).toHaveBeenCalledOnce()
    expect(render(<PausedBanner schedules={false} tasks onResume={onResume} />).textContent).toContain('Tasks are paused')
  })
})

describe('quitting while work runs', () => {
  it('says how much stops, and quits only when that is confirmed', async () => {
    const quit = vi.fn(async () => {}), cancel = vi.fn()
    const host = render(<QuitDialog affected={2} onQuit={quit} onCancel={cancel} />)
    expect(document.body.textContent).toContain('2 conversations are running or waiting for you. They stop when Retinue closes.')
    const button = (text: string) => [...(host.ownerDocument.querySelectorAll('button'))].find((item) => item.textContent === text)!
    await act(async () => button('Keep working').click())
    expect(quit).not.toHaveBeenCalled()
    await act(async () => button('Quit').click())
    expect(quit).toHaveBeenCalledOnce()
    expect(quitImpactCopy(1)).toContain('1 conversation is running or waiting for you. It stops')
  })
})
