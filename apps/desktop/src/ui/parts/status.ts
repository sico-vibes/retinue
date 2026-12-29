// One vocabulary for what an employee is doing (22 December 2026). The sidebar, the Now bar, Team, Tasks, the phone and
// the agent tools all say the same five words, and only "Needs you" is amber.
export type EmployeeStatus = 'needs-you' | 'working' | 'queued' | 'limited' | 'free'
export const STATUS_WORD: Record<EmployeeStatus, string> = { 'needs-you': 'Needs you', working: 'Working', queued: 'Queued', limited: 'Limited', free: 'Free' }
/** Most urgent first: the order lists sort by and the order that decides when two are true at once. */
export const STATUS_ORDER: readonly EmployeeStatus[] = ['needs-you', 'working', 'queued', 'limited', 'free']

/** What the caller knows, most urgent first. A usage limit stops new work, but a turn already running is still working. */
export function employeeStatus(facts: { needsYou?: boolean; working?: boolean; queued?: boolean; limited?: boolean }): EmployeeStatus {
  if (facts.needsYou) return 'needs-you'
  if (facts.working) return 'working'
  if (facts.limited) return 'limited'
  if (facts.queued) return 'queued'
  return 'free'
}
export function byStatus<T>(read: (item: T) => EmployeeStatus): (a: T, b: T) => number {
  return (a, b) => STATUS_ORDER.indexOf(read(a)) - STATUS_ORDER.indexOf(read(b))
}
