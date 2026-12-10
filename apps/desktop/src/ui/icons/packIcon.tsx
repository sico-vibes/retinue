import { forwardRef, useContext, useEffect, useSyncExternalStore, type Ref } from 'react'
import type { LucideIcon, LucideProps } from 'lucide-react'
import type { KubaiIconComponent } from 'kubai-icons-react'
import type { Icon as PhosphorIcon } from '@phosphor-icons/react'
import type { TablerIcon } from '@tabler/icons-react'
import { useMotion } from '../motionPrefs'
import { IconPreviewContext, IconRegionContext } from './IconRegion'
import { currentIconPreferences, subscribeIconPreferences } from './iconPackState'
import type { IconPack } from './iconPackIds'

type Alternative = Exclude<IconPack, 'lucide'>
type Glyph =
  | { pack: 'kubai-color' | 'kubai-line'; Icon: KubaiIconComponent }
  | { pack: 'phosphor'; Icon: PhosphorIcon }
  | { pack: 'tabler'; Icon: TablerIcon }

type Lookup = (name: string) => Glyph | undefined
type GlyphMap<T> = Readonly<Record<string, T>>
function lookup<P extends Alternative, T>(pack: P, map: GlyphMap<T>) {
  const glyphs = new Map(Object.entries(map).map(([name, Icon]) => [name, { pack, Icon }] as const))
  return (name: string) => glyphs.get(name)
}

const loaders: Record<Alternative, () => Promise<Lookup>> = {
  'kubai-color': () => import('./kubaiColor.generated').then(({ default: map }) => lookup('kubai-color', map)),
  'kubai-line': () => import('./kubaiLine.generated').then(({ default: map }) => lookup('kubai-line', map)),
  phosphor: () => import('./phosphor.generated').then(({ default: map }) => lookup('phosphor', map)),
  tabler: () => import('./tabler.generated').then(({ default: map }) => lookup('tabler', map)),
}
const packs = new Map<Alternative, Lookup>()
const pending = new Map<Alternative, Promise<void>>()
const listeners = new Set<() => void>()

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => { listeners.delete(listener) }
}

function loadPack(pack: Alternative) {
  if (packs.has(pack) || pending.has(pack)) return
  const request = loaders[pack]().then((loaded) => {
    packs.set(pack, loaded)
    for (const listener of listeners) listener()
  }).catch(() => {
    // A missing chunk leaves the original glyph in place. Selecting the pack again retries.
  }).finally(() => pending.delete(pack))
  pending.set(pack, request)
}

const reducedMotion = () => window.matchMedia?.('(prefers-reduced-motion: reduce)')
function subscribeSystemMotion(listener: () => void) {
  const media = reducedMotion()
  media?.addEventListener('change', listener)
  return () => media?.removeEventListener('change', listener)
}

function KubaiGlyph({ Icon, pack, props, svgRef, stroke, preview }: {
  Icon: KubaiIconComponent; pack: 'kubai-color' | 'kubai-line'; props: LucideProps; svgRef: Ref<SVGSVGElement>; stroke: number; preview: boolean
}) {
  const motion = useMotion()
  const systemReduced = useSyncExternalStore(subscribeSystemMotion, () => reducedMotion()?.matches ?? false, () => false)
  const { color, strokeWidth: _strokeWidth, absoluteStrokeWidth: _absoluteStrokeWidth, ref: _ref, ...svg } = props
  return <Icon {...svg} ref={svgRef} aria-hidden={svg['aria-hidden']} color={color ?? (pack === 'kubai-color' ? 'var(--accent)' : undefined)}
    strokeWidth={stroke} trigger={motion === 'reduced' || systemReduced ? 'none' : preview ? 'hover' : 'auto'} />
}

export function packIcon(name: string, Original: LucideIcon): LucideIcon {
  const lucideClass = `lucide lucide-${(Original.displayName ?? name).replace(/([a-z0-9])([A-Z])/g, '$1-$2').toLowerCase()}`
  const Icon = forwardRef<SVGSVGElement, LucideProps>((props, ref) => {
    const region = useContext(IconRegionContext)
    const preview = useContext(IconPreviewContext)
    const getPack = () => {
      const { nav, content } = currentIconPreferences()
      return preview ?? ((region === 'nav' && nav) || content)
    }
    const pack = useSyncExternalStore(subscribeIconPreferences, getPack, () => preview ?? 'lucide')
    const mapped = useSyncExternalStore(subscribe, () => pack === 'lucide' ? undefined : packs.get(pack)?.(name), () => undefined)
    useEffect(() => { if (pack !== 'lucide') loadPack(pack) }, [pack])

    if (!mapped || props.children || props.dangerouslySetInnerHTML) return <Original {...props} ref={ref} />

    const { className, size = 24, strokeWidth = 2, absoluteStrokeWidth, ...rest } = props
    const pixels = Number(size)
    const stroke = absoluteStrokeWidth && pixels > 0 ? Number(strokeWidth) * 24 / pixels : Number(strokeWidth)
    const svg = { ...rest, size, className: [lucideClass, className].filter(Boolean).join(' '), 'data-icon-pack': mapped.pack }
    if (mapped.pack === 'tabler') return <mapped.Icon {...svg} ref={ref} stroke={Number.isFinite(stroke) ? stroke : undefined} />
    if (mapped.pack === 'phosphor') return <mapped.Icon {...svg} ref={ref} weight="duotone" strokeWidth={strokeWidth} mirrored={name === 'PanelRight'} />
    return <KubaiGlyph Icon={mapped.Icon} pack={mapped.pack} props={svg} svgRef={ref} stroke={Number.isFinite(stroke) ? stroke : 2} preview={preview !== null} />
  })
  Icon.displayName = Original.displayName
  return Icon
}
