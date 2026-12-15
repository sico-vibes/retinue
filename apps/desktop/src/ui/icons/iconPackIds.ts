export const ICON_PACKS = [
  { id: 'lucide', label: 'Lucide', detail: 'Clean outlines' },
  { id: 'kubai-color', label: 'Kubai colour', detail: 'Accent & motion' },
  { id: 'kubai-line', label: 'Kubai line', detail: 'Animated lines' },
  { id: 'phosphor', label: 'Phosphor', detail: 'Two-tone shading' },
  { id: 'tabler', label: 'Tabler', detail: 'Crisp outlines' },
  { id: 'iconoir', label: 'Iconoir', detail: 'Light, airy lines' },
  { id: 'hugeicons', label: 'Hugeicons', detail: 'Soft rounded strokes' },
] as const

export type IconPack = typeof ICON_PACKS[number]['id']
export const ICON_PACK_KEY = 'appearance.iconPack'
export const ICON_PACK_NAV_KEY = 'appearance.iconPackNav'
export type IconPackKey = typeof ICON_PACK_KEY | typeof ICON_PACK_NAV_KEY

export function isIconPack(value: unknown): value is IconPack {
  return ICON_PACKS.some(({ id }) => id === value)
}

/** How Kubai colour icons are inked (owner, 14 December 2026: "I want the Kubai icons to be colourful, not only a single colour"). */
export const ICON_COLORS = [
  { id: 'accent', label: 'Accent' },
  { id: 'multi', label: 'Multicolour' },
  { id: 'ink', label: 'Text colour' },
] as const
export type IconColor = typeof ICON_COLORS[number]['id']
export const ICON_COLOR_KEY = 'appearance.iconColor'
export function isIconColor(value: unknown): value is IconColor { return ICON_COLORS.some(({ id }) => id === value) }
