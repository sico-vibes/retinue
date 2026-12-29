// The nightly secret scan must stay incremental: a full-history walk of this
// repository times out, and dropping the scan would hide a committed key.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import { gitleaksLogOpts, usableSha } from './gitleaks-log-opts.mjs'

test('a pull request scans the commits it adds', () => {
  assert.equal(
    gitleaksLogOpts({
      eventName: 'pull_request',
      prBase: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
      pushBefore: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
    }),
    'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa..HEAD',
  )
})

test('a push scans the commits it adds', () => {
  assert.equal(
    gitleaksLogOpts({
      eventName: 'push',
      pushBefore: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
    }),
    'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb..HEAD',
  )
})

test('a scheduled run scans commits since the recent window, not the whole history', () => {
  assert.equal(
    gitleaksLogOpts({
      eventName: 'schedule',
      revBefore: (days) => {
        assert.equal(days, 3)
        return 'cccccccccccccccccccccccccccccccccccccccc'
      },
    }),
    'cccccccccccccccccccccccccccccccccccccccc..HEAD',
  )
})

test('a run with no usable base and no older commit still scans the tip', () => {
  assert.equal(gitleaksLogOpts({ eventName: 'schedule', revBefore: () => '' }), '-1 HEAD')
  assert.equal(gitleaksLogOpts({ eventName: 'workflow_dispatch', pushBefore: '0000000000000000000000000000000000000000' }), '-1 HEAD')
})

test('zero and empty SHAs are not treated as a scan base', () => {
  assert.equal(usableSha(''), '')
  assert.equal(usableSha('0000000000000000000000000000000000000000'), '')
  assert.equal(usableSha('not-a-sha'), '')
})

test('the hygiene workflow asks this script for the range and never walks HEAD alone', () => {
  const workflow = readFileSync(new URL('../.github/workflows/ci.yml', import.meta.url), 'utf8').replaceAll('\r\n', '\n')
  assert.match(workflow, /node scripts\/gitleaks-log-opts\.mjs/)
  assert.equal(workflow.includes('--log-opts=HEAD'), false)
  assert.equal(workflow.includes('--timeout 900'), false)
  assert.match(workflow, /gitleaks\.exe dir --config .gitleaks.toml|GITLEAKS_PATH dir --config .gitleaks.toml/)
})
