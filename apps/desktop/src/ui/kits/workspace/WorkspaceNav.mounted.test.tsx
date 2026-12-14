// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { WORKSPACE_PLACES, WorkspaceNav } from './WorkspaceNav'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
let host: HTMLDivElement | null = null
afterEach(() => { host?.remove(); host = null })

function mount(props: Parameters<typeof WorkspaceNav>[0]) {
  host = document.createElement('div'); document.body.append(host)
  const root = createRoot(host)
  act(() => root.render(<WorkspaceNav {...props} />))
  return host
}

describe('Workspace kit', () => {
  it('lists every place and opens the one clicked', () => {
    const onOpen = vi.fn()
    const view = mount({ active: { tasks: true }, onOpen })
    const buttons = [...view.querySelectorAll<HTMLButtonElement>('.workspace-place')]
    expect(buttons.map((button) => button.querySelector('span')?.textContent)).toEqual(WORKSPACE_PLACES.map((place) => place.label))
    expect(view.querySelector('.workspace-place.is-active')?.textContent).toContain('Tasks')
    expect(buttons.find((button) => button.textContent?.includes('Tasks'))?.getAttribute('aria-pressed')).toBe('true')
    act(() => buttons.find((button) => button.textContent?.includes('Scheduled'))!.click())
    expect(onOpen).toHaveBeenCalledWith('scheduled')
  })

  it('keeps Search usable while the daemon is away, and drops hidden places', () => {
    const view = mount({ active: {}, disabled: true, hidden: ['hire'], onOpen: () => undefined })
    const byLabel = (label: string) => [...view.querySelectorAll<HTMLButtonElement>('.workspace-place')].find((button) => button.textContent?.includes(label))
    expect(byLabel('Search')?.disabled).toBe(false)
    expect(byLabel('Tasks')?.disabled).toBe(true)
    expect(byLabel('Hire an employee')).toBeUndefined()
  })
})
