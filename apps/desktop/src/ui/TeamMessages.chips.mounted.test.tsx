// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { CreatedBotChip, DelegationChip, HandoffDialog, ReplyChip, UsageLimitNotice, backgroundWorkText } from './TeamMessages'
import type { Agent } from '../types'

let root: Root | null = null
let host: HTMLDivElement | null = null

afterEach(() => {
  if (root) act(() => root!.unmount())
  root = null
  host?.remove()
  host = null
})

function mount(node: React.ReactNode) {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
  act(() => root!.render(node))
  return host
}

describe('delegation and reply chips', () => {
  it('opens the conversation between the two employees in one click', async () => {
    const onOpen = vi.fn()
    const view = mount(<DelegationChip peer={null} name="Codex" topic="the header" text="Please review the header spacing." onOpenConversation={onOpen} />)
    const chip = view.querySelector<HTMLButtonElement>('.team-chip')!
    expect(chip.getAttribute('aria-label')).toBe('Messaged Codex about the header. Open the conversation')
    expect(chip.getAttribute('title')).toBe('Please review the header spacing.')
    expect(chip.hasAttribute('aria-expanded')).toBe(false)
    await act(async () => { chip.click() })
    expect(onOpen).toHaveBeenCalledOnce()
  })

  it('opens a relayed reply the same way', async () => {
    const onOpen = vi.fn()
    const view = mount(<ReplyChip from={null} name="Codex" text="Here is the answer." onOpenConversation={onOpen} />)
    await act(async () => { view.querySelector<HTMLButtonElement>('.team-chip')!.click() })
    expect(onOpen).toHaveBeenCalledOnce()
  })

  it('stays disabled when there is no conversation to open', () => {
    const view = mount(<DelegationChip peer={null} name="Codex" />)
    expect(view.querySelector<HTMLButtonElement>('.team-chip')!.disabled).toBe(true)
  })
})

describe('created-bot chip', () => {
  it('shows the new employee by name with its role and opens it', async () => {
    const onOpen = vi.fn()
    const view = mount(<CreatedBotChip agent={null} name="Dex" detail="Engineer · crewspan" onOpen={onOpen} />)
    const chip = view.querySelector<HTMLButtonElement>('.team-chip.created')!
    expect(chip.textContent).toContain('Dex')
    expect(chip.textContent).toContain('Engineer · crewspan')
    expect(chip.getAttribute('aria-label')).toBe('Created employee Dex, Engineer · crewspan. Open Dex')
    await act(async () => { chip.click() })
    expect(onOpen).toHaveBeenCalledOnce()
  })
})

// Wave 13: a usage limit offers to hand the work to a bot on another coding agent.
describe('usage limit handoff', () => {
  const bot = (id: string, name: string, runtimeId: string) => ({ id, name, color: '#82aaff', runtimeId, sortOrder: 0 } as Agent)
  const providers: Record<string, string> = { 'rt-claude': 'claude', 'rt-codex': 'codex' }

  it('keeps a past limit as one quiet line, in the owner\'s own clock', () => {
    const view = mount(<UsageLimitNotice text="Limited." resetAt="2026-10-28T20:47:36.000Z" />)
    expect(view.textContent).toMatch(/^Usage limit reached\. It reset at .+\.$/)
    act(() => root!.render(<UsageLimitNotice text="Limited until 2026-10-28T20:47:36.000Z." />))
    expect(view.textContent).not.toContain('T20:47')
    expect(view.querySelector('button')).toBeNull()
  })

  it('says a coming reset will come, and never gives a guess as the reset', () => {
    const soon = new Date(Date.now() + 3_600_000).toISOString()
    const view = mount(<UsageLimitNotice text="Codex reached its usage limit." resetAt={soon} />)
    expect(view.textContent).toMatch(/^Usage limit reached\. It resets at .+\.$/)
    act(() => root!.render(<UsageLimitNotice text="Codex reached its usage limit." resetAt={soon} guessed />))
    expect(view.textContent).toBe('Codex reached its usage limit.')
  })

  it('counts background steps without the command an older daemon wrote for the agent', () => {
    const old = 'This turn ended while 14 steps were still running: Edited files and 13 more. Call `continue_when_done` with this conversation\'s id.'
    expect(backgroundWorkText({ kind: 'background_work' }, old)).toBe('14 steps were still running when this turn ended.')
    expect(backgroundWorkText({ steps: [{ id: 'a', title: 'Build' }] }, '')).toBe('1 step was still running when this turn ended.')
    expect(backgroundWorkText({ steps: [], state: 'done' }, '')).toBe('The background steps finished.')
  })

  it('lists employees on another coding agent first and marks the same limit', () => {
    const agents = [bot('me', 'Lead', 'rt-claude'), bot('c2', 'Writer', 'rt-claude'), bot('x1', 'Builder', 'rt-codex')]
    const view = mount(<HandoffDialog agents={agents} sourceAgentId="me" busy={false} error={null} onPick={vi.fn()} onClose={vi.fn()} limitedProvider="claude" providerOf={(agent) => providers[agent.runtimeId] ?? null} />)
    const names = [...view.querySelectorAll('.handoff-choice strong')].map((node) => node.textContent)
    expect(names).toEqual(['Builder', 'Writer'])
    expect(view.querySelectorAll('.handoff-choice small')[1]?.textContent).toContain('same limit')
    expect(view.querySelector('#handoff-title')?.nextElementSibling?.textContent).toContain('reached its usage limit')
    expect(view.querySelector('#handoff-title')?.nextElementSibling?.textContent).toContain('on another coding agent to pick')
  })

  it('counts another account of the same coding agent as free of the limit', () => {
    const on = (id: string, name: string, accountId: string | null) => ({ ...bot(id, name, 'rt-claude'), accountId })
    const pick = (source: string, agents: Agent[]) => {
      const view = mount(<HandoffDialog agents={agents} sourceAgentId={source} busy={false} error={null} onPick={vi.fn()} onClose={vi.fn()} limitedProvider="claude" providerOf={(agent) => providers[agent.runtimeId] ?? null} />)
      const rows = [...view.querySelectorAll('.handoff-choice')].map((row) => [row.querySelector('strong')?.textContent, row.querySelector('small')?.textContent])
      const lead = view.querySelector('#handoff-title')?.nextElementSibling?.textContent
      act(() => root!.unmount()); host!.remove()
      return { rows, lead }
    }
    // "" is how a row without an account can arrive; it is the default one too.
    const team = [on('me', 'Lead', null), on('same', 'Writer', ''), on('work', 'Planner', 'acc-work'), bot('x1', 'Builder', 'rt-codex')]
    const fromDefault = pick('me', team)
    expect(fromDefault.rows).toEqual([['Planner', 'Claude Code · another account'], ['Builder', 'Codex'], ['Writer', 'Claude Code · same limit']])
    expect(fromDefault.lead).toContain('on another coding agent or account to pick this up')
    expect(pick('work', team).rows.map(([, detail]) => detail)).toEqual(['Claude Code · another account', 'Claude Code · another account', 'Codex'])
  })
})
