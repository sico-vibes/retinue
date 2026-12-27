// @vitest-environment happy-dom
import { expect, it } from 'vitest'
import { isComposerGap } from './composerGap'

it('counts the padding and the strip between the buttons, never a button, a chip or text', () => {
  document.body.innerHTML = '<div class="composer-box"><p id="line">Queued: one thing</p><textarea></textarea><div class="composer-control-strip"><div class="composer-controls-start"><button><svg></svg></button><span id="chip">file.ts</span></div></div></div><div class="composer-control-strip" id="other"></div>'
  const box = document.querySelector('.composer-box')!
  expect(isComposerGap(box, box)).toBe(true)
  expect(isComposerGap(box.querySelector('.composer-control-strip'), box)).toBe(true)
  expect(isComposerGap(box.querySelector('.composer-controls-start'), box)).toBe(true)
  for (const at of ['button', 'svg', '#chip', '#line', 'textarea']) expect(isComposerGap(box.querySelector(at), box), at).toBe(false)
  expect(isComposerGap(document.querySelector('#other'), box)).toBe(false)
  expect(isComposerGap(null, box)).toBe(false)
})
