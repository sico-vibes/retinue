import { test } from 'node:test'
import assert from 'node:assert/strict'
import { compare, countPixelRadii } from './check-corners.mjs'

test('counts positive pixel radii and skips tokens, zero, percentages and pills', () => {
  const css = `
    .a { border-radius: 6px; }
    .b { border-radius: var(--corner); }
    .c { border-radius: 0; }
    .d { border-radius: 50%; }
    .e { border-radius: 999px; }
    .f { border-top-left-radius: 4px; }
    .g { border-radius: 0 0 8px 8px; }
  `
  assert.equal(countPixelRadii(css), 3)
})

test('a file that gains a pixel radius fails', () => {
  assert.match(compare({ 'x.css': 3 }, { 'x.css': 2 })[0], /3 pixel radii, 2 allowed/)
})

test('a new file with a pixel radius fails', () => {
  assert.equal(compare({ 'new.css': 1 }, {}).length, 1)
})

test('a baseline that is too high must be lowered', () => {
  assert.match(compare({ 'x.css': 1 }, { 'x.css': 2 })[0], /Lower the baseline/)
  assert.match(compare({}, { 'gone.css': 1 })[0], /not in the tree/)
})

test('matching counts pass', () => {
  assert.deepEqual(compare({ 'x.css': 2 }, { 'x.css': 2 }), [])
})
