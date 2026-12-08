// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { LAUNCH_TIMEOUTS, launchWarningsFor, openLaunchProblems, runLaunchChecks, runtimeAuthSummary, type LaunchCheck } from './launchChecks'

describe('runLaunchChecks', () => {
  it('keeps native RPC string rejections useful instead of replacing them with a generic failure', async () => {
    const checks = await runLaunchChecks([{ id: 'usage', label: 'Loading usage', timeoutMs: 100, run: async () => { throw 'internal: Usage totals could not be loaded.' } }], vi.fn(), new AbortController().signal)
    expect(checks).toMatchObject([{ id: 'usage', state: 'failed', detail: 'internal: Usage totals could not be loaded.' }])
  })
  it('hides OpenCode auth notices after a successful model load or confirmed sign-in', () => {
    const checks = [
      { id: 'auth:opencode-a', label: 'Checking OpenCode sign-in', state: 'warning', detail: 'Warning: OpenCode: sign-in could not be confirmed..' },
      { id: 'models:opencode-a', label: 'Loading OpenCode models', state: 'ok', detail: 'Loaded 3 models' },
      { id: 'auth:opencode-b', label: 'Checking OpenCode sign-in', state: 'warning', detail: 'Warning: OpenCode: sign-in could not be confirmed' },
    ] as const
    expect(launchWarningsFor(checks.slice(0, 2), [{ id: 'opencode-a', provider: 'opencode' }])).toEqual([])
    expect(launchWarningsFor(checks.slice(2), [{ id: 'opencode-b', provider: 'opencode', authState: 'signed_in' }])).toEqual([])
    expect(launchWarningsFor(checks.slice(2))).toEqual(['OpenCode: sign-in could not be confirmed'])
    expect(launchWarningsFor(checks.slice(2), [{ id: 'opencode-b', provider: 'opencode', gatewayAuthStates: { opencode: 'authenticated', 'opencode-go': 'authenticated' } }])).toEqual([])
    expect(runtimeAuthSummary({ provider: 'opencode', gatewayAuthStates: { opencode: 'authenticated', 'opencode-go': 'unauthenticated' } }).label).toBe('Zen: signed in · Go: not signed in')
  })

  it('runs checks in order and reports each completed state', async () => {
    const order: string[] = []
    const updates: Array<Array<{ id: string; state: string }>> = []
    const controller = new AbortController()
    const result = await runLaunchChecks([
      { id: 'service', label: 'Service', timeoutMs: LAUNCH_TIMEOUTS.service, run: async () => { order.push('service'); return 'Connected' } },
      { id: 'discovery', label: 'Discovery', timeoutMs: LAUNCH_TIMEOUTS.discovery, run: async () => { order.push('discovery'); return 'Warning: no runtimes' } },
    ], (checks) => updates.push(checks), controller.signal)
    expect(order).toEqual(['service', 'discovery'])
    expect(result.map((check) => check.state)).toEqual(['ok', 'warning'])
    expect(updates.at(-1)?.map((check) => check.state)).toEqual(['ok', 'warning'])
  })

  it('marks a timeout as failed and continues to the next check', async () => {
    vi.useFakeTimers()
    const onChange = vi.fn()
    const controller = new AbortController()
    const checks = runLaunchChecks([
      { id: 'slow', label: 'Slow check', timeoutMs: 5, run: () => new Promise<string>(() => undefined) },
      { id: 'next', label: 'Next check', timeoutMs: 50, run: async () => 'Ready' },
    ], onChange, controller.signal)
    await vi.advanceTimersByTimeAsync(6)
    await vi.advanceTimersByTimeAsync(1)
    expect((await checks).map((check) => check.state)).toEqual(['failed', 'ok'])
    vi.useRealTimers()
  })

  it('stops the sequence and clears its timer when the attempt is aborted', async () => {
    vi.useFakeTimers()
    const controller = new AbortController()
    const onChange = vi.fn()
    const later = vi.fn(async () => 'Should not run')
    const result = runLaunchChecks([
      { id: 'discovery', label: 'Discovery', timeoutMs: 1_000, run: (_signal) => new Promise<string>(() => undefined) },
      { id: 'usage', label: 'Usage', timeoutMs: 1_000, run: later },
    ], onChange, controller.signal)
    controller.abort()
    await expect(result).resolves.toHaveLength(1)
    expect(later).not.toHaveBeenCalled()
    expect(onChange).toHaveBeenCalledTimes(1)
    expect(onChange.mock.calls[0]?.[0]).toMatchObject([{ id: 'discovery', state: 'running' }])
    expect(vi.getTimerCount()).toBe(0)
    vi.useRealTimers()
  })

  it('lets the service check outlast the shell bootstrap wait', () => {
    // `await_bootstrap` in apps/desktop/src-tauri/src/lib.rs waits up to 120 s
    // for the ready line, so the launch screen must not give up first.
    expect(LAUNCH_TIMEOUTS.service).toBeGreaterThan(120_000)
    expect(LAUNCH_TIMEOUTS.overall).toBeGreaterThan(LAUNCH_TIMEOUTS.service + 40_000)
  })

  it('summarizes every failed or warning startup check in the notice', () => {
    expect(launchWarningsFor([
      { id: 'auth:r1', label: 'Sign-in', state: 'failed', detail: 'Version unavailable' },
      { id: 'discovery', label: 'Discovery', state: 'failed', detail: 'Finding coding agents timed out.' },
      { id: 'models:r1', label: 'Models', state: 'warning', detail: 'Warning: no models were returned.' },
      { id: 'usage', label: 'Usage', state: 'failed', detail: 'Usage timed out.' },
      { id: 'overall', label: 'Overall limit', state: 'failed', detail: 'Startup checks reached their overall time limit.' },
      { id: 'service', label: 'Service', state: 'ok', detail: 'Connected' },
    ])).toEqual([
      'Version unavailable',
      'Finding coding agents timed out.',
      'no models were returned.',
      'Usage timed out.',
      'Startup checks reached their overall time limit.',
    ])
  })
})

