export const ICON_PACKS = [
  { id: 'lucide', label: 'Lucide', detail: 'Clean outlines' },
  { id: 'kubai-color', label: 'Kubai colour', detail: 'Accent & motion' },
  { id: 'kubai-line', label: 'Kubai line', detail: 'Animated lines' },
  { id: 'phosphor', label: 'Phosphor', detail: 'Two-tone shading' },
  { id: 'tabler', label: 'Tabler', detail: 'Crisp outlines' },
] as const

export type IconPack = typeof ICON_PACKS[number]['id']
export const ICON_PACK_KEY = 'appearance.iconPack'
export const ICON_PACK_NAV_KEY = 'appearance.iconPackNav'
export type IconPackKey = typeof ICON_PACK_KEY | typeof ICON_PACK_NAV_KEY

export function isIconPack(value: unknown): value is IconPack {
  return ICON_PACKS.some(({ id }) => id === value)
}
