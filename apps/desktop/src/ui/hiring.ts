// Who a preset already is on the team, and the next free name and photo when one is taken (22 December 2026, C-26).
import type { Agent } from '../types'
import type { Preset } from '../team/presets'
import { PROFILE_PHOTOS } from '../blob/photos'

const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase()
const photoOf = (agent: Agent) => (agent.look as { photo?: unknown } | null | undefined)?.photo

/** The employee made from this preset, else the one wearing both its name and its photo. */
export function hiredFrom(preset: Pick<Preset, 'id' | 'nickname' | 'photo' | 'hiredAgentId'>, agents: readonly Agent[]): Agent | null {
  const here = agents.filter((agent) => !agent.archived)
  return here.find((agent) => (preset.hiredAgentId ? agent.id === preset.hiredAgentId : false) || agent.presetId === preset.id)
    ?? here.find((agent) => same(agent.name, preset.nickname) && photoOf(agent) === preset.photo) ?? null
}

/** "Ada", then "Ada 2", "Ada 3": the same rule the daemon follows. */
export function nextFreeName(name: string, agents: readonly Agent[]): string {
  const taken = (value: string) => agents.some((agent) => !agent.archived && same(agent.name, value))
  if (!taken(name)) return name
  const base = name.replace(/ \d+$/, '')
  let n = 2
  while (taken(`${base} ${n}`)) n += 1
  return `${base} ${n}`
}

/** The wanted photo while nobody wears it, else the first free one; '' when every photo is worn. */
export function nextFreePhoto(photo: string, owners: ReadonlyMap<string, unknown>): string {
  return photo && !owners.has(photo) ? photo : PROFILE_PHOTOS.find((item) => !owners.has(item.id))?.id ?? ''
}
