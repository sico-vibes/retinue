// The working state in a conversation (owner, 14 November 2026): React Bits'
// Lattice Loader with the arrow pattern. Haze uses square cells (rounded
// rectangles like the rest of Haze); Stone uses round ones.
//
// Owner, 15 November 2026: thinking and doing look different. While a tool runs,
// the words say the step ("Running npm test") with a shimmer. The timer keeps
// counting the whole turn, because the loader stays mounted. Issue #11 (6 December
// 2026): no icon beside the loader; the moving dots already say it is working.
import LatticeLoader from './reactbits/LatticeLoader'
import './reactbits/LatticeLoader.css'
import { useThemeStyle } from '../blob/retinue'
import type { DoingKind } from './doingNow'
import { useThinkingLoaderPool, useThinkingLoaders } from './thinkingPrefs'
import { thinkingLoaderFor, type TurnActivity } from './turnIndicators'
import { ThinkingLoader } from './kits/amicro/thinking-loaders/ThinkingLoaders'
import './workingMark.css'

// Owner, 13 December 2026: "the new thinking loaders don't show up". They were only in the composer's status pill;
// under an installed theme the working line in the conversation wears the same loader in place of the lattice's
// dots, following what the agent is doing or, on Random each prompt, one mark for the whole turn.
export function WorkingMark({ label, timer = true, compact = false, step = null, turnId = null, activity = null }: { label: string; timer?: boolean; compact?: boolean; step?: { kind: DoingKind; label: string } | null; turnId?: string | null; activity?: TurnActivity | null }) {
  const style = useThemeStyle()
  const mode = useThinkingLoaders()
  useThinkingLoaderPool()
  // Owner, 14 December 2026: "I also don't see the loaders still". The working line wears its loader in every look now,
  // not only under an installed theme; the lattice's dots stay as the still fallback when the setting is Off.
  const loader = thinkingLoaderFor(mode, step?.kind ?? activity ?? 'working', turnId)
  return <span className={`working-step${step ? ' is-doing' : ''}${loader ? ' has-loader' : ''}`} data-kind={step?.kind}>
    {loader && <ThinkingLoader key={loader} id={loader} className="working-loader is-swapping" />}
    <LatticeLoader className="working-mark" label={step ? step.label : label} pattern="arrow" grid={3} shape={style === 'stone' ? 'round' : 'square'} cellSize={compact ? 3 : 4} gap={compact ? 1 : 1.5} fontSize={compact ? 12 : 13} showTimer={timer} />
  </span>
}
