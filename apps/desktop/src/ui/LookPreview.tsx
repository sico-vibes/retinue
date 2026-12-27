import { useEffect, useState } from 'react'
import { ArrowUp } from 'lucide-react'
import type { ThemeStyle } from './appearance'
import { LookAvatar, LOOKS } from './looks'
import { ONBOARDING_WALLPAPER } from './wallpaperPresets'
import './lookPicker.css'
import { useReducedMotion } from './reducedMotion'

const ROSTER = ['Atlas', 'Pixel', 'Nova'] as const

/** What sets each look apart, said under its window (owner, 16 November 2026: the preview must show the difference). */
export const LOOK_PREVIEW_CAPTIONS: Record<ThemeStyle, string> = {
  haze: 'Frosted glass over your desktop, with a picture behind your chats.',
  stone: 'Solid, quiet surfaces. Nothing shows through.',
}

/**
 * A miniature app window in one look, on a little desktop. It carries its own colours for both themes (`.sp-window` in
 * lookPicker.css), so it reads the same whatever look the page around it wears; only light or dark follows the page.
 * Haze sits over a preset wallpaper, which also fills its chat; Stone is solid, so nothing behind it shows.
 * `playing` runs the little exchange; a still window shows its end.
 */
export function LookWindow({ look, playing }: { look: ThemeStyle; playing: boolean }) {
  const [phase, setPhase] = useState<0 | 1>(1)
  const still = useReducedMotion()
  useEffect(() => {
    if (!playing || still) { setPhase(1); return }
    const timer = window.setInterval(() => setPhase((now) => now === 0 ? 1 : 0), 2400)
    return () => window.clearInterval(timer)
  }, [playing, still])
  const name = LOOKS.find((item) => item.id === look)?.name ?? look
  const haze = look === 'haze'
  return <div className="sp-scene" data-look={look} aria-hidden="true" style={haze ? { ['--sp-wallpaper' as string]: `url("${ONBOARDING_WALLPAPER.url}")` } : undefined}>
  <div className="sp-window" data-look={look}>
    <div className="sp-titlebar"><i /><i /><i /><span>{name}</span></div>
    <div className="sp-body">
      <aside className="sp-side">
        <span className="sp-label">Your agents</span>
        {ROSTER.map((item, index) => <div key={item} className={`sp-row ${index === 0 ? 'on' : ''}`}>
          <span className="sp-row-avatar"><LookAvatar look={look} size={22} mini mood={index === 0 && phase === 0 ? 'thinking' : 'idle'} /></span><span>{item}</span>
        </div>)}
      </aside>
      <section className="sp-main">
        {haze && <span className="sp-chat-bg" aria-hidden="true" />}
        <div className="sp-bubble user">Fix the failing test in the parser</div>
        <div className="sp-reply">
          <span className="sp-reply-avatar"><LookAvatar look={look} size={34} mood={phase === 0 ? 'thinking' : 'success'} /></span>
          <div className={`sp-bubble bot ${phase === 0 ? 'typing' : 'done'}`}>
            {phase === 0
              ? <span className="sp-dots"><b /><b /><b /></span>
              : <span>Found it. The tokenizer skipped a closing quote, so I fixed it and the suite passes.</span>}
          </div>
        </div>
        <div className="sp-composer"><span>Ask anything</span><b className="sp-send"><ArrowUp size={12} /></b></div>
      </section>
    </div>
  </div>
  </div>
}
