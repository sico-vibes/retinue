// Settled conversations (owner, 24 November 2026, after T3 Code): a conversation that has been idle for a week, or one
// the owner settles by hand, moves into a collapsed "Settled" section so an employee's list stays short. It never
// settles while it is working or waiting for the owner. "Keep active" stops the automatic rule for one conversation.
//
// 14 December 2026: the choice lives in the daemon (`session.settle`, one or many at once), so the timer that deletes
// settled conversations and the agents that drive Retinue see it too. The window keeps a choice it just made until the
// daemon's own row says the same, and moves the choices it kept in localStorage before over once
// (`session.settle.import`). A daemon too old for `session.settle` keeps the old localStorage behaviour.
import { useEffect, useSyncExternalStore } from 'react'
import type { Session } from '../types'
import { rpc } from '../tauri'
import { activityAt, sessionIsBusy } from './teamSelectors'

/** T3 Code settles after seven days without activity; so does Retinue. */
export const AUTO_SETTLE_AFTER_MS = 7 * 24 * 60 * 60 * 1000
export type SettledChoice = 'settled' | 'active'
const KEY = 'retinue.conversations.settled'
const IMPORTED_KEY = 'retinue.conversations.settled.imported'
/** The most ids one `session.settle` call takes (the daemon's own cap). */
export const SETTLE_BATCH = 500

let legacy: Record<string, SettledChoice> | null = null
/** Choices made in this window that the daemon has not echoed back yet. */
let pending: Record<string, SettledChoice | null> = {}
/** False once the daemon answered that it has no `session.settle`. */
let daemonKeeps = true
let snapshot: Readonly<Record<string, SettledChoice | null>> = {}
const listeners = new Set<() => void>()

function readLegacy(): Record<string, SettledChoice> {
  if (legacy) return legacy
  try {
    const raw = JSON.parse(window.localStorage.getItem(KEY) ?? '{}') as Record<string, unknown>
    legacy = Object.fromEntries(Object.entries(raw).filter(([, value]) => value === 'settled' || value === 'active')) as Record<string, SettledChoice>
  } catch { legacy = {} }
  return legacy
}
function writeLegacy(next: Record<string, SettledChoice>) {
  legacy = next
  try { window.localStorage.setItem(KEY, JSON.stringify(next)) } catch { /* the choice lasts until the window closes */ }
}
function publish() {
  snapshot = { ...readLegacy(), ...pending }
  for (const listener of listeners) listener()
}
const read = () => snapshot

const unsupported = (reason: unknown) => {
  const code = (reason as { code?: unknown } | null)?.code
  const message = reason instanceof Error ? reason.message : String(reason ?? '')
  return code === 'unsupported' || code === 'not_found' || /unknown method|unsupported/i.test(message)
}

/** Settle or unsettle one or many conversations. `null` returns them to the automatic rule. */
export async function settleConversations(ids: readonly string[], choice: SettledChoice | null): Promise<void> {
  const unique = [...new Set(ids)]
  if (!unique.length) return
  for (const id of unique) pending[id] = choice
  publish()
  if (!daemonKeeps) { keepLocally(unique, choice); return }
  try {
    for (let start = 0; start < unique.length; start += SETTLE_BATCH) {
      await rpc('session.settle', { ids: unique.slice(start, start + SETTLE_BATCH), choice })
    }
    // The daemon's `session.changed` rows now carry the choice; drop the window's copy once they have landed.
    window.setTimeout(() => { for (const id of unique) if (pending[id] === choice) delete pending[id]; publish() }, 1500)
  } catch (reason) {
    if (unsupported(reason)) { daemonKeeps = false; keepLocally(unique, choice); return }
    for (const id of unique) delete pending[id]
    publish()
    throw reason
  }
}
function keepLocally(ids: readonly string[], choice: SettledChoice | null) {
  const next = { ...readLegacy() }
  for (const id of ids) { if (choice) next[id] = choice; else delete next[id]; delete pending[id] }
  writeLegacy(next)
  publish()
}
/** One conversation, as the row menus use it. */
export function setSettledChoice(id: string, choice: SettledChoice | null) { void settleConversations([id], choice).catch(() => undefined) }

let importStarted = false
/** Moves the choices this window kept before 14 December 2026 into the daemon, once. */
export async function importLegacyChoices(): Promise<void> {
  if (importStarted) return
  importStarted = true
  try { if (window.localStorage.getItem(IMPORTED_KEY) === '1') return } catch { return }
  const choices = readLegacy()
  if (!Object.keys(choices).length) { try { window.localStorage.setItem(IMPORTED_KEY, '1') } catch { /* asked again next time */ } return }
  try {
    await rpc('session.settle.import', { choices })
    try { window.localStorage.setItem(IMPORTED_KEY, '1'); window.localStorage.removeItem(KEY) } catch { /* harmless: the import fills only blank choices */ }
    legacy = {}
    publish()
  } catch (reason) {
    if (unsupported(reason)) daemonKeeps = false
    importStarted = false
  }
}

export function useSettledChoices(): Readonly<Record<string, SettledChoice | null>> {
  useEffect(() => { void importLegacyChoices() }, [])
  return useSyncExternalStore((listener) => { listeners.add(listener); return () => { listeners.delete(listener) } }, read, read)
}
/** Test hook: forget what was read, so the next read comes from storage again. */
export function resetSettledChoices() { legacy = null; pending = {}; daemonKeeps = true; importStarted = false; snapshot = { ...readLegacy() } }

/**
 * Whether a conversation sits in the Settled section. Work in progress, a question for the owner and a stop with an
 * error are never settled, whatever was chosen: they have to stay in sight.
 */
export function isSettled(session: Session, now: number, choices: Readonly<Record<string, SettledChoice | null>>): boolean {
  if (sessionIsBusy(session)) return false
  const state = String(session.state ?? '').toLowerCase()
  if (state === 'waiting_permission' || state === 'error' || state === 'failed') return false
  const choice = session.id in choices ? choices[session.id] : session.settleChoice ?? null
  if (choice === 'settled') return true
  if (choice === 'active') return false
  const at = Date.parse(activityAt(session))
  return Number.isFinite(at) && now - at > AUTO_SETTLE_AFTER_MS
}

if (typeof window !== 'undefined') snapshot = { ...readLegacy() }