describe('startup warnings after a later scan', () => {
  // Owner, 6 December 2026: Codex and Grok Build were signed out at launch, "Scan again" found them
  // signed in, and the yellow notice must go with it.
  const checks: LaunchCheck[] = [
    { id: 'auth:rt-codex', label: 'Checking Codex sign-in', state: 'warning', detail: 'Warning: Codex: sign-in required' },
    { id: 'auth:rt-grok', label: 'Checking Grok Build sign-in', state: 'warning', detail: 'Warning: Grok Build: sign-in required' },
    { id: 'models:rt-grok', label: 'Loading Grok Build models', state: 'failed', detail: 'provider_unavailable: runtime model catalog is unavailable' },
    { id: 'storage', label: 'Opening storage', state: 'warning', detail: 'Disk is nearly full' },
  ] as LaunchCheck[]
  it('drops a sign-in or model warning once that agent reads as signed in', () => {
    const now = [{ id: 'rt-codex', provider: 'codex', authState: 'signed_in' }, { id: 'rt-grok', provider: 'grok', authState: 'authenticated' }]
    expect(openLaunchProblems(checks, now).map((check) => check.id)).toEqual(['storage'])
    expect(launchWarningsFor(checks, now)).toEqual(['Disk is nearly full'])
  })
  it('keeps them while the agent is still signed out or unknown', () => {
    const now = [{ id: 'rt-codex', provider: 'codex', authState: 'signed_out' }, { id: 'rt-grok', provider: 'grok' }]
    expect(openLaunchProblems(checks, now).map((check) => check.id)).toEqual(['auth:rt-codex', 'auth:rt-grok', 'models:rt-grok', 'storage'])
  })
})
