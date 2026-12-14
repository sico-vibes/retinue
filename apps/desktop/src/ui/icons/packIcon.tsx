import { forwardRef, useContext, useEffect, useSyncExternalStore, type Ref } from 'react'
import type { LucideIcon, LucideProps } from 'lucide-react'
import type { KubaiIconComponent } from 'kubai-icons-react'
import type { Icon as PhosphorIcon } from '@phosphor-icons/react'
import type { TablerIcon } from '@tabler/icons-react'
import type { ComponentType, SVGProps } from 'react'
import { HugeiconsIcon, type IconSvgElement } from '@hugeicons/react'
import { useMotion } from '../motionPrefs'
import { IconPreviewContext, IconRegionContext } from './IconRegion'
import { currentIconPreferences, subscribeIconPreferences } from './iconPackState'
import type { IconPack } from './iconPackIds'

type Alternative = Exclude<IconPack, 'lucide'>
type Glyph =
  | { pack: 'kubai-color' | 'kubai-line'; Icon: KubaiIconComponent }
  | { pack: 'phosphor'; Icon: PhosphorIcon }
  | { pack: 'tabler'; Icon: TablerIcon }
  | { pack: 'iconoir'; Icon: ComponentType<SVGProps<SVGSVGElement> & { ref?: Ref<SVGSVGElement> }> }
  | { pack: 'hugeicons'; Icon: IconSvgElement }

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
  iconoir: () => import('./iconoir.generated').then(({ default: map }) => lookup('iconoir', map as GlyphMap<ComponentType<SVGProps<SVGSVGElement>>>)),
  hugeicons: () => import('./hugeicons.generated').then(({ default: map }) => lookup('hugeicons', map as unknown as GlyphMap<IconSvgElement>)),
}
// Owner, 14 December 2026: "search for alternative that will dynamically change based on the icon pack". A pack that
// draws no picture for a name asks its nearest sibling before the original: Kubai colour lacks a few basics (check,
// plus, x) that Kubai line draws. Everything else falls back to Lucide, which the generator keeps to a handful.
const FALLBACK: Partial<Record<Alternative, Alternative>> = { 'kubai-color': 'kubai-line' }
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

// Multicolour (owner: "colourful, not only a single colour … mix their colouring"): each icon is inked by what it means,
// so files read blue, danger red, success green, git orange, people violet, messages teal. Hues sit in the middle of
// the range so they hold on dark and light surfaces alike; an unknown name takes one of them by a hash of its name.
const TONES: Array<[RegExp, string]> = [
  [/^(Trash|X|Ban|Alert|CircleAlert|TriangleAlert|ShieldAlert|Siren|CircleX|Delete|Unplug|Flame)/, '#ef6461'],
  [/^(Check|CircleCheck|BadgeCheck|ListChecks|ListTodo|ShieldCheck|Thumbs)/, '#3fbf7f'],
  [/^(Git|Github|Branch)/, '#f0883e'],
  [/^(File|Folder|Book|Notebook|Scroll|Archive|Clipboard|Library)/, '#5b9dff'],
  [/^(User|Users|Bot|IdCard|Contact|Smile|Hand)/, '#a688ff'],
  [/^(Message|Mail|Send|At|Bell|Megaphone|Quote)/, '#2fb9a8'],
  [/^(Search|Eye|Globe|Telescope|Compass|Map|Route|Link|ExternalLink)/, '#3fb6e0'],
  [/^(Star|Zap|Sparkles|Wand|Lightbulb|Sun|Crown|Trophy|PartyPopper)/, '#e9b23f'],
  [/^(Settings|Sliders|Wrench|Cog|Gauge|Cpu|Server|Terminal|SquareTerminal|Code|Braces)/, '#8b95a7'],
]
const PALETTE = ['#5b9dff', '#a688ff', '#2fb9a8', '#e9b23f', '#f0883e', '#3fb6e0']
export function iconTone(name: string): string {
  for (const [pattern, tone] of TONES) if (pattern.test(name)) return tone
  let hash = 0
  for (let index = 0; index < name.length; index++) hash = (hash * 31 + name.charCodeAt(index)) >>> 0
  return PALETTE[hash % PALETTE.length]!
}

function KubaiGlyph({ Icon, pack, props, svgRef, stroke, preview, name }: {
  Icon: KubaiIconComponent; pack: 'kubai-color' | 'kubai-line'; props: LucideProps; svgRef: Ref<SVGSVGElement>; stroke: number; preview: boolean; name: string
}) {
  const inkMode = useSyncExternalStore(subscribeIconPreferences, () => currentIconPreferences().color, () => 'accent' as const)
  const motion = useMotion()
  const systemReduced = useSyncExternalStore(subscribeSystemMotion, () => reducedMotion()?.matches ?? false, () => false)
  const { color, strokeWidth: _strokeWidth, absoluteStrokeWidth: _absoluteStrokeWidth, ref: _ref, ...svg } = props
  const ink = color ?? (pack !== 'kubai-color' || inkMode === 'ink' ? undefined : inkMode === 'multi' ? iconTone(name) : 'var(--accent)')
  return <Icon {...svg} ref={svgRef} aria-hidden={svg['aria-hidden']} color={ink} badgeColor={pack === 'kubai-color' && inkMode === 'multi' ? 'semantic' : undefined}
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
    const sibling = pack === 'lucide' ? undefined : FALLBACK[pack]
    const mapped = useSyncExternalStore(subscribe, () => pack === 'lucide' ? undefined : packs.get(pack)?.(name) ?? (sibling && packs.get(pack) ? packs.get(sibling)?.(name) : undefined), () => undefined)
    useEffect(() => { if (pack !== 'lucide') loadPack(pack); if (sibling) loadPack(sibling) }, [pack, sibling])

    if (!mapped || props.children || props.dangerouslySetInnerHTML) return <Original {...props} ref={ref} />

    const { className, size = 24, strokeWidth = 2, absoluteStrokeWidth, ...rest } = props
    const pixels = Number(size)
    const stroke = absoluteStrokeWidth && pixels > 0 ? Number(strokeWidth) * 24 / pixels : Number(strokeWidth)
    const svg = { ...rest, size, className: [lucideClass, className].filter(Boolean).join(' '), 'data-icon-pack': mapped.pack }
    if (mapped.pack === 'tabler') return <mapped.Icon {...svg} ref={ref} stroke={Number.isFinite(stroke) ? stroke : undefined} />
    if (mapped.pack === 'phosphor') return <mapped.Icon {...svg} ref={ref} weight="duotone" strokeWidth={strokeWidth} mirrored={name === 'PanelRight'} />
    if (mapped.pack === 'iconoir') { const { size: _size, color, ...iconoir } = svg; return <mapped.Icon {...iconoir} ref={ref} width={size} height={size} color={color} strokeWidth={Number.isFinite(stroke) ? stroke * .8 : 1.5} /> }
    if (mapped.pack === 'hugeicons') { const { color, ...huge } = svg; return <HugeiconsIcon {...huge} ref={ref} icon={mapped.Icon} size={size} color={color ?? 'currentColor'} strokeWidth={Number.isFinite(stroke) ? stroke * .8 : 1.5} /> }
    return <KubaiGlyph Icon={mapped.Icon} pack={mapped.pack} props={svg} svgRef={ref} stroke={Number.isFinite(stroke) ? stroke : 2} preview={preview !== null} name={name} />
  })
  Icon.displayName = Original.displayName
  return Icon
}
