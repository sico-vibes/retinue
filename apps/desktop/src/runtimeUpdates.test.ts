import { describe, expect, it } from 'vitest'
import { installable, parseAgentInstallAll, parseAgentUpdates } from './runtimeUpdates'

describe('agent updates contract', () => {
  it('reads the list and keeps only the rows it can show', () => {
    const answer = parseAgentUpdates({
      checkedAt: '2026-12-03T09:00:00.000Z',
      updates: [
        { provider: 'claude', displayName: 'Claude Code', installedVersion: '2.1.40', latestVersion: '2.1.52', mode: 'adopt', canUpdate: true, blocked: null, consentHost: 'registry.npmjs.org' },
        { provider: 'codex', displayName: 'Codex', installedVersion: '0.130.0', latestVersion: '0.133.1', mode: 'manage', canUpdate: true, blocked: 'needs_consent', consentHost: 'api.github.com' },
        // A row without a version, and a row with a mode this window does not know, are left out.
        { provider: 'opencode', installedVersion: '2.2.1', mode: 'manage', canUpdate: true, blocked: null },
        { provider: 'grok', installedVersion: '1.0.0', latestVersion: '1.1.0', mode: 'link', canUpdate: false, blocked: 'no_source' },
        // An unknown block is not guessed at.
        { provider: 'cursor', installedVersion: '1.0.0', latestVersion: '1.1.0', mode: 'adopt', canUpdate: true, blocked: 'later' },
      ],
    })
    expect(answer.checkedAt).toBe('2026-12-03T09:00:00.000Z')
    expect(answer.updates.map((row) => row.provider)).toEqual(['claude', 'codex', 'cursor'])
    expect(answer.updates[0].consentHost).toBe('registry.npmjs.org')
    expect(answer.updates[1].blocked).toBe('needs_consent')
    expect(answer.updates[2].blocked).toBeNull()
  })

  it('says an unchecked list is empty rather than current', () => {
    expect(parseAgentUpdates({ checkedAt: null, updates: [] })).toEqual({ checkedAt: null, updates: [] })
    expect(parseAgentUpdates(null)).toEqual({ checkedAt: null, updates: [] })
  })

  it('reads a joined install-all apart from the run it started', () => {
    expect(parseAgentInstallAll({ joined: true })).toEqual({ joined: true })
    expect(parseAgentInstallAll({ started: ['claude'], skipped: [{ provider: 'codex', reason: 'running_turn' }, { provider: 'x', reason: 'later' }] }))
      .toEqual({ started: ['claude'], skipped: [{ provider: 'codex', reason: 'running_turn' }] })
    expect(parseAgentInstallAll({})).toEqual({ started: [], skipped: [] })
  })

  it('counts a row as installable only when nothing blocks it', () => {
    expect(installable({ canUpdate: true, blocked: null })).toBe(true)
    expect(installable({ canUpdate: true, blocked: 'needs_consent' })).toBe(false)
    expect(installable({ canUpdate: false, blocked: null })).toBe(false)
  })
})
