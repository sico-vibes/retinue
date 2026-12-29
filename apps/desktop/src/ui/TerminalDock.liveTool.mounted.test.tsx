// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Session } from '../types'

const terminalList = vi.fn()
const terminalOpen = vi.fn()
const terminalClose = vi.fn()
const rpc = vi.fn()

vi.mock('../tauri', () => ({
  terminalList: (...args: unknown[]) => terminalList(...args),
  terminalOpen: (...args: unknown[]) => terminalOpen(...args),
  terminalClose: (...args: unknown[]) => terminalClose(...args),
  rpc: (...args: unknown[]) => rpc(...args)
}))
vi.mock('./terminalHub', () => ({
  startTerminalHub: vi.fn().mockResolvedValue(undefined),
  forgetTerminal: vi.fn()
}))
vi.mock('./TerminalView', () => ({
  default: ({ tabId, active }: { tabId: string; active: boolean }) => <div data-testid={`shell-${tabId}`} data-active={String(active)}>shell:{tabId}</div>
}))

import { TerminalDock, type WatchToolRequest } from './TerminalDock'

let root: Root
let host: HTMLDivElement

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  terminalList.mockReset().mockResolvedValue([])
  terminalOpen.mockReset().mockResolvedValue({ id: 'pty-new', shell: 'powershell', cwd: 'D:/repo' })
  terminalClose.mockReset().mockResolvedValue(undefined)
  rpc.mockReset().mockResolvedValue({ running: null })
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})

afterEach(() => {
  act(() => root.unmount())
  host.remove()
  vi.unstubAllGlobals()
})

const makeSession = (tools: unknown[]): Session => ({
  id: 's1',
  agentId: 'a1',
  title: 'Build check',
  state: 'working',
  projectPath: 'D:/repo',
  createdAt: '2026-11-30T10:00:00.000Z',
  updatedAt: '2026-11-30T10:00:00.000Z',
  tools
}) as unknown as Session

describe('TerminalDock live tool view', () => {
  it('streams tool output read-only, marks finished state, keeps output after end, and supports close/reopen without disturbing an existing shell', async () => {
    terminalList.mockResolvedValue([{ id: 'pty-1', shell: 'powershell', cwd: 'D:/repo', running: true }])

    const runningSession = makeSession([
      {
        id: 't1',
        kind: 'command',
        state: 'running',
        detail: {
          input: { command: 'npm test -- --token=ghp_abcdefghijklmnopqrstuvwxyz0123456789' },
          output: 'line 1\n'
        }
      }
    ])

    // First mount hidden (as App does) so existing daemon shells are adopted, then open the dock.
    await act(async () => {
      root.render(
        <TerminalDock
          open={false}
          projectPath="D:/repo"
          sessionId="s1"
          session={runningSession}
          sessions={[runningSession]}
          botName="Ada"
          watchRequest={null}
          onHide={vi.fn()}
          onError={vi.fn()}
        />
      )
      await Promise.resolve()
      await Promise.resolve()
    })
    await act(async () => {
      root.render(
        <TerminalDock
          open
          projectPath="D:/repo"
          sessionId="s1"
          session={runningSession}
          sessions={[runningSession]}
          botName="Ada"
          watchRequest={null}
          onHide={vi.fn()}
          onError={vi.fn()}
        />
      )
    })

    expect(host.querySelector('[data-testid="shell-pty-1"]')?.getAttribute('data-active')).toBe('true')
    expect(terminalOpen).not.toHaveBeenCalled()

    // Click Watch on the running tool: opens a live tab without disturbing the shell tab.
    const watch1: WatchToolRequest = {
      target: { sessionId: 's1', toolId: 't1', label: 'Running npm test', agentName: 'Ada' },
      nonce: 1
    }
    await act(async () => {
      root.render(
        <TerminalDock
          open
          projectPath="D:/repo"
          sessionId="s1"
          session={runningSession}
          sessions={[runningSession]}
          botName="Ada"
          watchRequest={watch1}
          onHide={vi.fn()}
          onError={vi.fn()}
        />
      )
    })

    // Shell tab stays mounted (just inactive) and was never closed.
    expect(host.querySelector('[data-testid="shell-pty-1"]')?.getAttribute('data-active')).toBe('false')
    expect(terminalClose).not.toHaveBeenCalled()

    // Live view shows exact command (secret-masked), honest read-only labels, streamed output, and zero input fields.
    const view = host.querySelector('.live-tool-view')!
    expect(view).not.toBeNull()
    expect(view.textContent).toContain('Live from the agent')
    expect(view.textContent).toContain('Read-only')
    expect(view.textContent).toContain('npm test -- --token=')
    expect(view.textContent).not.toContain('ghp_abcdefghijklmnopqrstuvwxyz0123456789')
    expect(view.textContent).toContain('line 1')
    expect(view.textContent).toContain('Running')
    expect(view.querySelector('input, textarea')).toBeNull()

    // More output arrives and the tool finishes.
    const doneSession = makeSession([
      {
        id: 't1',
        kind: 'command',
        state: 'completed',
        detail: {
          input: { command: 'npm test -- --token=ghp_abcdefghijklmnopqrstuvwxyz0123456789' },
          output: 'line 1\nline 2\nall 12 passed\n',
          exitCode: 0
        }
      }
    ])
    await act(async () => {
      root.render(
        <TerminalDock
          open
          projectPath="D:/repo"
          sessionId="s1"
          session={doneSession}
          sessions={[doneSession]}
          botName="Ada"
          watchRequest={watch1}
          onHide={vi.fn()}
          onError={vi.fn()}
        />
      )
    })

    expect(host.querySelector('.live-tool-view')?.textContent).toContain('all 12 passed')
    expect(host.querySelector('.live-tool-view')?.textContent).toContain('Finished · exit 0')

    // Even if the tool disappears from sessions later, the kept output remains visible.
    await act(async () => {
      root.render(
        <TerminalDock
          open
          projectPath="D:/repo"
          sessionId="s1"
          session={makeSession([])}
          sessions={[makeSession([])]}
          botName="Ada"
          watchRequest={watch1}
          onHide={vi.fn()}
          onError={vi.fn()}
        />
      )
    })
    expect(host.querySelector('.live-tool-view')?.textContent).toContain('all 12 passed')

    // Close the live tool tab -> returns cleanly to the undisturbed shell tab.
    const closeBtn = host.querySelector<HTMLButtonElement>('.live-tool-tab .terminal-tab-close')!
    await act(async () => closeBtn.click())
    expect(host.querySelector('.live-tool-view')).toBeNull()
    expect(host.querySelector('[data-testid="shell-pty-1"]')?.getAttribute('data-active')).toBe('true')
    expect(terminalClose).not.toHaveBeenCalled()

    // Reopen the same tool tab with a new watchRequest nonce.
    const watch2: WatchToolRequest = { target: watch1.target, nonce: 2 }
    await act(async () => {
      root.render(
        <TerminalDock
          open
          projectPath="D:/repo"
          sessionId="s1"
          session={doneSession}
          sessions={[doneSession]}
          botName="Ada"
          watchRequest={watch2}
          onHide={vi.fn()}
          onError={vi.fn()}
        />
      )
    })
    expect(host.querySelector('.live-tool-view')?.textContent).toContain('all 12 passed')
    expect(host.querySelector('.live-tool-view')?.textContent).toContain('Finished · exit 0')
  })
})

