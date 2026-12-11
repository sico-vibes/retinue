// @vitest-environment happy-dom
import { act, createRef } from 'react'
import { createRoot } from 'react-dom/client'
import { Bell, PanelRight, X } from 'lucide-react'
import { Bell as OriginalBell } from 'lucide-react-original'
import { expect, it, vi } from 'vitest'
import { IconRegion } from './IconRegion'
import { ICON_PACK_KEY, ICON_PACK_NAV_KEY } from './iconPackIds'
import { hydrateIconPack } from './iconPackState'
import { packIcon } from './packIcon'

vi.mock('../motionPrefs', () => ({ useMotion: () => 'reduced' }))

it('applies the navigation override and preserves SVG props and the Lucide fallback', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  const host = document.createElement('div')
  const root = createRoot(host)
  const ref = createRef<SVGSVGElement>()
  const Unmapped = packIcon('UnmappedTestIcon', OriginalBell)
  try {
    hydrateIconPack(ICON_PACK_KEY, 'tabler')
    hydrateIconPack(ICON_PACK_NAV_KEY, 'phosphor')
    await act(async () => root.render(<>
      <Bell size={19} strokeWidth={1.5} color="tomato" className="test-class" aria-label="Content bell" ref={ref} />
      <X aria-label="Close" />
      <IconRegion value="nav"><Bell aria-label="Navigation bell" /><PanelRight aria-label="Right panel" /></IconRegion>
      <Unmapped aria-label="Unmapped bell" />
    </>))
    await act(async () => vi.dynamicImportSettled())

    const content = host.querySelector('svg[aria-label="Content bell"]')
    expect(content?.getAttribute('data-icon-pack')).toBe('tabler')
    expect(content?.getAttribute('width')).toBe('19')
    expect(content?.getAttribute('stroke-width')).toBe('1.5')
    expect(content?.getAttribute('stroke')).toBe('tomato')
    expect(content?.classList.contains('test-class')).toBe(true)
    expect(ref.current).toBe(content)
    expect(host.querySelector('svg[aria-label="Close"]')?.getAttribute('data-icon-pack')).toBe('tabler')
    expect(host.querySelector('svg[aria-label="Navigation bell"]')?.getAttribute('data-icon-pack')).toBe('phosphor')
    expect(host.querySelector('svg[aria-label="Right panel"]')?.getAttribute('transform')).toBe('scale(-1, 1)')
    expect(host.querySelector('svg[aria-label="Unmapped bell"].lucide-bell')?.hasAttribute('data-icon-pack')).toBe(false)

    await act(async () => hydrateIconPack(ICON_PACK_NAV_KEY, ''))
    expect(host.querySelector('svg[aria-label="Navigation bell"]')?.getAttribute('data-icon-pack')).toBe('tabler')
  } finally {
    await act(async () => root.unmount())
    hydrateIconPack(ICON_PACK_KEY, undefined)
    hydrateIconPack(ICON_PACK_NAV_KEY, undefined)
    vi.unstubAllGlobals()
  }
})
