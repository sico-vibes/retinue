export type LaunchCheckState = 'running' | 'ok' | 'warning' | 'failed'
export type LaunchCheck = { id: string; label: string; state: LaunchCheckState; detail: string }
export type LaunchStep = { id: string; label: string; timeoutMs: number; run: (signal: AbortSignal) => Promise<string> }
export type RuntimeAuthSummary = { state: 'authenticated' | 'unauthenticated' | 'unknown'; label: string }

/** The daemon's flag for a sign-in that failed during a turn (an expired login the CLI still reports as signed in). */
export const SIGN_IN_FAILED = 'sign_in_failed'

export function runtimeAuthSummary(runtime: { provider: string; authState?: string; gatewayAuthStates?: Record<string, string> }): RuntimeAuthSummary {
  const state = (value?: string): RuntimeAuthSummary['state'] => {
    const normalized = value?.toLowerCase()
    if (normalized === 'authenticated' || normalized === 'signed_in') return 'authenticated'
    if (normalized === 'unauthenticated' || normalized === 'signed_out' || normalized === SIGN_IN_FAILED) return 'unauthenticated'
    return 'unknown'
  }
  const gateways = runtime.provider.toLowerCase() === 'opencode' ? Object.entries(runtime.gatewayAuthStates ?? {}) : []
  if (gateways.length) {
    const parts = gateways.sort(([left], [right]) => left.localeCompare(right)).map(([gateway, value]) => {
      const name = gateway === 'opencode' ? 'Zen' : gateway === 'opencode-go' ? 'Go' : 'Gateway'
      const gatewayState = state(value)
      return { name, gatewayState, label: `${name}: ${gatewayState === 'authenticated' ? 'signed in' : gatewayState === 'unauthenticated' ? 'not signed in' : 'status unknown'}` }
    })
    const summaryState = parts.every((part) => part.gatewayState === 'authenticated') ? 'authenticated'
      : parts.some((part) => part.gatewayState === 'authenticated') ? 'authenticated'
        : parts.every((part) => part.gatewayState === 'unauthenticated') ? 'unauthenticated' : 'unknown'
    return { state: summaryState, label: parts.map((part) => part.label).join(' · ') }
  }
  if (runtime.authState?.toLowerCase() === SIGN_IN_FAILED) return { state: 'unauthenticated', label: 'Sign in again' }
  const fallback = state(runtime.authState)
  return { state: fallback, label: fallback === 'authenticated' ? 'Signed in' : fallback === 'unauthenticated' ? 'Not signed in' : 'Sign-in status unknown' }
}

// 20 November 2026: the service step waits for the shell to return from
// `ensureDaemon`, and the shell now waits up to 120 s for the daemon's ready
// line on a large database (`await_bootstrap` in `apps/desktop/src-tauri`), so
// these caps must sit above that wait or the launch screen fails a start that
// is still going. The overall cap covers every stage in sequence.
export const LAUNCH_TIMEOUTS = { service: 130_000, discovery: 31_000, agent: 1_000, models: 10_000, usage: 8_000, overall: 200_000 } as const
export const LAUNCH_OVERALL_TIMEOUT_REASON = 'launch-overall-timeout'

export function throwIfLaunchAborted(signal: AbortSignal) {
  if (signal.aborted) throw signal.reason ?? new DOMException('Launch check aborted.', 'AbortError')
}

export async function withTimeout<T>(work: Promise<T>, timeoutMs: number, label: string, signal: AbortSignal, onTimeout: () => void): Promise<T> {
  throwIfLaunchAborted(signal)
  let timer: number | undefined
  let onAbort: (() => void) | undefined
  const aborted = new Promise<never>((_, reject) => {
    onAbort = () => reject(signal.reason ?? new DOMException('Launch check aborted.', 'AbortError'))
    if (signal.aborted) onAbort()
    else {
      signal.addEventListener('abort', onAbort, { once: true })
      if (signal.aborted) onAbort()
    }
  })
  const timeout = new Promise<never>((_, reject) => {
    timer = window.setTimeout(() => {
      onTimeout()
      reject(new Error(label + ' timed out.'))
    }, timeoutMs)
  })
  try {
    return await Promise.race([work, timeout, aborted])
  } finally {
    if (timer !== undefined) window.clearTimeout(timer)
    if (onAbort) signal.removeEventListener('abort', onAbort)
  }
}

