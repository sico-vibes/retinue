// The owner's "one corner size" rule (29 November 2026, design-language.md):
// every radius reads `var(--corner)`; only circles keep their own shape. About
// 150 pixel radii predate the rule. Converting each one needs an eye on its
// surface, so this check is a ratchet: a stylesheet may not gain a pixel radius,
// and a file whose count falls must lower its baseline in the same change.
//
// Counted: `border-radius` (and the per-corner longhands) whose value has a
// positive pixel length. Not counted: `var(...)`, `0`, percentages and
// `999px`/`9999px` (a pill or circle drawn on purpose: switch tracks, meters).
//
// Usage:
//   node scripts/check-corners.mjs           # check against scripts/corner-baseline.json
//   node scripts/check-corners.mjs --update  # rewrite the baseline from the tree

import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'

const BASELINE = 'scripts/corner-baseline.json'
const ROOT = 'apps/desktop/src/'

/** Pixel radii in one stylesheet's text. */
export function countPixelRadii(css) {
  let count = 0
  for (const match of css.matchAll(/border(?:-(?:top|bottom)-(?:left|right))?-radius\s*:\s*([^;}]+)/g)) {
    const value = match[1]
    const lengths = [...value.matchAll(/(\d*\.?\d+)px/g)].map((m) => Number(m[1]))
    if (lengths.some((n) => n > 0 && n < 999)) count += 1
  }
  return count
}

/** Compare counts with the baseline: growth fails, and so does a stale (too high) baseline. */
export function compare(counts, baseline) {
  const problems = []
  for (const [file, count] of Object.entries(counts)) {
    const allowed = baseline[file] ?? 0
    if (count > allowed) problems.push(`${file}: ${count} pixel radii, ${allowed} allowed. Use var(--corner) (design-language.md, "One corner size").`)
    else if (count < allowed) problems.push(`${file}: ${count} pixel radii, baseline says ${allowed}. Lower the baseline: node scripts/check-corners.mjs --update`)
  }
  for (const file of Object.keys(baseline)) if (!(file in counts)) problems.push(`${file}: in the baseline but not in the tree. Run node scripts/check-corners.mjs --update`)
  return problems
}

function currentCounts() {
  const files = execFileSync('git', ['ls-files', '--cached', '--others', '--exclude-standard', ROOT], { encoding: 'utf8' }).split('\n').filter((f) => f.endsWith('.css'))
  const counts = {}
  for (const file of files.sort()) {
    let text
    try { text = readFileSync(file, 'utf8') } catch { continue }
    const count = countPixelRadii(text)
    if (count) counts[file] = count
  }
  return counts
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const counts = currentCounts()
  if (process.argv.includes('--update')) {
    writeFileSync(BASELINE, `${JSON.stringify(counts, null, 2)}\n`)
    console.log(`Wrote ${BASELINE}: ${Object.values(counts).reduce((a, b) => a + b, 0)} pixel radii in ${Object.keys(counts).length} files.`)
  } else {
    const problems = compare(counts, JSON.parse(readFileSync(BASELINE, 'utf8')))
    if (problems.length) { for (const line of problems) console.error(line); process.exit(1) }
    console.log(`Corner check passed: ${Object.values(counts).reduce((a, b) => a + b, 0)} legacy pixel radii, none new.`)
  }
}
