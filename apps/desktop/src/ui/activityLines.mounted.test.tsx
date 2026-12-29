// @vitest-environment happy-dom
// The four conversation changes after chatcn (owner, 13 December 2026): step lines, the approval in its
// step, the plan pinned above the composer, and "Thought for N s".
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { ActivitySummaryLine } from './ActivityDetails'
import { ApprovalCard } from './ApprovalCard'
import { groupConversationActivity, type ActivityGroup, type ConversationItem } from './conversation'
import { editSize, formatStepTime, stepMillis, stepParts } from './stepLine'
import { thoughtLabel, thoughtsByTurn } from './thinking'
import { PinnedPlan } from './TurnPlan'
import type { PermissionRequest } from '../types'

vi.mock('../tauri', () => ({ rpc: vi.fn() }))
Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true })

let root: Root | null = null
let host: HTMLDivElement | null = null
afterEach(() => { if (root) act(() => root!.unmount()); host?.remove(); root = null; host = null })
const mount = (node: React.ReactNode) => {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
  act(() => root!.render(node))
  return host
}

const DIFF = '--- a/x.ts\n+++ b/x.ts\n@@ -1,2 +1,3 @@\n-old\n+new\n+more\n same'
const step = (id: string, kind: string, detail: Record<string, unknown>, extra: Record<string, unknown> = {}): ConversationItem => ({
  kind: 'activity', id, activityKind: 'tool', activity: { kind, state: 'completed', detail, ...extra },
})

describe('step lines', () => {
  it('splits a known verb off the title and sets commands and paths in mono', () => {
    expect(stepParts('Ran cargo test')).toEqual({ verb: 'Ran', target: 'cargo test', mono: true })
    expect(stepParts('Edited 3 files')).toEqual({ verb: 'Edited', target: '3 files', mono: false })
    expect(stepParts('Messaged Ada')).toEqual({ verb: 'Messaged', target: 'Ada', mono: false })
    expect(stepParts('Sub-agent: research')).toEqual({ verb: null, target: 'Sub-agent: research', mono: false })
  })

  it('counts a diff without its headers and formats step times', () => {
    expect(editSize({ diff: DIFF })).toEqual({ added: 2, removed: 1 })
    expect(editSize({ additions: 5, deletions: 3 })).toEqual({ added: 5, removed: 3 })
    expect(editSize({})).toBeNull()
    expect(formatStepTime(254)).toBe('254 ms')
    expect(formatStepTime(3_400)).toBe('3.4 s')
    expect(formatStepTime(48_000)).toBe('48 s')
    expect(formatStepTime(125_000)).toBe('2m 05s')
    expect(stepMillis({ startedAt: '2026-12-13T00:00:00.000Z', completedAt: '2026-12-13T00:00:00.210Z' }, false, 0)).toBe(210)
    expect(stepMillis({ startedAt: '2026-12-13T00:00:00.000Z' }, false, 0)).toBeNull()
  })

  it('draws each step as a bold verb, a mono target, the edit size and its time', () => {
    const group = groupConversationActivity([
      step('a', 'Edit', { path: 'src/lib/runs.ts', diff: DIFF }, { startedAt: '2026-12-13T00:00:00.000Z', completedAt: '2026-12-13T00:00:00.210Z' }),
      step('b', 'Bash', { command: 'npm test' }, { startedAt: '2026-12-13T00:00:01.000Z', completedAt: '2026-12-13T00:00:13.000Z' }),
      step('c', 'Read', { path: 'README.md' }),
    ])[0] as ActivityGroup
    const node = mount(<ActivitySummaryLine group={group} />)
    act(() => node.querySelector<HTMLButtonElement>('.activity-summary-toggle')!.click())
    const heads = [...node.querySelectorAll<HTMLElement>('.activity-step-head')]
    const edit = heads.find((head) => head.textContent?.includes('src/lib/runs.ts'))!
    expect(edit.querySelector('.activity-step-verb')?.textContent).toBe('Edited')
    expect(edit.querySelector('.activity-step-target.mono')?.textContent).toBe('src/lib/runs.ts')
    expect(edit.querySelector('.activity-step-size')?.textContent).toBe('+2 −1')
    expect(edit.querySelector('time')?.textContent).toBe('210 ms')
    const command = heads.find((head) => head.textContent?.includes('npm test'))!
    expect(command.querySelector('time')?.textContent).toBe('12 s')
    // A step the agent sent no times for shows none, never a made-up one.
    const read = heads.find((head) => head.textContent?.includes('README.md'))!
    expect(read.querySelector('time')).toBeNull()
  })
})

