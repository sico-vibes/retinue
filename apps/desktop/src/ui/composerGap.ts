/** The empty parts of the message box: its padding, the strip under the text and the space between that strip's buttons. */
const GAPS = '.composer-control-strip, .composer-controls-start, .composer-controls-end'

/** Whether a press landed on the box itself, so the text box should take the keyboard. A button, a chip or a line of text is not a gap. */
export function isComposerGap(target: EventTarget | null, box: Element): boolean {
  return target === box || (target instanceof Element && box.contains(target) && target.matches(GAPS))
}
