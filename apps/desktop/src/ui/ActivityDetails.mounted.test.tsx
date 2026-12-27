// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { describe, expect, it, vi } from 'vitest'
import { ActivitySteps, ActivitySummaryLine, activityTitle } from './ActivityDetails'
import { activityCategory, groupConversationActivity, type ActivityGroup, type ConversationItem } from './conversation'

// The step's expanded body comes from `tool.detail` when a bounded
// conversation read sent the row with a preview only (December 2026).
const { rpcMock } = vi.hoisted(() => ({ rpcMock: vi.fn() }))
vi.mock('../tauri', () => ({ rpc: rpcMock }))

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true })

const step = (kind: string, detail: Record<string, unknown>, title?: string): ConversationItem => ({
  kind: 'activity', id: kind, activityKind: 'tool', activity: { kind, title, detail },
})

describe('readable activity from stored turns', () => {
  it('derives targets from old JSON input and tolerates clipped input', () => {
    expect(activityTitle(step('Glob', { tool: 'Glob', input: '{"pattern":"**/*.ts"}' }))).toBe('Searched **/*.ts')
    expect(activityTitle(step('Read', { tool: 'Read', input: '{"file_path":"src/main.ts"}' }, 'Read'))).toBe('Read src/main.ts')
    expect(activityTitle(step('Grep', { tool: 'Grep', input: '{"pattern":"TODO","path":"src"}' }, 'Grep'))).toBe('Searched TODO in src')
    expect(activityTitle(step('Edit', { tool: 'Edit', input: '{"file_path":', path: 'src/main.ts' }, 'Edit'))).toBe('Edited src/main.ts')
    expect(activityTitle(step('Read', { input: '{"file_path":' }, 'Read'))).toBe('Read a file')
    expect(activityTitle(step('WebFetch', { input: '{"url":"https://example.com/private/path?q=1"}' }))).toBe('Fetched example.com')
    expect(activityTitle(step('execute', { input: '{"command":"cargo test --workspace"}' }))).toBe('Ran cargo test --workspace')
  })

  it('classifies files, edits and searches without calling file reads edits', () => {
    expect(activityCategory(step('Read', {}))).toBe('read')
    expect(activityCategory(step('Edit', {}))).toBe('file')
    expect(activityCategory(step('Glob', {}))).toBe('search')
    expect(activityCategory(step('tool', { tool: 'Grep' }))).toBe('search')
  })

  it('keeps the file name for long paths and counts multi-file changes', () => {
    const long = 'C:/Users/someone/very/deep/folder/structure/that/goes/on/and/on/more/and/more/src/file.ts'
    const read = activityTitle(step('Read', { tool: 'Read', input: JSON.stringify({ file_path: long }) }, 'Read'))
    expect(read.startsWith('Read …')).toBe(true)
    expect(read.endsWith('file.ts')).toBe(true)
    const grep = activityTitle(step('Grep', { tool: 'Grep', pattern: 'needle', path: long }, 'Grep'))
    expect(grep.startsWith('Searched needle in …')).toBe(true)
    expect(grep.endsWith('file.ts')).toBe(true)
    expect(activityTitle(step('fileChange', { tool: 'fileChange', fileCount: 3 }))).toBe('Edited 3 files')
  })

  it('does not call a non-shell tool a command just because it takes one', () => {
    expect(activityCategory(step('mcpToolCall', { tool: 'mcp__thing__run', input: '{"command":"rm -rf /"}' }))).toBe('tool')
    expect(activityCategory(step('NotebookRead', {}))).toBe('read')
  })

  it('lays the companion activity list flat so it keeps no nested indent', () => {
    const host = document.createElement('div')
    document.body.append(host)
    const root = createRoot(host)
    try {
      act(() => root.render(<ActivitySteps items={[step('Bash', { command: 'npm test' })]} />))
      const list = host.querySelector<HTMLOListElement>('.activity-steps')!
      expect(list.classList.contains('flat')).toBe(true)
    } finally { act(() => root.unmount()); host.remove() }
  })

  it('puts no icon between the loader and the live step (issue #11)', () => {
    const group = groupConversationActivity([step('Bash', { command: 'npm test' })])[0] as ActivityGroup
    const host = document.createElement('div')
    document.body.append(host)
    const root = createRoot(host)
    try {
      act(() => root.render(<ActivitySummaryLine group={group} live={{ label: 'Running npm test', kind: 'command', since: new Date(Date.now() - 125_000).toISOString() }} />))
      expect(host.querySelector('.working-step.is-doing')).not.toBeNull()
      expect(host.querySelector('.working-step-icon')).toBeNull()
      expect(host.textContent).toContain('Running npm test')
      // One loader, one sentence and the turn's own time; the counts are behind a press (owner, 23 December 2026).
      expect(host.querySelectorAll('.working-step')).toHaveLength(1)
      expect(host.querySelector('.working-time')?.textContent).toBe('2m 5s')
      expect(host.querySelector('.activity-summary-clauses')).toBeNull()
      expect(host.querySelector('.activity-summary-toggle')?.getAttribute('title')).toContain('1 command')
    } finally { act(() => root.unmount()); host.remove() }
  })

  it('keeps the full command behind expand and groups steps in stable order', () => {
    const command = 'cargo test --workspace --exclude retinue-desktop --no-fail-fast\nWrite-Output "complete"'
    const items = [step('Read', { path: 'src/main.ts' }), step('Bash', { command }), step('Glob', { pattern: '*.ts' })]
    const group = groupConversationActivity(items)[0] as ActivityGroup
    const host = document.createElement('div')
    document.body.append(host)
    const root = createRoot(host)
    try {
      act(() => root.render(<ActivitySummaryLine group={group} />))
      expect(host.textContent).toContain('Ran 1 command · used 2 tools')
      expect(host.textContent).not.toContain(command)
      act(() => host.querySelector<HTMLButtonElement>('.activity-summary-toggle')!.click())
      expect([...host.querySelectorAll('h4')].map((node) => node.textContent)).toEqual(['Commands', 'Files', 'Searches'])
      expect(host.querySelector('pre')).toBeNull()
      expect(host.textContent).not.toContain(command)
      const commandStep = [...host.querySelectorAll<HTMLButtonElement>('.activity-step-head')].find((node) => node.textContent?.startsWith('Ran cargo test'))!
      act(() => commandStep.click())
      expect(host.querySelector('pre')?.textContent).toBe(command)
    } finally { act(() => root.unmount()); host.remove() }
  })

  it('fetches a settled tool body once, when its row opens', async () => {
    rpcMock.mockReset()
    rpcMock.mockResolvedValue({ detail: { command: 'cargo test --lib', output: 'test result: ok' } })
    const item: ConversationItem = {
      kind: 'activity', id: 'tool:t1', activityKind: 'tool',
      activity: { id: 't1', sessionId: 's1', kind: 'commandExecution', title: 'Ran cargo test --lib', state: 'completed', detailOmitted: true, detailPreview: { label: 'Ran cargo test --lib' } },
    }
    const host = document.createElement('div')
    document.body.append(host)
    const root = createRoot(host)
    try {
      act(() => root.render(<ActivitySteps items={[item]} />))
      const head = host.querySelector<HTMLButtonElement>('.activity-step-head')!
      expect(head.textContent).toContain('Ran cargo test --lib')
      await act(async () => { head.click() })
      expect(rpcMock).toHaveBeenCalledOnce()
      expect(rpcMock).toHaveBeenCalledWith('tool.detail', { sessionId: 's1', toolCallId: 't1' })
      expect(host.textContent).toContain('test result: ok')
      // Collapsing and opening again reuses the body it already fetched.
      await act(async () => { head.click() })
      await act(async () => { head.click() })
      expect(rpcMock).toHaveBeenCalledOnce()
    } finally { act(() => root.unmount()); host.remove() }
  })
})
