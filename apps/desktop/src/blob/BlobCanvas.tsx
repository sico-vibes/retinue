import { useEffect, useRef, type ReactNode } from 'react'
import { moodWithFileReference, type FileReferenceStage } from './characterState'
import { BlobEngine, hexToRGB, type EngineState } from './blobEngine'
import { drawGreetingScene, GREETING_END_MS, GREETING_REFERENCE } from './greetingScene'
import { DizzyRecoveryDeadline, GreetingLifecycle } from './motion'
import { playCompanionCue, unlockCompanionAudioFromGesture } from './soundCues'
import type { BlobLook } from './look'
import { BitbotCanvas } from './BitbotCanvas'
import { useThemeStyle } from './retinue'
import { resolveArt, type BotArt } from './art/art'
import { PaintedBlob } from './art/PaintedBlob'
import { HazeMark } from './haze/HazeMark'
import { profilePhotoUrl } from './photos'
import { useLookProvider } from './haze/runtimeRegistry'
import { ProviderLogo } from '../ui/providerBrand'
import './photos.css'
import './art/art.css'
import type { ThemeStyle } from '../ui/appearance'

export type { BlobMood } from './characterState'
import type { BlobMood } from './characterState'

export interface BlobCanvasProps {
  color: string
  size?: number
  mood?: BlobMood
  className?: string
  label?: string
  dragRegion?: boolean
  fileStage?: FileReferenceStage
  greeting?: boolean
  /** Small peer avatars: flatter shading, larger eyes and a wandering gaze. */
  mini?: boolean
  /** Follow the cursor with the eyes. Off, the gaze wanders on its own. Default on. */
  track?: boolean
  /** Extra transparent canvas above the logical body, without enlarging its hit or layout box. */
  effectOverscanTop?: number
  decorative?: boolean
  /** The blob's silhouette and face. Omitted, it is the round Retinue mascot. */
  look?: BlobLook | null
  /** Opt in only on the companion surface; main-window avatars stay silent. */
  soundCues?: boolean
  /** Draw in this look whatever the document is wearing (onboarding and the look preview). */
  style?: ThemeStyle
  /** Force an art style, overriding the look and the app look (pickers and previews). */
  art?: BotArt
  /** Show a status dot at the photo's top left (online, working, asking, failed, offline), read from `mood`. */
  presence?: boolean
  onGreetingComplete?: () => void
  onDizzy?: () => void
  onDizzyRecovery?: () => void
}

const STATE_FOR_MOOD: Record<BlobMood, EngineState> = {
  idle: 'idle',
  online: 'online',
  thinking: 'thinking',
  working: 'working',
  tool_activity: 'searching',
  file_activity: 'working',
  file_drop: 'upload',
  file_preparing: 'chewing',
  file_ready: 'fileReady',
  file_sending: 'fileSending',
  file_error: 'fileError',
  permission: 'approval',
  success: 'finished',
  error: 'error',
  offline: 'offline',
  listening: 'listening',
  rate_limited: 'ratelimit',
  sleeping: 'sleeping',
}

export function engineStateFor(mood: BlobMood): EngineState { return STATE_FOR_MOOD[mood] ?? 'idle' }

/** Canvas size in CSS pixels; the greeting uses the 640×150 stage ratio. */
export function blobCanvasSize(size: number, greeting: boolean) {
  return greeting
    ? { width: size * GREETING_REFERENCE.width / 100, height: size * GREETING_REFERENCE.height / 100 }
    : { width: size, height: size }
}

export function blobCanvasGeometry(size: number, greeting: boolean, effectOverscanTop = 0) {
  const logical = blobCanvasSize(size, greeting)
  const overscanTop = greeting ? 0 : Math.max(0, Math.min(size * 1.5, Math.ceil(effectOverscanTop)))
  return { ...logical, logicalWidth: logical.width, logicalHeight: logical.height, overscanTop, canvasHeight: logical.height + overscanTop }
}

const DIZZY_MS = 3300
const SLAP_WINDOW_MS = 1700
const LOVE_HOVER_MS = 1900
const LOVE_COOLDOWN_MS = 6000

/**
 * Retinue character. The same engine renders the companion and every chat
 * avatar, so a blob keeps one face language everywhere. With `greeting`, the
 * canvas plays the companion welcome scene instead.
 */
