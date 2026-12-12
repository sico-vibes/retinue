/** Whole seconds left until `expiresAt`, or null when there is no deadline. */
export function secondsLeft(expiresAt: string | null, now: number): number | null {
  const at = expiresAt ? Date.parse(expiresAt) : NaN
  return Number.isFinite(at) ? Math.max(0, Math.ceil((at - now) / 1000)) : null
}
