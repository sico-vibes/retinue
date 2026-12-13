// One step as a readable line (owner, 13 December 2026, after chatcn's tool rows): a bold
// past-tense verb, the target in monospace, the size of an edit, and how long the step took,
// right-aligned and muted. Pure, so the conversation and its tests read the same thing.
import type { JsonRecord } from '../types'

/** Verbs a step title starts with (see `activityTitle`); only these are split off and set bold. */
const VERBS = new Set(['Ran', 'Edited', 'Read', 'Listed', 'Searched', 'Fetched', 'Messaged', 'Started', 'Used', 'Checked', 'Looked', 'Proposed', 'Remembered', 'Created', 'Asked'])
/** Verbs whose rest is a command, a path or a pattern, so it is set in monospace. */
const MONO_VERBS = new Set(['Ran', 'Edited', 'Read', 'Listed', 'Searched'])

export type StepParts = { verb: string | null; target: string; mono: boolean }

/** "Ran cargo test" becomes the verb "Ran" and the target "cargo test". A title with no known verb stays whole. */
export function stepParts(title: string): StepParts {
  const match = /^(\S+)\s+(.+)$/.exec(title.trim())
  if (!match || !VERBS.has(match[1]!)) return { verb: null, target: title, mono: false }
  const verb = match[1]!
  const target = match[2]!
  // "Edited 3 files" and "Read a file" are counts and phrases, not paths.
  const phrase = /^(a |an |the |\d+ (files|subagents|commands)\b)/i.test(target) || target.startsWith('skill:')
  return { verb, target, mono: MONO_VERBS.has(verb) && !phrase }
}

/** Lines added and removed in a unified diff, without its `+++` and `---` headers. */
export function editSize(detail: JsonRecord): { added: number; removed: number } | null {
  const added = Number(detail.additions ?? detail.linesAdded)
  const removed = Number(detail.deletions ?? detail.linesRemoved)
  if (Number.isFinite(added) && Number.isFinite(removed) && added + removed > 0) return { added, removed }
  const diff = typeof detail.diff === 'string' ? detail.diff : ''
  if (!diff) return null
  let plus = 0
  let minus = 0
  for (const line of diff.split(/\r?\n/)) {
    if (line.startsWith('+++') || line.startsWith('---')) continue
    if (line.startsWith('+')) plus += 1
    else if (line.startsWith('-')) minus += 1
  }
  return plus + minus > 0 ? { added: plus, removed: minus } : null
}

/** How long a step ran: from its start to its end, or to `now` while it runs. Null when a stamp is missing. */
export function stepMillis(activity: JsonRecord | null | undefined, running: boolean, now: number): number | null {
  if (!activity) return null
  const start = Date.parse(String(activity.startedAt ?? activity.createdAt ?? ''))
  if (!Number.isFinite(start)) return null
  const end = running ? now : Date.parse(String(activity.completedAt ?? activity.finishedAt ?? activity.endedAt ?? ''))
  if (!Number.isFinite(end) || end < start) return null
  return end - start
}

/** "254 ms", "3.4 s", "48 s", "2m 05s", "1h 4m". */
export function formatStepTime(ms: number): string {
  if (ms < 1000) return `${Math.max(0, Math.round(ms))} ms`
  const seconds = ms / 1000
  if (seconds < 10) return `${(Math.floor(seconds * 10) / 10).toFixed(1)} s`
  if (seconds < 60) return `${Math.floor(seconds)} s`
  const whole = Math.floor(seconds)
  if (whole < 3600) return `${Math.floor(whole / 60)}m ${String(whole % 60).padStart(2, '0')}s`
  return `${Math.floor(whole / 3600)}h ${Math.floor((whole % 3600) / 60)}m`
}