function ClassicBlobCanvas({ color, size = 52, mood = 'idle', className = '', label = 'Agent', dragRegion = false, fileStage, greeting = false, mini = false, track = true, effectOverscanTop = 0, decorative = false, look = null, soundCues = false, onGreetingComplete, onDizzy, onDizzyRecovery }: BlobCanvasProps) {
  const effectiveMood = moodWithFileReference(mood, fileStage)
  const canvas = useRef<HTMLCanvasElement>(null)
  const frame = useRef<HTMLSpanElement>(null)
  const engineRef = useRef<BlobEngine | null>(null)
  if (!engineRef.current) {
    const engine = new BlobEngine()
    engine.isMini = mini
    engine.bodyColor = hexToRGB(color)
    engine.setLook(look, false)
    engine.setState(engineStateFor(effectiveMood), { force: true, silent: true })
    engineRef.current = engine
  }
  const moodRef = useRef(effectiveMood)
  const scheduleRef = useRef<(() => void) | null>(null)
  const greetingLife = useRef<GreetingLifecycle | null>(null)
  if (!greetingLife.current) greetingLife.current = new GreetingLifecycle()
  const dizzyRecoveryTimer = useRef<DizzyRecoveryDeadline | null>(null)
  if (!dizzyRecoveryTimer.current) dizzyRecoveryTimer.current = new DizzyRecoveryDeadline()
  const dizzyActive = useRef(false)
  const taps = useRef<number[]>([])
  const greetingEnabledRef = useRef(greeting)
  const trackRef = useRef(track)

  useEffect(() => {
    moodRef.current = effectiveMood
    if (!dizzyActive.current) engineRef.current!.setState(engineStateFor(effectiveMood))
    scheduleRef.current?.()
  }, [effectiveMood])

  useEffect(() => {
    engineRef.current!.bodyColor = hexToRGB(color)
    engineRef.current!.isMini = mini
    scheduleRef.current?.()
  }, [color, mini])
  useEffect(() => {
    const engine = engineRef.current!
    trackRef.current = track
    engine.wanders = !track
    if (!track) { engine.lookX = 0; engine.lookY = 0 }
    scheduleRef.current?.()
  }, [track])

  useEffect(() => {
    engineRef.current!.setLook(look)
    scheduleRef.current?.()
  }, [look])

  useEffect(() => {
    const life = greetingLife.current!
    if (greeting) {
      // StrictMode replays effects without a new prop transition. Keep a
      // reduced-motion completion from being restarted and reported twice.
      if (!greetingEnabledRef.current || !life.hasRun) {
        life.begin(performance.now())
        if (soundCues) playCompanionCue('welcome')
      }
    } else {
      life.reset()
    }
    greetingEnabledRef.current = greeting
    scheduleRef.current?.()
  }, [greeting, soundCues])

  const completionRef = useRef(onGreetingComplete)
  useEffect(() => { completionRef.current = onGreetingComplete }, [onGreetingComplete])
  const dizzyRef = useRef({ start: onDizzy, recovery: onDizzyRecovery })
  useEffect(() => { dizzyRef.current = { start: onDizzy, recovery: onDizzyRecovery } }, [onDizzy, onDizzyRecovery])

  useEffect(() => {
    const element = frame.current
    const canvasElement = canvas.current
    const ctx = canvasElement?.getContext('2d')
    if (!element || !canvasElement || !ctx) return
    const engine = engineRef.current!
    const life = greetingLife.current!
    const reduced = window.matchMedia('(prefers-reduced-motion: reduce)')
    const { width, height, canvasHeight, overscanTop } = blobCanvasGeometry(size, greeting, effectOverscanTop)
    const ratio = Math.min(window.devicePixelRatio || 1, 2)
    canvasElement.width = Math.round(width * ratio)
    canvasElement.height = Math.round(canvasHeight * ratio)
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0)
    let animationFrame = 0
    let timer = 0
    let loveTimer = 0
    let lastLove = -Infinity
    let lastFrame = performance.now()
    let disposed = false
    let visible = !document.hidden
    let intersecting = true
    let hovered = false

    const draw = (now: number) => {
      if (disposed || !visible || !intersecting) return
      const dt = Math.max(0, Math.min(0.05, (now - lastFrame) / 1000))
      lastFrame = now
      const motionAllowed = !reduced.matches
      engine.reducedMotion = !motionAllowed
      if (life.finishIfDue(now, !motionAllowed)) completionRef.current?.()

      ctx.clearRect(0, 0, width, canvasHeight)
      if (greeting) {
        drawGreetingScene(ctx, width, height, life.active && motionAllowed ? life.age(now) : GREETING_END_MS, engine.bodyColor)
        if (life.active && motionAllowed) animationFrame = requestAnimationFrame(draw)
        return
      }
      engine.update(dt)
      ctx.save()
      ctx.translate(0, overscanTop)
      engine.draw(ctx, width, height)
      ctx.restore()

      if (!motionAllowed) {
        if (dizzyActive.current || engine.eyeOverride) timer = window.setTimeout(() => draw(performance.now()), 110)
        return
      }
      if (engine.busy || hovered) animationFrame = requestAnimationFrame(draw)
      else timer = window.setTimeout(() => draw(performance.now()), Math.max(16, Math.min(1000, engine.msUntilWake)))
    }

    const schedule = () => {
      if (disposed || !visible || !intersecting) return
      cancelAnimationFrame(animationFrame)
      window.clearTimeout(timer)
      if (reduced.matches) { draw(performance.now()); return }
      animationFrame = requestAnimationFrame(draw)
    }
    scheduleRef.current = schedule

    // Gaze: tanh of the cursor's distance from the character.
    const onWindowPointerMove = (event: PointerEvent) => {
      if (greeting || engine.isMini || !trackRef.current) return
      const rect = element.getBoundingClientRect()
      if (!rect.width) return
      const lookX = Math.tanh((event.clientX - (rect.left + rect.width / 2)) / 260)
      const lookY = -Math.tanh((event.clientY - (rect.top + rect.height / 2)) / 200)
      if (Math.abs(lookX - engine.lookX) < 0.004 && Math.abs(lookY - engine.lookY) < 0.004) return
      engine.lookX = lookX
      engine.lookY = lookY
      schedule()
    }
    const onWindowPointerLeave = () => {
      engine.lookX = 0
      engine.lookY = 0
      schedule()
    }
    const onPointerEnter = () => {
      hovered = true
      if (greeting) return
      if (soundCues) playCompanionCue('hover')
      engine.blink()
      engine.tgEs = 1.08
      window.clearTimeout(loveTimer)
      loveTimer = window.setTimeout(() => {
        const now = performance.now()
        if (!hovered || dizzyActive.current || now - lastLove < LOVE_COOLDOWN_MS) return
        lastLove = now
        engine.triggerEmote('love')
        if (soundCues) playCompanionCue('love')
        schedule()
      }, LOVE_HOVER_MS)
      schedule()
    }
    const onPointerLeave = () => {
      hovered = false
      engine.tgEs = 1
      window.clearTimeout(loveTimer)
      schedule()
    }
    const onPointerDown = () => {
      const now = performance.now()
      if (life.interrupt(now)) completionRef.current?.()
      window.clearTimeout(loveTimer)
      if (dizzyActive.current) { schedule(); return }
      taps.current = taps.current.filter((time) => now - time < SLAP_WINDOW_MS)
      taps.current.push(now)
      const dizzy = taps.current.length >= 3 && !dizzyActive.current
      if (soundCues) {
        const cue = dizzy ? 'dizzy' : 'poke'
        // A persisted opt-in can arrive from another WebView before this one
        // has a gesture-unlocked AudioContext; this real gesture unlocks it.
        if (!playCompanionCue(cue)) void unlockCompanionAudioFromGesture().then((unlocked) => { if (unlocked) playCompanionCue(cue) })
      }
      if (taps.current.length >= 3) {
        taps.current = []
        dizzyActive.current = true
        engine.setState('dizzy')
        dizzyRef.current.start?.()
        dizzyRecoveryTimer.current?.restart(() => {
          if (!dizzyActive.current) return
          dizzyActive.current = false
          engine.setState(engineStateFor(moodRef.current))
          engine.triggerEmote('happy')
          dizzyRef.current.recovery?.()
          scheduleRef.current?.()
        }, DIZZY_MS)
      } else {
        engine.slap()
      }
      schedule()
    }
    window.addEventListener('pointermove', onWindowPointerMove)
    document.documentElement.addEventListener('pointerleave', onWindowPointerLeave)
    element.addEventListener('pointerenter', onPointerEnter)
    element.addEventListener('pointerleave', onPointerLeave)
    element.addEventListener('pointerdown', onPointerDown)
    const observer = new IntersectionObserver(([entry]) => {
      intersecting = entry.isIntersecting
      if (intersecting) schedule()
      else { cancelAnimationFrame(animationFrame); window.clearTimeout(timer) }
    })
    observer.observe(element)
    const visibility = () => {
      visible = !document.hidden
      if (visible) schedule()
      else { cancelAnimationFrame(animationFrame); window.clearTimeout(timer) }
    }
    const motionChange = () => schedule()
    document.addEventListener('visibilitychange', visibility)
    reduced.addEventListener('change', motionChange)
    schedule()

    return () => {
      disposed = true
      // Effect teardown also happens during React StrictMode's development
      // replay and on size changes. Only animation completion or a real
      // pointer interruption may notify the shell state machine.
      scheduleRef.current = null
      cancelAnimationFrame(animationFrame)
      window.clearTimeout(timer)
      window.clearTimeout(loveTimer)
      window.removeEventListener('pointermove', onWindowPointerMove)
      document.documentElement.removeEventListener('pointerleave', onWindowPointerLeave)
      element.removeEventListener('pointerenter', onPointerEnter)
      element.removeEventListener('pointerleave', onPointerLeave)
      element.removeEventListener('pointerdown', onPointerDown)
      document.removeEventListener('visibilitychange', visibility)
      reduced.removeEventListener('change', motionChange)
      observer.disconnect()
    }
  }, [size, greeting, soundCues, effectOverscanTop])

  const { width, height, canvasHeight, overscanTop } = blobCanvasGeometry(size, greeting, effectOverscanTop)
  return <span ref={frame} className={`blob-canvas-frame ${className}`} style={{ width, height, position: 'relative', display: 'inline-block', flex: '0 0 auto', verticalAlign: 'top', overflow: 'visible' }} data-tauri-drag-region={dragRegion ? '' : undefined}>
    <canvas ref={canvas} className="blob-canvas" width={width} height={canvasHeight} style={{ width, height: canvasHeight, position: 'absolute', left: 0, bottom: 0, pointerEvents: 'none' }} role={decorative ? undefined : 'img'} aria-hidden={decorative || undefined} aria-label={decorative ? undefined : `${label}, ${effectiveMood}`} data-effect-overscan-top={overscanTop || undefined} />
  </span>
}

