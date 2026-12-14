import { describe, expect, it } from 'vitest'
import { describeMute, isProjectMuted, muteUntil, normalizeMutedProjects, withMute } from './projectMute'

describe('project notification mute', () => {
  const now = new Date('2026-12-14T15:00:00')
  it('mutes for an hour, until tomorrow morning, or until turned back on', () => {
    const hour = muteUntil('hour', now)
    expect(Date.parse(hour) - now.getTime()).toBe(3_600_000)
    const morning = new Date(muteUntil('morning', now))
    expect(morning.getDate()).toBe(15)
    expect(morning.getHours()).toBe(8)
    expect(muteUntil('always', now)).toBe('always')
  })
  it('a mute ends on its own, and "always" never does', () => {
    const muted = { a: new Date(now.getTime() + 1000).toISOString(), b: 'always', c: new Date(now.getTime() - 1000).toISOString() }
    expect(isProjectMuted(muted, 'a', now.getTime())).toBe(true)
    expect(isProjectMuted(muted, 'b', now.getTime() + 10 ** 12)).toBe(true)
    expect(isProjectMuted(muted, 'c', now.getTime())).toBe(false)
    expect(isProjectMuted(muted, null, now.getTime())).toBe(false)
  })
  it('drops ended mutes and unmutes one project without touching the others', () => {
    const muted = { a: 'always', old: new Date(now.getTime() - 1).toISOString() }
    expect(withMute(muted, 'b', 'always', now.getTime())).toEqual({ a: 'always', b: 'always' })
    expect(withMute(muted, 'a', null, now.getTime())).toEqual({})
  })
  it('reads only well-formed entries from the setting', () => {
    expect(normalizeMutedProjects({ a: 'always', b: 'nonsense', c: 3, d: '2026-12-15T08:00:00.000Z' })).toEqual({ a: 'always', d: '2026-12-15T08:00:00.000Z' })
    expect(normalizeMutedProjects(['a'])).toEqual({})
    expect(normalizeMutedProjects(null)).toEqual({})
  })
  it('says how long the mute lasts', () => {
    expect(describeMute('always', now)).toBe('until you turn them back on')
    expect(describeMute(new Date('2026-12-14T18:40:00').toISOString(), now)).toMatch(/^until 6:40/)
    expect(describeMute(new Date('2026-12-15T08:00:00').toISOString(), now)).toMatch(/^until tomorrow, 8:00/)
  })
})
