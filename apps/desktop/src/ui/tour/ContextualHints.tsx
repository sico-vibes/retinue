import { useEffect, useState } from 'react'
import { useThemeStyle } from '../../blob/retinue'
import { useHintSeen } from '../uiPrefs'
import { entityNoun } from '../vocabulary'
import { Hint } from './Hint'
import { anchorSelector } from './useAnchorRect'

/** The hints in the order they win when more than one anchor is on screen. */
export const HINT_PRIORITY = ['approval.first', 'plan.first', 'context.high', 'team.first'] as const
type HintId = typeof HINT_PRIORITY[number]
const ANCHORS: Record<HintId, string> = {
  'approval.first': 'approval',
  'plan.first': '.plan-card',
  'context.high': 'context-ring-high',
  'team.first': '.team-chip',
}

/**
 * Whether an anchor can be seen: inside the window and, for a row in the conversation, inside the list's
 * scrolled area. A hint whose anchor had scrolled away used to hang at the window's top edge, clipped.
 */
export function anchorOnScreen(element: Element | null, viewportHeight = window.innerHeight): boolean {
  if (!element) return false
  const box = element.getBoundingClientRect()
  if (box.width === 0 && box.height === 0) return false
  if (box.bottom <= 0 || box.top >= viewportHeight) return false
  const list = element.closest('.message-list')
  if (!list) return true
  const area = list.getBoundingClientRect()
  return box.bottom > area.top && box.top < area.bottom
}

/** Which anchors are on screen right now, polled twice a second (they come and go with React, and scroll away). */
function usePresence(enabled: boolean): Record<HintId, boolean> {
  const [present, setPresent] = useState<Record<HintId, boolean>>({ 'approval.first': false, 'plan.first': false, 'context.high': false, 'team.first': false })
  useEffect(() => {
    if (!enabled) return
    const check = () => {
      const next = Object.fromEntries(HINT_PRIORITY.map((id) => [id, anchorOnScreen(document.querySelector(anchorSelector(ANCHORS[id])))])) as Record<HintId, boolean>
      setPresent((previous) => HINT_PRIORITY.every((id) => previous[id] === next[id]) ? previous : next)
    }
    check()
    const timer = window.setInterval(check, 500)
    return () => window.clearInterval(timer)
  }, [enabled])
  return present
}

/** True while the guided tour, or the question whether to take it, is on screen: one coach mark at a time. */
function useTourActive(enabled: boolean) {
  const [active, setActive] = useState(true)
  useEffect(() => {
    if (!enabled) { setActive(true); return }
    const check = () => setActive(Boolean(document.querySelector('.coach.modal, .tour-invite')))
    check()
    const timer = window.setInterval(check, 400)
    return () => window.clearInterval(timer)
  }, [enabled])
  return active
}

/**
 * One-time pointers for the moments that matter: the first permission request,
 * the first plan, a nearly full context window and the first bot-to-bot message.
 * One hint at a time (highest priority first), each only when its anchor is on
 * screen, only once, and never over the guided tour. Dismissing marks it seen
 * on this device.
 */
export function ContextualHints({ enabled }: { enabled: boolean }) {
  const noun = entityNoun(useThemeStyle())
  const [approvalSeen, markApproval] = useHintSeen('approval.first')
  const [planSeen, markPlan] = useHintSeen('plan.first')
  const [contextSeen, markContext] = useHintSeen('context.high')
  const [teamSeen, markTeam] = useHintSeen('team.first')
  const seen: Record<HintId, boolean> = { 'approval.first': approvalSeen, 'plan.first': planSeen, 'context.high': contextSeen, 'team.first': teamSeen }
  // Looking for an anchor measures the page twice a second, so it stops for good once every hint has been read.
  const waiting = enabled && HINT_PRIORITY.some((id) => !seen[id])
  const tourActive = useTourActive(waiting)
  const present = usePresence(waiting && !tourActive)
  const active = waiting && !tourActive ? HINT_PRIORITY.find((id) => present[id] && !seen[id]) ?? null : null
  return <>
    <Hint anchor={ANCHORS['approval.first']} when={active === 'approval.first'} seen={approvalSeen} onDismiss={markApproval} placement="top"
      title={`An ${noun} is asking permission`} body="Nothing runs until you choose. With the message box empty, Ctrl+Enter allows it once and Ctrl+Backspace denies it." />
    <Hint anchor={ANCHORS['plan.first']} when={active === 'plan.first'} seen={planSeen} onDismiss={markPlan} placement="top"
      title="This is the plan" body="Read the steps first. Nothing changes until you approve, and you can reply with edits instead." />
    <Hint anchor={ANCHORS['context.high']} when={active === 'context.high'} seen={contextSeen} onDismiss={markContext} placement="top"
      title="Context is getting full" body="Long conversations get slower and cost more. Start a new conversation to keep answers sharp." />
    <Hint anchor={ANCHORS['team.first']} when={active === 'team.first'} seen={teamSeen} onDismiss={markTeam} placement="top"
      title="Employees can work together" body={`This marks a message between ${noun}s. Open it to see what was asked and what came back.`} />
  </>
}
