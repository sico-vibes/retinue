import { describe, expect, it } from 'vitest'
import { agentName, callLine, describeAction, normalizeAgentCalls, onlyReads } from './agentCalls'
import { splitHint } from './SettingsParts'
import { releaseBody } from './WhatsNew'

describe('what an outside agent did, in words (C-10)', () => {
  it('names the action it can read and repeats the one it cannot', () => {
    expect(describeAction('archive_bot')).toBe('archived an employee')
    expect(describeAction('agent.archive')).toBe('archived an employee')
    expect(describeAction('list_tasks')).toBe('listed tasks')
    expect(describeAction('frobnicate')).toBe('used frobnicate')
  })
  it('calls an agent by the name people know', () => {
    expect(['claude-code', 'codex-mcp-client', 'opencode', 'my-tool', ''].map(agentName)).toEqual(['Claude Code', 'Codex', 'OpenCode', 'my-tool', 'An agent'])
  })
  it('tells reading from changing', () => {
    expect(onlyReads('list_tasks')).toBe(true)
    expect(onlyReads('archive_bot')).toBe(false)
  })
  it('never says a refused or failed call was done', () => {
    const call = { id: '1', at: '', client: 'codex', action: 'delete_project', durationMs: null }
    expect(callLine({ ...call, outcome: 'ok' }, 'Codex')).toBe('Codex deleted a project')
    expect(callLine({ ...call, outcome: 'refused' }, 'Codex')).toBe('Codex was refused: delete_project')
    expect(callLine({ ...call, outcome: 'error' }, 'Codex')).toBe('Codex tried delete_project, and it failed')
  })
  it('drops rows it cannot read, and does not read an unknown outcome as done', () => {
    expect(normalizeAgentCalls(null)).toEqual([])
    const rows = normalizeAgentCalls({ entries: [{ id: 1, at: 'x', client: 'codex', action: 'a', outcome: 'odd' }, { at: 'x' }, null] })
    expect(rows).toEqual([{ id: '1', at: 'x', client: 'codex', action: 'a', outcome: 'error', durationMs: null }])
  })
})

it('splits a long hint after its first sentences and leaves a short one whole', () => {
  expect(splitHint('Short.')).toEqual({ short: 'Short.', rest: '' })
  const { short, rest } = splitHint('The first sentence says what it does. The second one explains the parts most people never need to read about.')
  expect(short).toBe('The first sentence says what it does.')
  expect(rest).toMatch(/^The second/)
})

it('shows release notes without the file header (C-04)', () => {
  const notes = releaseBody('# Retinue 1.0\n\nWhat this is: notes for people.\nStatus: unreleased\n\nHello.\n\n## New\n\nStatus: shown in the list.')
  expect(notes).toBe('Hello.\n\n## New\n\nStatus: shown in the list.')
})
