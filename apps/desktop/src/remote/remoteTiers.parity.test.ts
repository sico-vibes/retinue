// The important half of FIX18: the policy table in `remoteTiers.ts` must not
// drift from the daemon it governs. This test reads the daemon's dispatch,
// extracts every method string it answers (including `a | b` alternations and
// method prefix guards), and fails when the two disagree. It fails loudly if
// the dispatch cannot be parsed, rather than passing quietly.
//
// FIX25 adds the second half: every event type the daemon can emit must be
// classified in `EVENT_POLICY` (`allow` or `drop`), so a new event type fails
// the build until someone decides whether it may cross to a device.

import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { EVENT_POLICY, METHOD_RULES } from './remoteTiers'

// dispatch() and the event forwarder left main.rs on 29 November 2026 (router.rs, turn_events.rs).
const ROUTER_RS = fileURLToPath(new URL('../../../../crates/retinue-daemon/src/router.rs', import.meta.url))
const MAIN_RS = fileURLToPath(new URL('../../../../crates/retinue-daemon/src/main.rs', import.meta.url))
const TURN_EVENTS_RS = fileURLToPath(new URL('../../../../crates/retinue-daemon/src/turn_events.rs', import.meta.url))
const DAEMON_SRC = fileURLToPath(new URL('../../../../crates/retinue-daemon/src', import.meta.url))
const STORAGE_SRC = fileURLToPath(new URL('../../../../crates/retinue-storage/src', import.meta.url))

interface ParsedDispatch {
  /** Every concrete method string named by a dispatch arm. */
  methods: string[]
  /** How many arm patterns were found; a sanity check on the extraction. */
  arms: number
  /** Method prefix guards such as `req.method.starts_with("mcp.")`. */
  guards: string[]
}

/**
 * The body of a function, found by scanning braces while skipping string
 * literals and comments. Throws rather than returning a partial body.
 */
function bodyOf(source: string, signature: string): string {
  const at = source.indexOf(signature)
  if (at < 0) throw new Error(`parity: could not find \`${signature}\` in the daemon source`)
  const open = source.indexOf('{', at)
  if (open < 0) throw new Error(`parity: \`${signature}\` has no body`)
  let depth = 0
  let inString = false
  let inLineComment = false
  let inBlockComment = false
  for (let i = open; i < source.length; i++) {
    const c = source[i]
    const next = source[i + 1]
    if (inLineComment) { if (c === '\n') inLineComment = false; continue }
    if (inBlockComment) { if (c === '*' && next === '/') { inBlockComment = false; i++ } continue }
    if (inString) { if (c === '\\') i++; else if (c === '"') inString = false; continue }
    if (c === '/' && next === '/') { inLineComment = true; i++; continue }
    if (c === '/' && next === '*') { inBlockComment = true; i++; continue }
    if (c === '"') { inString = true; continue }
    if (c === '{') depth++
    else if (c === '}') { depth--; if (depth === 0) return source.slice(open + 1, i) }
  }
  throw new Error(`parity: could not find the end of \`${signature}\` (unbalanced braces)`)
}

function dispatchBody(source: string): string {
  // 12 December 2026: every RPC is measured for opt-in telemetry, so the
  // wrapper `dispatch` calls `dispatch_inner`; the match arms moved there. The
  // extractor follows the arms instead of going stale.
  return source.includes('async fn dispatch_inner(')
    ? bodyOf(source, 'async fn dispatch_inner(')
    : bodyOf(source, 'async fn dispatch(')
}

