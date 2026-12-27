// @vitest-environment happy-dom
import { act, createRef } from 'react'
import { createRoot } from 'react-dom/client'
import { Bell, PanelRight, X } from 'lucide-react'
import { Bell as OriginalBell } from 'lucide-react-original'
import { expect, it, vi } from 'vitest'
import { IconRegion } from './IconRegion'
import { ICON_PACK_KEY, ICON_PACK_NAV_KEY } from './iconPackIds'
import { hydrateIconPack } from './iconPackState'
import { iconIsControl, iconTone, packIcon } from './packIcon'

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

it('borrows from Kubai line where Kubai colour draws nothing, and draws the two new packs', async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  const host = document.createElement('div')
  const root = createRoot(host)
  try {
    hydrateIconPack(ICON_PACK_KEY, 'kubai-color')
    await act(async () => root.render(<><X aria-label="Close" /><Bell aria-label="Bell" /></>))
    await act(async () => vi.dynamicImportSettled())
    // Kubai colour has no plain x (14 December 2026); its sibling Kubai line does, so the close button stays in family.
    expect(host.querySelector('svg[aria-label="Close"]')?.getAttribute('data-icon-pack')).toBe('kubai-line')
    expect(host.querySelector('svg[aria-label="Bell"]')?.getAttribute('data-icon-pack')).toBe('kubai-color')
    for (const pack of ['iconoir', 'hugeicons'] as const) {
      await act(async () => hydrateIconPack(ICON_PACK_KEY, pack))
      await act(async () => vi.dynamicImportSettled())
      expect(host.querySelector('svg[aria-label="Bell"]')?.getAttribute('data-icon-pack'), pack).toBe(pack)
    }
  } finally {
    await act(async () => root.unmount())
    hydrateIconPack(ICON_PACK_KEY, undefined)
    vi.unstubAllGlobals()
  }
  // The Hugeicons and Iconoir maps import by name from each package's index, which a test loads whole (thousands of
  // icons); the production build keeps only the icons the map names.
}, 120_000)

it('inks each icon by what it means in Multicolour', () => {
  expect(iconTone('Trash2')).toBe(iconTone('CircleX'))
  expect(iconTone('FileText')).toBe(iconTone('FolderOpen'))
  expect(iconTone('CircleCheck')).not.toBe(iconTone('Trash2'))
  expect(iconTone('GitBranch')).not.toBe(iconTone('FileText'))
  // 22 December 2026 (B-19): controls are never coloured, and there are only four hues.
  for (const name of ['ChevronDown', 'ArrowUp', 'Plus', 'X', 'MoreHorizontal', 'Send']) expect(iconIsControl(name), name).toBe(true)
  for (const name of ['FileText', 'Bot', 'Trash2', 'CircleCheck', 'Settings']) expect(iconIsControl(name), name).toBe(false)
  expect(new Set(['Trash2', 'CircleCheck', 'FileText', 'Bot', 'GitBranch', 'Settings', 'Bell', 'Globe', 'Star', 'Hourglass'].map(iconTone)).size).toBe(4)
  // An unknown name still gets a colour, the same one every time.
  expect(iconTone('Hourglass')).toMatch(/^#[0-9a-f]{6}$/)
  expect(iconTone('Hourglass')).toBe(iconTone('Hourglass'))
})