/**
 * A bot's face. The art comes from the look, else the app look, and every
 * renderer takes the same props so one face language covers every surface.
 */
export function BlobCanvas(props: BlobCanvasProps) {
  const documentStyle = useThemeStyle() as string
  const style = props.style ? String(props.style) : documentStyle
  // Every employee is a round profile picture (owner, 9 November 2026), or the
  // blank silhouette until one is chosen. The mascot arts below no longer show.
  return <ProfilePhotoMark {...props} url={profilePhotoUrl(props.look)} />
  // Haze shows no mascot: a logo or a character. An explicit art (the art picker) still draws it.
  if (style === 'haze' && !props.art) return <HazeMark {...props} />
  switch (props.art ?? resolveArt(props.look, style)) {
    case 'robot': return <BitbotCanvas {...props} />
    case 'blob': return <ClassicBlobCanvas {...props} />
    default: return <PaintedBlob {...props} />
  }
}

const RESTING = new Set(['offline', 'sleeping', 'rate_limited'])

export type Presence = 'online' | 'working' | 'asking' | 'failed' | 'limited' | 'offline'
const PRESENCE_WORDS: Record<Presence, string> = { online: 'Online', working: 'Working', asking: 'Waiting for you', failed: 'Failed', limited: 'Usage limit', offline: 'Offline' }
/** The status dot's state for a mood (the companion's mood vocabulary, `characterState.ts`). */
export function presenceFor(mood: BlobMood): Presence {
  switch (mood) {
    case 'thinking': case 'working': case 'tool_activity': case 'file_activity': case 'file_preparing': case 'file_sending': return 'working'
    case 'permission': return 'asking'
    case 'error': case 'file_error': return 'failed'
    case 'rate_limited': return 'limited'
    case 'offline': case 'sleeping': return 'offline'
    default: return 'online'
  }
}