describe('Thought for N s', () => {
  const messages = [
    { id: 'm1', role: 'thinking', turnId: 't1', content: 'First idea.', createdAt: '2026-12-13T00:00:00.000Z', updatedAt: '2026-12-13T00:00:05.000Z' },
    { id: 'm2', role: 'thinking', turnId: 't1', content: 'Second idea. The fix is here.', createdAt: '2026-12-13T00:00:06.000Z', updatedAt: '2026-12-13T00:00:12.000Z' },
  ]

  it('measures a turn’s thinking from its first thought to its last', () => {
    const thought = thoughtsByTurn({ messages } as never).get('t1')!
    expect(thought).toMatchObject({ count: 2, seconds: 12, texts: ['First idea.', 'Second idea. The fix is here.'] })
    expect(thoughtLabel(12)).toBe('Thought for 12 s')
    expect(thoughtLabel(125)).toBe('Thought for 2m 05s')
    expect(thoughtLabel(null)).toBe('Thought')
  })

  it('shows a settled turn’s thinking as one line that opens to every thought', () => {
    const group = { ...(groupConversationActivity([step('a', 'Read', { path: 'a.ts' })])[0] as ActivityGroup), turnId: 't1' }
    const thought = thoughtsByTurn({ messages } as never).get('t1')!
    const node = mount(<ActivitySummaryLine group={group} thought={thought} />)
    const toggle = node.querySelector<HTMLButtonElement>('.activity-thought-toggle')!
    expect(toggle.textContent).toContain('Thought for 12 s')
    expect(toggle.getAttribute('aria-expanded')).toBe('false')
    expect(node.textContent).not.toContain('thought 2 times')
    act(() => toggle.click())
    expect([...node.querySelectorAll('.activity-thought-body p')].map((p) => p.textContent)).toEqual(['First idea.', 'Second idea. The fix is here.'])
  })

  it('shows nothing when thinking is hidden', () => {
    const group = groupConversationActivity([step('a', 'Read', { path: 'a.ts' })])[0] as ActivityGroup
    const node = mount(<ActivitySummaryLine group={group} thought={null} />)
    expect(node.querySelector('.activity-thought')).toBeNull()
  })
})

describe('the plan pinned above the composer', () => {
  const plan = { items: [
    { text: 'Read the code', status: 'completed' as const },
    { text: 'Add a cursor', status: 'completed' as const },
    { text: 'Load 20 at a time', status: 'in_progress' as const },
    { text: 'Test it', status: 'pending' as const },
    { text: 'Open a pull request', status: 'pending' as const },
  ] }

  it('shows one cell per step and the current step with its place', () => {
    const node = mount(<PinnedPlan plan={plan} />)
    expect([...node.querySelectorAll('.pinned-plan-cell')].map((cell) => cell.getAttribute('data-status'))).toEqual(['completed', 'completed', 'in_progress', 'pending', 'pending'])
    expect(node.querySelector('.pinned-plan-head')?.textContent).toContain('Current step · 3 of 5')
    expect(node.querySelector('.pinned-plan-step')?.textContent).toBe('Load 20 at a time')
    expect(node.querySelector('.turn-plan')).toBeNull()
    act(() => node.querySelector<HTMLButtonElement>('.pinned-plan-head')!.click())
    expect(node.querySelectorAll('.turn-plan li')).toHaveLength(5)
  })

  it('says when every step is done', () => {
    const node = mount(<PinnedPlan plan={{ items: plan.items.map((item) => ({ ...item, status: 'completed' as const })) }} />)
    expect(node.querySelector('.pinned-plan-head')?.textContent).toContain('All steps done · 5 of 5')
  })
})

describe('an approval drawn as its step', () => {
  const permission = { id: 'p1', sessionId: 's1', title: 'Edit a file', kind: 'edit', choices: ['allow_once', 'deny'], rememberable: true } as PermissionRequest

  it('shows the step’s line and its diff in place, with Deny and Allow', () => {
    const onReply = vi.fn()
    const node = mount(<ApprovalCard permission={permission} focusOnMount={false} onReply={onReply} step={{ title: 'Edited src/lib/runs.ts', diff: DIFF }} />)
    const card = node.querySelector('.permission-card')!
    expect(card.classList.contains('in-step')).toBe(true)
    expect(node.querySelector('.permission-step-line')?.textContent).toContain('Edited src/lib/runs.ts')
    expect(node.querySelector('.permission-step-line .activity-step-size')?.textContent).toBe('+2 −1')
    expect(node.querySelector('.permission-step-diff')?.textContent?.trimEnd()).toBe(DIFF)
    expect([...node.querySelectorAll('.permission-step-diff .diff-added')].map((line) => line.textContent?.trim())).toEqual(['+new', '+more'])
    expect(node.querySelectorAll('.permission-step-diff .diff-removed')).toHaveLength(1)
    // The wider answers wait in the menu beside Allow once (22 December 2026).
    act(() => node.querySelector<HTMLButtonElement>('.permission-actions [aria-haspopup="menu"]')!.click())
    expect(node.querySelector('[role="menu"]')?.textContent).toContain('Always allow')
  })

  it('stays the plain card without a step', () => {
    const node = mount(<ApprovalCard permission={permission} focusOnMount={false} onReply={() => undefined} />)
    expect(node.querySelector('.permission-card')?.classList.contains('in-step')).toBe(false)
    expect(node.querySelector('.permission-step-line')).toBeNull()
  })
})

describe('five size cells for a changed file', () => {
  it('splits five cells by the share of added and removed lines', async () => {
    const { sizeCells } = await import('./ChangeReview')
    expect(sizeCells(0, 0)).toEqual([])
    expect(sizeCells(13, 0)).toEqual(['add', 'add', 'add', 'add', 'add'])
    expect(sizeCells(0, 4)).toEqual(['del', 'del', 'del', 'del', 'del'])
    expect(sizeCells(19, 9)).toEqual(['add', 'add', 'add', 'del', 'del'])
    // A small side still gets a cell, and a mixed change never fills all five with one colour.
    expect(sizeCells(1, 99)).toEqual(['add', 'del', 'del', 'del', 'del'])
    expect(sizeCells(99, 1)).toEqual(['add', 'add', 'add', 'add', 'del'])
  })
})