export async function runLaunchChecks(steps: LaunchStep[], onChange: (checks: LaunchCheck[]) => void, signal: AbortSignal, initial: LaunchCheck[] = []) {
  const checks = [...initial]
  const publish = () => onChange(checks.map((check) => ({ ...check })))
  const put = (check: LaunchCheck) => {
    const index = checks.findIndex((item) => item.id === check.id)
    if (index < 0) checks.push(check)
    else checks[index] = check
  }
  const failOverall = () => {
    for (const check of checks) {
      if (check.state === 'running') put({ ...check, state: 'failed', detail: 'Stopped at the overall startup time limit.' })
    }
    put({ id: 'overall', label: 'Overall startup time limit', state: 'failed', detail: 'Startup checks reached their overall time limit.' })
    publish()
  }
  for (const step of steps) {
    if (signal.aborted) {
      if (signal.reason === LAUNCH_OVERALL_TIMEOUT_REASON) failOverall()
      return checks
    }
    put({ id: step.id, label: step.label, state: 'running', detail: 'In progress' })
    publish()
    const stageController = new AbortController()
    const abortStage = () => stageController.abort(signal.reason)
    signal.addEventListener('abort', abortStage, { once: true })
    try {
      throwIfLaunchAborted(signal)
      const detail = await withTimeout(step.run(stageController.signal), step.timeoutMs, step.label, signal, () => stageController.abort(new Error(step.label + ' timed out.')))
      throwIfLaunchAborted(signal)
      put({ id: step.id, label: step.label, state: detail.startsWith('Warning:') ? 'warning' : 'ok', detail })
      publish()
    } catch (error) {
      if (signal.aborted) {
        if (signal.reason === LAUNCH_OVERALL_TIMEOUT_REASON) failOverall()
        return checks
      }
      put({ id: step.id, label: step.label, state: 'failed', detail: error instanceof Error ? error.message : typeof error === 'string' ? error : 'This check could not be completed.' })
      publish()
    } finally {
      signal.removeEventListener('abort', abortStage)
      if (!stageController.signal.aborted) stageController.abort(new DOMException('Launch stage finished.', 'AbortError'))
    }
  }
  return checks
}

type LaunchRuntime = { id: string; provider: string; authState?: string; gatewayAuthStates?: Record<string, string> }

/**
 * The startup checks that still need attention. The checks run once, at launch; a later scan
 * that reads an agent as signed in clears its sign-in and model warnings (owner, 6 December
 * 2026: "Scan again" fixed every agent, yet the yellow notice stayed).
 */
export function openLaunchProblems(checks: readonly LaunchCheck[], runtimes: readonly LaunchRuntime[] = []): LaunchCheck[] {
  return checks
    .filter((check) => check.state === 'warning' || check.state === 'failed')
    .filter((check) => {
      const match = /^(auth|models):(.+)$/.exec(check.id)
      if (!match) return true
      const runtime = runtimes.find((item) => item.id === match[2])
      if (runtime && runtimeAuthSummary(runtime).state === 'authenticated') return false
      return match[1] !== 'auth' || !checks.some((item) => item.id === `models:${match[2]}` && item.state === 'ok')
    })
}

export function launchWarningsFor(checks: readonly LaunchCheck[], runtimes: readonly LaunchRuntime[] = []) {
  const details = openLaunchProblems(checks, runtimes)
    .map((check) => check.detail.replace(/^Warning:\s*/, ''))
  const providers = new Map<string, string[]>()
  const other: string[] = []
  for (const detail of details) {
    const match = /^(Claude Code|Codex|OpenCode):\s*(.+)$/i.exec(detail)
    if (!match) { other.push(detail); continue }
    const name = match[1][0].toUpperCase() + match[1].slice(1)
    const message = match[2].replace(/[.\s]+$/, '')
    providers.set(name, [...(providers.get(name) ?? []), message])
  }
  return [...providers].map(([provider, messages]) => `${provider}: ${[...new Set(messages)].join('; ')}` ).concat(other)
}