/** A round profile picture in place of the mascot (`blob/photos.ts`). */
const PHOTO_GREETING_MS = 1200

function ProfilePhotoMark({ url, color, size = 24, mood = 'idle', look, label = 'Employee', decorative = false, className = '', dragRegion = false, greeting = false, presence = false, onGreetingComplete }: BlobCanvasProps & { url: string | null }) {
  const provider = useLookProvider(look)
  // A picture has no wave to play: the greeting fades it in and finishes on time,
  // so whoever waits for it (the companion's welcome) is never left waiting.
  const greeted = useRef(onGreetingComplete)
  greeted.current = onGreetingComplete
  useEffect(() => {
    if (!greeting) return
    const timer = window.setTimeout(() => greeted.current?.(), PHOTO_GREETING_MS)
    return () => window.clearTimeout(timer)
  }, [greeting])
  const a11y = decorative ? { 'aria-hidden': true as const } : { role: 'img' as const, 'aria-label': label }
  // The coding agent's logo in a small circle at the bottom right, as Slack and
  // Teams show a status badge; too small to read below 20px, so it is left off.
  const badge = provider && size >= 20 ? Math.max(11, Math.round(size * .34)) : 0
  const state = presence ? presenceFor(mood) : null
  const dot = Math.max(10, Math.round(size * .4))
  return <span className={`profile-photo-mark${RESTING.has(mood) ? ' is-resting' : ''}${greeting ? ' is-greeting' : ''} ${className}`} style={{ width: size, height: size }} data-tauri-drag-region={dragRegion || undefined} {...a11y}>
    <span className={`profile-photo-clip${url ? '' : ' is-blank'}`} style={url ? undefined : { ['--photo-tint' as string]: color }}>
      {url ? <img src={url} alt="" draggable={false} /> : <BlankSilhouette />}
    </span>
    {badge > 0 && provider && <span className="profile-photo-badge" style={{ width: badge, height: badge }} aria-hidden="true"><ProviderLogo provider={provider} size={Math.round(badge * .66)} /></span>}
    {state && <PresenceRing state={state} size={dot} />}
  </span>
}

