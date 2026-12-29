import { useEffect, useRef } from 'react'
import { Terminal as XTerm, type ITheme } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'
import '@xterm/xterm/css/xterm.css'
import { terminalResize, terminalWrite, type TerminalExit } from '../tauri'
import { attachTerminal } from './terminalHub'
import { openSafeLink } from './openSafeLink'
import { terminalLinks } from './terminalLinks'
import { onReducedMotionChange, reducedMotion } from './reducedMotion'
/** Whether a CSS colour is dark, read through a 1x1 canvas so any colour syntax the page uses works. */
function isDark(color: string): boolean {
  try {
    const canvas = document.createElement('canvas')
    canvas.width = canvas.height = 1
    const context = canvas.getContext('2d', { willReadFrequently: true })!
    context.fillStyle = '#000'
    context.fillStyle = color
    context.fillRect(0, 0, 1, 1)
    const [r, g, b] = context.getImageData(0, 0, 1, 1).data
    return (0.2126 * r! + 0.7152 * g! + 0.0722 * b!) < 128
  } catch { return true }
}

const DARK_ANSI = { black: '#2b2d30', red: '#ff6b6b', green: '#3ddc97', yellow: '#ffae42', blue: '#6ea8ff', magenta: '#d68cf0', cyan: '#5fd1d9', white: '#d7d7d4', brightBlack: '#6b6e73', brightRed: '#ff8f8f', brightGreen: '#6ee7b0', brightYellow: '#ffc470', brightBlue: '#93bdff', brightMagenta: '#e4aef5', brightCyan: '#8be0e6', brightWhite: '#f3f3f2' }
const LIGHT_ANSI = { black: '#2b2d30', red: '#c9304a', green: '#117a55', yellow: '#8a5a00', blue: '#2556b8', magenta: '#8a3fb0', cyan: '#0e7a86', white: '#70726f', brightBlack: '#55585c', brightRed: '#d23a52', brightGreen: '#14875f', brightYellow: '#a86a00', brightBlue: '#2f6bd6', brightMagenta: '#a04bc8', brightCyan: '#12909e', brightWhite: '#1b1b1a' }

/** The terminal wears the look's own tokens; the dock surface behind it supplies the background. */
export function themeFor(host: HTMLElement): ITheme {
  const css = getComputedStyle(host)
  const text = css.getPropertyValue('--text-1').trim() || '#f3f3f2'
  const dark = !isDark(text)
  const ansi = dark ? DARK_ANSI : LIGHT_ANSI
  // Red, green and amber are the look's own, so a failed test is the same red here as in the conversation.
  const own = (name: string, fallback: string) => { const value = css.getPropertyValue(name).trim(); return /^#[0-9a-f]{6}$/i.test(value) ? value : fallback }
  const status = { red: own('--status-danger', ansi.red), green: own('--status-success', ansi.green), yellow: own('--status-working', ansi.yellow) }
  return { ...ansi, ...status, background: '#00000000', foreground: text, cursor: text, cursorAccent: css.getPropertyValue('--surface-panel').trim() || '#161616', selectionBackground: dark ? 'rgba(120, 160, 255, 0.35)' : 'rgba(47, 107, 214, 0.28)' }
}

/** One shell drawn by xterm. Loaded only when the first terminal opens, so xterm stays out of the start-up bundle. */
export default function TerminalView({ tabId, label, active, onExit, onFocusLost }: { tabId: string; label: string; active: boolean; onExit: (exit: TerminalExit) => void; onFocusLost: () => void }) {
  const host = useRef<HTMLDivElement | null>(null)
  const term = useRef<XTerm | null>(null)
  const fit = useRef<FitAddon | null>(null)
  const onExitRef = useRef(onExit)
  onExitRef.current = onExit

  useEffect(() => {
    const node = host.current
    if (!node) return
    const css = getComputedStyle(node)
    const instance = new XTerm({
      allowTransparency: true,
      cursorBlink: !reducedMotion(),
      cursorStyle: 'bar',
      fontFamily: css.getPropertyValue('--font-mono').trim() || 'Consolas, monospace',
      fontSize: 13,
      lineHeight: 1.25,
      scrollback: 5000,
      // Text must stay readable on whatever the dock sits over, in every look.
      minimumContrastRatio: 4.5,
      theme: themeFor(node),
    })
    const fitAddon = new FitAddon()
    instance.loadAddon(fitAddon)
    instance.open(node)
    const links = instance.registerLinkProvider({
      provideLinks: (lineNumber, callback) => {
        const line = instance.buffer.active.getLine(lineNumber - 1)?.translateToString(true) ?? ''
        const found = terminalLinks(line)
        callback(found.length ? found.map((link) => ({ text: link.url, range: { start: { x: link.start, y: lineNumber }, end: { x: link.end, y: lineNumber } }, activate: () => openSafeLink(link.url) })) : undefined)
      },
    })
    term.current = instance
    fit.current = fitAddon
    // Keys the app keeps: Ctrl+` hides the dock; copy and paste behave like the rest of Windows.
    instance.attachCustomKeyEventHandler((event) => {
      if (event.type !== 'keydown') return true
      if (event.ctrlKey && event.code === 'Backquote') return false
      if (event.ctrlKey && !event.shiftKey && event.code === 'KeyC' && instance.hasSelection()) { void navigator.clipboard.writeText(instance.getSelection()).catch(() => undefined); instance.clearSelection(); return false }
      if (event.ctrlKey && !event.altKey && event.code === 'KeyV') return false
      if (event.ctrlKey && event.shiftKey && event.code === 'KeyC') { if (instance.hasSelection()) void navigator.clipboard.writeText(instance.getSelection()).catch(() => undefined); return false }
      return true
    })
    const input = instance.onData((data) => { void terminalWrite(tabId, data).catch(() => undefined) })
    const resized = instance.onResize(({ cols, rows }) => { void terminalResize(tabId, cols, rows).catch(() => undefined) })
    const detach = attachTerminal(tabId, {
      write: (data) => instance.write(data),
      exit: (exit) => { instance.write(`\r\n\x1b[2m[Process exited${exit.exitCode === null ? '' : ` with code ${exit.exitCode}`}]\x1b[0m\r\n`); onExitRef.current(exit) },
    })
    let frame = 0
    const refit = () => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(() => { if (node.offsetParent !== null && node.clientWidth > 0 && node.clientHeight > 0) { try { fitAddon.fit() } catch { /* hidden while measuring */ } } })
    }
    const observer = new ResizeObserver(refit)
    observer.observe(node)
    // A look or theme change repaints the terminal with the new tokens.
    const retheme = new MutationObserver(() => { instance.options.theme = themeFor(node) })
    retheme.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme', 'data-style', 'data-surface-theme', 'data-pack'] })
    const stopListening = onReducedMotionChange(() => { instance.options.cursorBlink = !reducedMotion() })
    refit()
    return () => {
      cancelAnimationFrame(frame)
      observer.disconnect()
      retheme.disconnect()
      stopListening()
      links.dispose()
      detach()
      input.dispose()
      resized.dispose()
      instance.dispose()
      term.current = null
      fit.current = null
    }
  }, [tabId])

  useEffect(() => {
    if (!active) return
    const frame = requestAnimationFrame(() => { try { fit.current?.fit() } catch { /* not measurable yet */ } term.current?.focus() })
    return () => cancelAnimationFrame(frame)
  }, [active])

  return <div className="terminal-view" hidden={!active} ref={host} role="group" aria-label={label} onKeyDown={(event) => { if (event.key === 'Escape' && event.shiftKey) { event.preventDefault(); onFocusLost() } }} />
}
