// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it } from 'vitest'
import { CornerStatusCard, type CornerStatusKind } from './CornerStatusCard'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let root: Root | null = null
let host: HTMLDivElement | null = null
afterEach(() => { if (root) act(() => root!.unmount()); root = null; host?.remove(); host = null })

async function mount(kind: CornerStatusKind, props: { selected?: boolean; detail?: string } = {}) {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
  await act(async () => { root!.render(<CornerStatusCard kind={kind} name="Ada" detail={props.detail ?? 'Run the failing tests'} selected={props.selected} />) })
  return host
}

describe('corner status card (prototype)', () => {
  it('spells out each state beside the name, so the badge is never the only name', async () => {
    const labels: Record<CornerStatusKind, string> = { working: 'Working', waiting: 'Waiting for you', done: 'Done', error: 'Error' }
    for (const kind of Object.keys(labels) as CornerStatusKind[]) {
      const view = await mount(kind)
      expect(view.querySelector('.cs-state')?.textContent).toBe(labels[kind])
      expect(view.querySelector('.cs-card')?.getAttribute('aria-label')).toBe(`Ada, ${labels[kind]}`)
      act(() => root!.unmount()); root = null; host?.remove(); host = null
    }
  })

  it('draws the badge and the detail line, and marks a selected card', async () => {
    const view = await mount('done', { selected: true, detail: '2 of 4 tests passed' })
    expect(view.querySelector('.cs-badge svg')).not.toBeNull()
    expect(view.querySelector('.cs-detail')?.textContent).toBe('2 of 4 tests passed')
    expect(view.querySelector('.cs-card')?.classList.contains('cs-selected')).toBe(true)
  })

  it('leaves the detail line out when none is given', async () => {
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    await act(async () => { root!.render(<CornerStatusCard kind="waiting" name="Mira" />) })
    expect(host.querySelector('.cs-detail')).toBeNull()
  })
})
