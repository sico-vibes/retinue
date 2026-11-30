// The CEO's `propose_hires` makes one proposal per candidate, and its `assign_task`
// calls from one turn (or one named batch) share a groupId too. The card offers one
// action for the rest of the group.
import type { PermissionRequest } from '../types'

function groupIdOf(request: PermissionRequest): string | null {
  const payload = request.proposal?.payload as Record<string, unknown> | undefined
  const group = payload?.groupId
  return request.kind === 'proposal' && typeof group === 'string' && group ? group : null
}

/** The other waiting proposals in the same conversation and group (a hire call or a task batch). */
export function proposalSiblings(permissions: readonly PermissionRequest[], current: PermissionRequest): PermissionRequest[] {
  const group = groupIdOf(current)
  if (!group) return []
  return permissions.filter((request) => request.id !== current.id && request.sessionId === current.sessionId && groupIdOf(request) === group)
}

/** Hire proposals: the other candidates of one `propose_hires` call, for Hire all. */
export function hireSiblings(permissions: readonly PermissionRequest[], current: PermissionRequest): PermissionRequest[] {
  if (current.proposal?.kind !== 'hire') return []
  return proposalSiblings(permissions, current).filter((request) => request.proposal?.kind === 'hire')
}
