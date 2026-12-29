// Chooses the git log range for CI's gitleaks history scan.
//
// A full-history scan of this repository walks about 4.9 GB of blobs and hits
// gitleaks' deadline (the nightly hygiene job failed that way from 22 November
// 2026). Pull requests and pushes already scan the commits they add. A
// scheduled or manual run has no event base, so it scans commits from the last
// few days instead of `--log-opts=HEAD`. The working-tree scan still covers
// every file that is checked out now.
//
// Usage:
//   node scripts/gitleaks-log-opts.mjs
// Prints one line: the value for `gitleaks git --log-opts=...`.
//
// Environment (GitHub Actions):
//   GITLEAKS_EVENT       github.event_name
//   GITLEAKS_PR_BASE     github.event.pull_request.base.sha
//   GITLEAKS_PUSH_BEFORE github.event.before
//   GITLEAKS_SINCE_DAYS  optional window for a run with no base (default 3)

import { execFileSync } from 'node:child_process'
import { pathToFileURL } from 'node:url'

const ZERO = '0000000000000000000000000000000000000000'
const SHA = /^[0-9a-f]{7,40}$/i

export function usableSha(value) {
  const sha = String(value ?? '').trim()
  return sha && sha !== ZERO && SHA.test(sha) ? sha : ''
}

export function scheduledWindowDays(raw = process.env.GITLEAKS_SINCE_DAYS) {
  const days = Number.parseInt(String(raw ?? '3'), 10)
  return Number.isFinite(days) && days > 0 ? days : 3
}

/**
 * The `--log-opts` value for this CI event.
 *
 * `revBefore(days)` returns the newest commit older than that many days, or ''.
 */
export function gitleaksLogOpts({
  eventName = '',
  prBase = '',
  pushBefore = '',
  sinceDays = 3,
  revBefore = () => '',
} = {}) {
  const base = usableSha(prBase) || usableSha(pushBefore)
  if (base) return `${base}..HEAD`

  // A schedule, a manual run, or the first push of a branch: scan recent
  // commits. Never fall back to the whole history; that is the timeout.
  const days = scheduledWindowDays(sinceDays)
  const windowBase = String(revBefore(days) ?? '').trim()
  if (usableSha(windowBase)) return `${windowBase}..HEAD`
  return '-1 HEAD'
}

export function gitRevBefore(days, { cwd = process.cwd(), git = execFileSync } = {}) {
  try {
    return git('git', ['rev-list', '-n', '1', `--before=${days} days ago`, 'HEAD'], {
      cwd,
      encoding: 'utf8',
    }).trim()
  } catch {
    return ''
  }
}

const invokedDirectly = process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url
if (invokedDirectly) {
  const opts = gitleaksLogOpts({
    eventName: process.env.GITLEAKS_EVENT || '',
    prBase: process.env.GITLEAKS_PR_BASE || '',
    pushBefore: process.env.GITLEAKS_PUSH_BEFORE || '',
    sinceDays: scheduledWindowDays(),
    revBefore: (days) => gitRevBefore(days),
  })
  process.stdout.write(`${opts}\n`)
}