function parseDispatch(source: string): ParsedDispatch {
  const body = dispatchBody(source)
  const methods = new Set<string>()
  let arms = 0
  // Dispatch arms sit at eight spaces of indentation; nested matches go deeper.
  // An arm may be split across lines (`"a"\n | "b" => ...`), so the first
  // eight-space line without an `=>` is joined with the lines that follow until
  // the arm arrow appears. That keeps rustfmt's multi-line alternation arms
  // parseable instead of silently dropping them.
  const lines = body.split(/\r?\n/)
  const joined: string[] = []
  for (let i = 0; i < lines.length; i++) {
    if (!/^ {8}"/.test(lines[i])) continue
    let arm = lines[i]
    while (!arm.includes('=>') && i + 1 < lines.length) {
      i++
      arm += ` ${lines[i].trim()}`
    }
    joined.push(arm)
  }
  // Method names may carry a camelCase segment (`remote.native.externalIp.set`),
  // so the letters are `[a-zA-Z]`, not just `[a-z]`.
  for (const line of joined) {
    const arm = /^ {8}("([a-zA-Z0-9_.]+)"(?:\s*\|\s*"[a-zA-Z0-9_.]+")*)\s*=>/.exec(line)
    if (!arm) continue
    arms++
    for (const quoted of arm[1].matchAll(/"([a-zA-Z0-9_.]+)"/g)) methods.add(quoted[1])
  }
  // Method prefix guards: only the RPC method receivers (`m`, `method`,
  // `req.method`) count; `k.starts_with("exec_gate.")` is a setting key.
  const guards = new Set<string>()
  const guard = /(?:\breq\.method|\bmethod|\breq_method|\bm)\s*\.starts_with\(\s*"([a-zA-Z0-9_.]+)"\s*\)/g
  for (const match of source.matchAll(guard)) guards.add(match[1])
  if (arms < 10 || methods.size < 10) {
    throw new Error(`parity: parsed only ${arms} arms and ${methods.size} methods from the dispatch; the extraction is stale, not the table`)
  }
  return { methods: [...methods], arms, guards: [...guards] }
}

// The arms are in router.rs; method prefix guards (`mcp.`, `ext.`, `console.`) also sit in main.rs's request handler.
const dispatch = parseDispatch(`${readFileSync(ROUTER_RS, 'utf8')}
${readFileSync(MAIN_RS, 'utf8')}`)

const isFamily = (method: string) => method.endsWith('.*')
const familyPrefix = (method: string) => method.slice(0, -1)
const exactRules = new Set(METHOD_RULES.filter((rule) => !isFamily(rule.method)).map((rule) => rule.method))
const familyRules = METHOD_RULES.filter((rule) => isFamily(rule.method))
const dispatchMethods = new Set(dispatch.methods)
const covers = (method: string) => exactRules.has(method) || familyRules.some((rule) => method.startsWith(familyPrefix(rule.method)))

describe('remote tier parity with the daemon dispatch', () => {
  it('parsed the dispatch it expects', () => {
    expect(dispatch.arms).toBeGreaterThan(30)
    expect(dispatch.methods.length).toBeGreaterThan(70)
    expect(dispatchMethods.has('session.prompt')).toBe(true)
    expect(dispatchMethods.has('settings.set')).toBe(true)
    expect(dispatch.guards).toContain('mcp.')
  })

  it('gives every dispatched method a rule', () => {
    const uncovered = dispatch.methods.filter((method) => !covers(method))
    expect(uncovered, `dispatch methods with no METHOD_RULES entry: ${uncovered.join(', ')}`).toEqual([])
  })

  it('gives every method prefix guard a family rule', () => {
    const uncovered = dispatch.guards.filter((guard) => !familyRules.some((rule) => {
      const prefix = familyPrefix(rule.method)
      return guard.startsWith(prefix) || prefix.startsWith(guard)
    }))
    expect(uncovered, `prefix guards with no family rule in METHOD_RULES: ${uncovered.join(', ')}`).toEqual([])
  })

  it('has no stale rules', () => {
    const stale: string[] = []
    for (const method of exactRules) {
      if (!dispatchMethods.has(method)) stale.push(method)
    }
    for (const rule of familyRules) {
      const prefix = familyPrefix(rule.method)
      const used = dispatch.methods.some((method) => method.startsWith(prefix))
        || dispatch.guards.some((guard) => guard.startsWith(prefix) || prefix.startsWith(guard))
      if (!used) stale.push(rule.method)
    }
    expect(stale, `METHOD_RULES entries the dispatch no longer has: ${stale.join(', ')}`).toEqual([])
  })
})

// ---------------------------------------------------------------------------
// Event policy parity

/** Every event type the daemon can emit, gathered from the sources it owns. */
function daemonEventTypes(): string[] {
  const types = new Set<string>()
  for (const dir of [DAEMON_SRC, STORAGE_SRC]) {
    for (const entry of readdirSync(dir)) {
      // Tests build fixtures (a Codex rollout's `timestamp` and `type`) that are not events the daemon sends.
      if (!entry.endsWith('.rs') || entry.endsWith('_tests.rs')) continue
      const source = readFileSync(join(dir, entry), 'utf8')
      // `st.emit("type", ...)`, including the multi-line calls.
      for (const match of source.matchAll(/\.emit\(\s*"([a-z][a-zA-Z0-9_.]*)"/g)) types.add(match[1])
      // JSON event envelopes built inline (`events.replay.complete`, `replay.gap`).
      for (const match of source.matchAll(/"timestamp"\s*:[^}]*?"type"\s*:\s*"([a-z][a-zA-Z0-9_.]*)"/g)) types.add(match[1])
      // Storage rows the daemon broadcasts (`agent.changed`, `settings.changed`).
      for (const match of source.matchAll(/INTO\s+app_events\([^)]*\)\s*VALUES\([^)]*?'([a-z][a-zA-Z0-9_.]*)'/g)) types.add(match[1])
    }
  }
  // The event-forwarding match returns `("type", payload)` tuples rather than
  // calling `emit` with a literal (`message.delta`, `tool.changed`, ...).
  const forwarded = bodyOf(readFileSync(TURN_EVENTS_RS, 'utf8'), 'async fn forward_events_with_timeouts(')
  for (const match of forwarded.matchAll(/\(\s*"([a-z][a-zA-Z0-9_.]*)"\s*,/g)) {
    if (match[1].includes('.')) types.add(match[1])
  }
  return [...types].sort()
}

const eventTypes = daemonEventTypes()

describe('remote event policy parity with the daemon', () => {
  it('parsed a plausible set of emitted event types', () => {
    expect(eventTypes.length).toBeGreaterThan(25)
    for (const expected of ['message.completed', 'session.changed', 'agent.changed', 'settings.changed', 'replay.gap', 'events.replay.complete']) {
      expect(eventTypes, expected).toContain(expected)
    }
  })

  it('classifies every emitted event type as allow or drop', () => {
    const unclassified = eventTypes.filter((type) => !(type in EVENT_POLICY))
    expect(unclassified, `daemon event types with no EVENT_POLICY entry: ${unclassified.join(', ')}`).toEqual([])
  })

  it('sends only the reviewed event types', () => {
    const allowed = Object.entries(EVENT_POLICY).filter(([, policy]) => policy === 'allow').map(([type]) => type).sort()
    expect(allowed).toEqual([
      'agent.changed',
      'daemon.health',
      // Reviewed 23 December 2026: an empty beat on the device's own connection, so it can tell a quiet computer from a dead one.
      'daemon.heartbeat',
      // Wave 13: assignments reach the phone, with their workspace reduced and worktree removed.
      'delegation.updated',
      'events.replay.complete',
      'group.changed',
      'group.message',
      'message.completed',
      'message.delta',
      'permission.requested',
      'permission.resolved',
      'proposal.changed',
      'queue.changed',
      'quota.updated',
      'replay.gap',
      'runtime.models.changed',
      'session.changed',
      'session.deleted',
      'skills.changed',
      // Phase 8: only which bot and which conversation changed; the phone then reads the fleet by tier.
      'subbot.changed',
      'turn.cancelled',
      'turn.completed',
      'turn.error',
      'usage.updated',
    ])
  })

  // 17 November 2026: the phone works through its host's links. The relay is ids only,
  // and the host refuses it to another machine, so it is never on the `allow` list.
  it('sends the phone-only events to nothing but a phone', () => {
    const linked = Object.entries(EVENT_POLICY).filter(([, policy]) => policy === 'linked').map(([type]) => type).sort()
    expect(linked).toEqual(['machine.session.changed'])
  })
})
