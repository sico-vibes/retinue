// @vitest-environment happy-dom
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { ApprovalCard } from './ApprovalCard'

;(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
let host: HTMLDivElement
let root: Root
afterEach(() => { if (root) act(() => root.unmount()); host?.remove() })

function mount(node: ReactNode) {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host); act(() => root.render(node))
}

describe('ApprovalCard keyboard choices', () => {
  it('approves with Enter and denies with Escape from the focused card', async () => {
    const reply = vi.fn()
    mount(<ApprovalCard permission={{ id: 'p', choices: ['AllowOnce', 'RejectOnce'] }} onReply={reply} />)
    const card = host.querySelector('[data-permission-card]') as HTMLElement
    await act(async () => { await new Promise((resolve) => requestAnimationFrame(resolve)) })
    expect(document.activeElement).toBe(card)
    act(() => card.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })))
    act(() => card.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })))
    expect(reply).toHaveBeenCalledOnce()
    expect(reply).toHaveBeenLastCalledWith('AllowOnce')
    await act(async () => root.render(<ApprovalCard permission={{ id: 'p2', choices: ['AllowOnce', 'RejectOnce'] }} onReply={reply} />))
    const nextCard = host.querySelector('[data-permission-card]') as HTMLElement
    act(() => nextCard.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })))
    expect(reply).toHaveBeenLastCalledWith('RejectOnce')
  })

  it('does not catch typing in the composer', () => {
    const reply = vi.fn()
    mount(<><textarea data-composer="" /><ApprovalCard permission={{ id: 'p', choices: ['Allow', 'Deny'] }} onReply={reply} focusOnMount={false} /></>)
    const composer = host.querySelector('textarea')!
    composer.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }))
    expect(reply).not.toHaveBeenCalled()
  })

  it('allows a keyboard retry after the reply fails', async () => {
    const reply = vi.fn().mockResolvedValueOnce(false).mockResolvedValueOnce(true)
    mount(<ApprovalCard permission={{ id: 'p', choices: ['Allow', 'Deny'] }} onReply={reply} />)
    const card = host.querySelector('[data-permission-card]') as HTMLElement
    act(() => card.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })))
    await act(async () => { await Promise.resolve() })
    act(() => card.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })))
    expect(reply).toHaveBeenCalledTimes(2)
  })
})

const buttons = () => [...host.querySelectorAll<HTMLButtonElement>('.permission-actions button')]
const label = (button: HTMLButtonElement) => button.getAttribute('aria-label') ?? button.textContent?.replace(/Enter|Esc/, '').trim()
const items = () => [...host.querySelectorAll<HTMLButtonElement>('[role="menu"] [role="menuitem"]')]
const menuButton = () => host.querySelector<HTMLButtonElement>('[aria-haspopup="menu"]')!
const press = (target: Element, key: string) => act(() => { target.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true })) })

describe('ApprovalCard: one answer, Deny beside it, the rest in one menu', () => {
  it('offers Always allow in the menu only when the daemon marks the request rememberable, and says what it covers', () => {
    const reply = vi.fn()
    const permission = { id: 'p', choices: ['allow_once', 'deny'], rememberable: true, rememberLabel: 'Run `npm test`' }
    mount(<ApprovalCard permission={permission} onReply={reply} focusOnMount={false} />)
    expect(buttons().map(label)).toEqual(['Deny', 'Allow once', 'More ways to answer'])
    act(() => menuButton().click())
    expect(items()).toHaveLength(1)
    expect(items()[0]!.textContent).toContain('Always allow')
    expect(items()[0]!.textContent).toContain('Run `npm test`')
    act(() => items()[0]!.click())
    expect(reply).toHaveBeenLastCalledWith('allow_once', { remember: true })
    expect(items()).toHaveLength(0)
    act(() => buttons()[1]!.click())
    expect(reply).toHaveBeenLastCalledWith('allow_once')

    act(() => root.render(<ApprovalCard permission={{ id: 'p2', choices: ['allow_once', 'deny'] }} onReply={reply} focusOnMount={false} />))
    expect(buttons().map(label)).toEqual(['Deny', 'Allow once'])
  })

  it('keeps every choice reachable by keyboard, each with its own answer', () => {
    const reply = vi.fn()
    mount(<ApprovalCard permission={{ id: 'p', choices: ['allow_session', 'allow_once', 'deny', 'reject_always'], rememberable: true, rememberLabel: 'Run `npm test`', projectName: 'Board' }} onReply={reply} focusOnMount={false} />)
    const answer = (index: number) => {
      menuButton().focus()
      press(menuButton(), 'ArrowDown')
      for (let step = 0; step < index; step += 1) press(document.activeElement!, 'ArrowDown')
      expect(document.activeElement).toBe(items()[index])
      act(() => (document.activeElement as HTMLButtonElement).click())
      return reply.mock.calls.at(-1)
    }
    act(() => menuButton().click())
    expect(items().map((item) => item.querySelector('span')?.firstChild?.textContent)).toEqual(['Allow this session', 'Reject always', 'Always in Board', 'Always, in every project'])
    expect(items().every((item) => !!item.querySelector('small')?.textContent)).toBe(true)
    act(() => menuButton().click())
    expect([0, 1, 2, 3].map(answer)).toEqual([
      ['allow_session'], ['reject_always'],
      ['allow_once', { remember: true, rememberScope: 'project' }], ['allow_once', { remember: true, rememberScope: 'bot' }],
    ])
  })

  it('answers Enter with the narrowest yes, and lets Escape close the menu without denying', () => {
    const reply = vi.fn()
    mount(<ApprovalCard permission={{ id: 'p', kind: 'owner_computer', choices: ['allow', 'allow_once', 'deny'] }} onReply={reply} />)
    act(() => menuButton().click())
    press(items()[0]!, 'Escape')
    expect(items()).toHaveLength(0)
    expect(document.activeElement).toBe(menuButton())
    expect(reply).not.toHaveBeenCalled()
    press(host.querySelector('[data-permission-card]')!, 'Enter')
    expect(reply).toHaveBeenLastCalledWith('allow_once')
  })

  it('leaves a provider choice it does not know as an ordinary button when nothing says yes', () => {
    mount(<ApprovalCard permission={{ id: 'p', choices: ['proceed_v2', 'cancel_v2'] }} onReply={vi.fn()} focusOnMount={false} />)
    expect(buttons().map(label)).toEqual(['Proceed V2', 'Cancel V2'])
    expect(host.querySelector('.permission-choice-primary')).toBeNull()
  })

  it('says who asks and where, beside the exact command', () => {
    mount(<ApprovalCard permission={{ id: 'p', title: 'Run shell command', command: 'npm test -- invoice', choices: ['allow_once', 'deny'] }} asker="Ada" folder="/home/sam/projects/board" onReply={vi.fn()} focusOnMount={false} />)
    expect(host.querySelector('.permission-from')?.textContent).toBe('Asked by Ada, in ~/projects/board')
    expect(host.querySelector('.permission-command code')?.textContent).toBe('npm test -- invoice')
    expect(host.querySelector('.permission-head strong')?.textContent).toBe('Run shell command')
  })
})