describe('closing a terminal', () => {
  const dock = async () => {
    terminalList.mockResolvedValue([{ id: 'pty-1', shell: 'powershell', cwd: 'D:/repo', running: true }])
    await act(async () => { root.render(<TerminalDock open projectPath="D:/repo" sessionId="s1" session={null} sessions={[]} botName="Ada" onHide={vi.fn()} onError={vi.fn()} />) })
  }
  const press = async (button: HTMLButtonElement | null | undefined) => { await act(async () => { button!.click(); await Promise.resolve(); await Promise.resolve() }) }
  const cross = () => host.querySelector<HTMLButtonElement>('.terminal-tab-close')
  const named = (label: string) => [...document.querySelectorAll('button')].find((item) => item.textContent === label)

  it('picks up the shell that already runs instead of starting another', async () => {
    await dock()
    expect(terminalOpen).not.toHaveBeenCalled()
    expect(host.querySelectorAll('.terminal-tab-close')).toHaveLength(1)
  })


  it('asks first while a program runs, and keeps it when the answer is no', async () => {
    rpc.mockResolvedValue({ running: true })
    await dock()
    await press(cross())
    expect(rpc).toHaveBeenCalledWith('terminal.busy', { id: 'pty-1' })
    expect(document.body.textContent).toContain('A program is still running in this terminal')
    expect(terminalClose).not.toHaveBeenCalled()
    await press(named('Keep it open'))
    expect(terminalClose).not.toHaveBeenCalled()
    await press(cross())
    await press(named('Close terminal'))
    expect(terminalClose).toHaveBeenCalledWith('pty-1')
  })

  it('closes at once when nothing runs, when that cannot be told, and when the service does not answer', async () => {
    for (const answer of [async () => ({ running: false }), async () => ({ running: null }), async () => { throw new Error('unknown method') }]) {
      terminalClose.mockClear()
      rpc.mockImplementation(answer)
      await dock()
      await press(cross())
      expect(terminalClose).toHaveBeenCalledWith('pty-1')
      await act(async () => root.unmount())
      root = createRoot(host)
    }
  })
})