/**
 * The status at a photo's top left, brought back from the Bloblex blobs' corner badge (owner, 15 November 2026):
 * a coloured disc in a dark ring with a small animation inside. Working bounces three dots, waiting for you shows
 * "!", a failure a cross, a usage limit two pause bars, offline a "z". Below 14px only the disc is drawn.
 */
export function PresenceRing({ state, size }: { state: Presence; size: number }) {
  const inner = size >= 14
  // What moves sits in HTML over the disc, never inside the <svg>: Chromium paints an animated SVG child on the main
  // thread every frame, an HTML one runs on the compositor (14 December 2026).
  const mark = (children: ReactNode) => <span className="presence-ring-glyph"><svg viewBox="0 0 24 24" width={size} height={size}>{children}</svg></span>
  return <span className={`presence-ring is-${state}`} style={{ width: size, height: size }} title={PRESENCE_WORDS[state]} aria-hidden="true">
    <svg viewBox="0 0 24 24" width={size} height={size}>
      <circle className="presence-ring-edge" cx="12" cy="12" r="12" />
      <circle className="presence-ring-disc" cx="12" cy="12" r="9.6" />
    </svg>
    {inner && state === 'working' && <span className="presence-ring-dots">{[0, 1, 2].map((index) => <i key={index} className="presence-ring-dot" style={{ ['--i' as string]: index }} />)}</span>}
    {inner && state === 'asking' && mark(<g className="presence-ring-mark"><path d="M12 6.9v6" /><circle cx="12" cy="16.7" r="1.2" stroke="none" fill="currentColor" /></g>)}
    {inner && state === 'failed' && mark(<g className="presence-ring-mark"><path d="M9 9l6 6M15 9l-6 6" /></g>)}
    {inner && state === 'limited' && mark(<g className="presence-ring-mark"><path d="M10 8.6v6.8M14 8.6v6.8" /></g>)}
    {inner && state === 'offline' && mark(<text className="presence-ring-z" x="12" y="12.6" textAnchor="middle" dominantBaseline="central">z</text>)}
  </span>
}

/** The blank profile picture: a head and shoulders, as Slack and Teams show it. */
function BlankSilhouette() {
  return <svg className="profile-photo-blank" viewBox="0 0 64 64" aria-hidden="true" focusable="false">
    <circle cx="32" cy="26" r="11.5" />
    <path d="M6 70c1.4-16.4 11.6-27 26-27s24.6 10.6 26 27z" />
  </svg>
}
