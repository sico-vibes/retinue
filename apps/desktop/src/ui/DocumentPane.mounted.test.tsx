// @vitest-environment happy-dom
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { act, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { DocumentPane, OUTLINE_MIN_PANE_WIDTH } from './DocumentPane'
import { DOC_CHAT_MIN, DOC_KEYBOARD_STEP, DOC_PANE_MIN, DOC_PANE_STORAGE_KEY } from './DocumentPaneResize'
import { closeDocument, getOpenDocument, openDocument, registerDocumentPanel } from './documentStore'
import { setMediaScope } from './mediaScope'

const h = vi.hoisted(() => ({
  rpc: vi.fn(),
  revealInExplorer: vi.fn().mockResolvedValue(undefined),
}))

vi.mock('../tauri', () => ({
  rpc: h.rpc,
  revealInExplorer: h.revealInExplorer,
  inDesktop: true,
  previewMode: false,
}))

const sampleMarkdown = [
  '# Architecture Overview',
  '',
  'First paragraph with enough prose to wrap comfortably.',
  '',
  '## Layout',
  '',
  'Details about the grid layout.',
  '',
  '### Outline',
  '',
  'Details about the collapsible outline.',
].join('\n')

type ResizeCallback = (entries: Array<{ target: Element; contentRect: { width: number; height: number } }>) => void
let resizeObservers: Array<{ callback: ResizeCallback; elements: Set<Element> }> = []

class FakeResizeObserver {
  private record: { callback: ResizeCallback; elements: Set<Element> }
  constructor(callback: ResizeCallback) {
    this.record = { callback, elements: new Set() }
    resizeObservers.push(this.record)
  }
  observe(element: Element) { this.record.elements.add(element) }
  unobserve(element: Element) { this.record.elements.delete(element) }
  disconnect() { this.record.elements.clear() }
}

function emitResize(element: Element, width: number) {
  act(() => {
    for (const observer of resizeObservers) {
      if (observer.elements.has(element)) observer.callback([{ target: element, contentRect: { width, height: 700 } }])
    }
  })
}

function mockRect(element: Element, width: number) {
  vi.spyOn(element, 'getBoundingClientRect').mockReturnValue({
    x: 0, y: 0, top: 0, left: 0, right: width, bottom: 700, width, height: 700, toJSON: () => ({}),
  } as DOMRect)
}

function mount(node: ReactNode) {
  const host = document.createElement('div')
  document.body.append(host)
  const root: Root = createRoot(host)
  act(() => { root.render(node) })
  return {
    host,
    rerender(next: ReactNode) { act(() => { root.render(next) }) },
    async settle() { await act(async () => { for (let i = 0; i < 6; i++) await Promise.resolve() }) },
    unmount() { act(() => root.unmount()); host.remove() },
  }
}

const views: Array<{ unmount: () => void }> = []
let releasePanel: (() => void) | null = null

beforeEach(() => {
  resizeObservers = []
  const store = new Map<string, string>()
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => { store.set(key, value) },
    removeItem: (key: string) => { store.delete(key) },
  })
  vi.stubGlobal('ResizeObserver', FakeResizeObserver)
  h.rpc.mockReset()
  h.revealInExplorer.mockReset().mockResolvedValue(undefined)
  h.rpc.mockImplementation(async (method: string) => {
    if (method === 'media.preview') {
      return {
        status: 'ok',
        name: 'overview.md',
        relativePath: 'docs/overview.md',
        kind: 'text',
        mediaType: 'text/markdown',
        size: sampleMarkdown.length,
        text: sampleMarkdown,
        truncated: false,
      }
    }
    throw new Error(`unexpected rpc ${method}`)
  })
  releasePanel = registerDocumentPanel()
  setMediaScope({ sessionId: 's1', projectPath: 'C:/work/retinue' })
  openDocument('docs/overview.md')
})

afterEach(() => {
  for (const view of views.splice(0)) view.unmount()
  closeDocument()
  releasePanel?.()
  releasePanel = null
  setMediaScope(null)
  document.documentElement.style.removeProperty('--doc-user-w')
  vi.restoreAllMocks()
})

async function renderInShell({ expanded = false, onToggleExpanded = vi.fn(), paneW = 640, chatW = 520 } = {}) {
  const doc = { path: 'docs/overview.md', title: 'overview.md', sessionId: 's1' }
  const tree = (exp: boolean) => (
    <main className={`app-shell doc-open${exp ? ' doc-expanded' : ''}`}>
      <section className="conversation-pane" />
      <DocumentPane doc={doc} expanded={exp} onToggleExpanded={onToggleExpanded} onOpenLink={() => undefined} />
    </main>
  )
  const view = mount(tree(expanded))
  views.push(view)
  const shell = view.host.querySelector<HTMLElement>('.app-shell')!
  const chat = view.host.querySelector<HTMLElement>('.conversation-pane')!
  const pane = view.host.querySelector<HTMLElement>('.document-pane')!
  mockRect(chat, chatW)
  mockRect(pane, paneW)
  emitResize(pane, paneW)
  await view.settle()
  return { view, shell, chat, pane, tree, onToggleExpanded }
}

describe('DocumentPane resizing and responsive outline', () => {
  it('resizes via pointer drag on the left edge, clamps to keep chat and doc usable, and persists', async () => {
    const { shell, pane } = await renderInShell({ paneW: 540, chatW: 500 })
    const handle = pane.querySelector<HTMLDivElement>('[role="separator"]')!
    expect(handle).not.toBeNull()
    expect(handle.getAttribute('aria-orientation')).toBe('vertical')
    expect(handle.getAttribute('aria-valuemin')).toBe(String(DOC_PANE_MIN))
    expect(handle.getAttribute('aria-valuenow')).toBe('540')

    // Drag left by 100px -> document pane widens from 540 to 640.
    act(() => {
      handle.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, pointerId: 1, clientX: 600 }))
      handle.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, pointerId: 1, clientX: 500 }))
    })
    expect(shell.style.getPropertyValue('--doc-user-w')).toBe('640px')
    expect(handle.classList.contains('dragging')).toBe(true)
    // Not written to localStorage until pointerup.
    expect(localStorage.getItem(DOC_PANE_STORAGE_KEY)).toBeNull()

    // Dragging far left clamps so chat keeps at least DOC_CHAT_MIN (540 + 500 - 320 = 720).
    const maxExpected = 540 + 500 - DOC_CHAT_MIN
    act(() => {
      handle.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, pointerId: 1, clientX: 0 }))
      handle.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 1, clientX: 0 }))
    })
    expect(shell.style.getPropertyValue('--doc-user-w')).toBe(`${maxExpected}px`)
    expect(localStorage.getItem(DOC_PANE_STORAGE_KEY)).toBe(String(maxExpected))
    expect(handle.classList.contains('dragging')).toBe(false)

    // Dragging far right clamps at DOC_PANE_MIN.
    mockRect(pane, maxExpected)
    act(() => {
      handle.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, pointerId: 2, clientX: 300 }))
      handle.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, pointerId: 2, clientX: 1200 }))
      handle.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 2, clientX: 1200 }))
    })
    expect(shell.style.getPropertyValue('--doc-user-w')).toBe(`${DOC_PANE_MIN}px`)
    expect(localStorage.getItem(DOC_PANE_STORAGE_KEY)).toBe(String(DOC_PANE_MIN))
  })

  it('supports keyboard ArrowLeft, ArrowRight, Shift+Arrow, Home and double-click reset', async () => {
    const { shell, pane } = await renderInShell({ paneW: 560, chatW: 560 })
    const handle = pane.querySelector<HTMLDivElement>('[role="separator"]')!

    act(() => { handle.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'ArrowLeft' })) })
    expect(shell.style.getPropertyValue('--doc-user-w')).toBe(`${560 + DOC_KEYBOARD_STEP}px`)
    expect(localStorage.getItem(DOC_PANE_STORAGE_KEY)).toBe(String(560 + DOC_KEYBOARD_STEP))
    expect(handle.getAttribute('aria-valuenow')).toBe(String(560 + DOC_KEYBOARD_STEP))

    act(() => { handle.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'ArrowRight' })) })
    expect(shell.style.getPropertyValue('--doc-user-w')).toBe('560px')

    act(() => { handle.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'ArrowLeft', shiftKey: true })) })
    expect(shell.style.getPropertyValue('--doc-user-w')).toBe('624px')

    act(() => { handle.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Home' })) })
    expect(shell.style.getPropertyValue('--doc-user-w')).toBe('')
    expect(localStorage.getItem(DOC_PANE_STORAGE_KEY)).toBeNull()

    // Resize again, then double-click to reset.
    act(() => { handle.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'ArrowLeft' })) })
    expect(shell.style.getPropertyValue('--doc-user-w')).toBe(`${560 + DOC_KEYBOARD_STEP}px`)
    act(() => { handle.dispatchEvent(new MouseEvent('dblclick', { bubbles: true })) })
    expect(shell.style.getPropertyValue('--doc-user-w')).toBe('')
    expect(localStorage.getItem(DOC_PANE_STORAGE_KEY)).toBeNull()
  })

  it('restores saved width from localStorage on mount, hides the handle when expanded, and cleans up on unmount', async () => {
    localStorage.setItem(DOC_PANE_STORAGE_KEY, '712')
    const { view, shell, tree } = await renderInShell({ paneW: 712, chatW: 480 })
    expect(shell.style.getPropertyValue('--doc-user-w')).toBe('712px')
    expect(shell.querySelector('[role="separator"]')).not.toBeNull()

    // Expanding hides the separator.
    view.rerender(tree(true))
    expect(shell.querySelector('[role="separator"]')).toBeNull()
    expect(shell.style.getPropertyValue('--doc-user-w')).toBe('')

    // Restoring from expanded brings back the separator and the width.
    view.rerender(tree(false))
    expect(shell.querySelector('[role="separator"]')).not.toBeNull()
    expect(shell.style.getPropertyValue('--doc-user-w')).toBe('712px')

    view.unmount()
    expect(shell.style.getPropertyValue('--doc-user-w')).toBe('')
  })

  it('collapses the outline based on the document pane width while keeping the Outline toggle working', async () => {
    const { pane } = await renderInShell({ paneW: OUTLINE_MIN_PANE_WIDTH + 60, chatW: 480 })
    const outlineButton = () => pane.querySelector<HTMLButtonElement>('button[aria-label="Outline"]')!
    expect(pane.querySelector('nav[aria-label="Outline"]')).not.toBeNull()
    expect(outlineButton().getAttribute('aria-pressed')).toBe('true')

    // Narrowing below OUTLINE_MIN_PANE_WIDTH auto-collapses the outline so markdown text stays readable.
    emitResize(pane, OUTLINE_MIN_PANE_WIDTH - 120)
    expect(pane.querySelector('nav[aria-label="Outline"]')).toBeNull()
    expect(outlineButton().getAttribute('aria-pressed')).toBe('false')

    // Widening back above the threshold restores the outline when the user has not overridden it.
    emitResize(pane, OUTLINE_MIN_PANE_WIDTH + 40)
    expect(pane.querySelector('nav[aria-label="Outline"]')).not.toBeNull()
    expect(outlineButton().getAttribute('aria-pressed')).toBe('true')

    // Narrow again, then explicitly open the outline with the toggle button.
    emitResize(pane, OUTLINE_MIN_PANE_WIDTH - 140)
    expect(pane.querySelector('nav[aria-label="Outline"]')).toBeNull()
    act(() => { outlineButton().click() })
    expect(pane.querySelector('nav[aria-label="Outline"]')).not.toBeNull()
    expect(outlineButton().getAttribute('aria-pressed')).toBe('true')

    // Toggling again closes it.
    act(() => { outlineButton().click() })
    expect(pane.querySelector('nav[aria-label="Outline"]')).toBeNull()
    expect(outlineButton().getAttribute('aria-pressed')).toBe('false')
  })

  it('keeps source toggle, expand button and Escape-to-close working', async () => {
    const onToggleExpanded = vi.fn()
    const { pane } = await renderInShell({ onToggleExpanded })

    const sourceButton = pane.querySelector<HTMLButtonElement>('button[aria-label="Show source"]')!
    act(() => { sourceButton.click() })
    expect(pane.querySelector('pre.document-source')).not.toBeNull()
    const formattedButton = pane.querySelector<HTMLButtonElement>('button[aria-label="Show formatted"]')!
    act(() => { formattedButton.click() })
    expect(pane.querySelector('article.document-markdown')).not.toBeNull()

    const widenButton = pane.querySelector<HTMLButtonElement>('button[aria-label="Widen the document"]')!
    act(() => { widenButton.click() })
    expect(onToggleExpanded).toHaveBeenCalledTimes(1)

    act(() => { pane.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Escape' })) })
    expect(getOpenDocument()).toBeNull()
  })

  it('wires --doc-w in Stone, Haze and Professional CSS and uses a container query for narrow outlines', () => {
    const read = (rel: string) => readFileSync(fileURLToPath(new URL(rel, import.meta.url)), 'utf8')
    const docCss = read('./documentPane.css')
    const hazeCss = read('./themes/haze-zephium.css')
    const proCss = read('./professional.css')

    expect(docCss).toContain('--doc-user-w')
    expect(docCss).toContain('--doc-min-w: min(360px, var(--doc-max-w))')
    expect(docCss).toContain('container: document-pane / inline-size')
    expect(docCss).toContain('@container document-pane')
    expect(docCss).not.toMatch(/@media\s*\(max-width:\s*1180px\)\s*\{[^}]*\.document-outline/)
    expect(hazeCss).toContain('.app-shell.doc-open')
    expect(hazeCss).toContain('.app-shell.doc-open.doc-expanded')
    expect(hazeCss).toContain('var(--doc-w)')
    expect(proCss).toContain('.app-shell.doc-open')
    expect(proCss).toContain('var(--doc-w)')
    const deskCss = read('./desk/desk.css')
    expect(deskCss).toContain('.desk-shell.doc-open')
    expect(deskCss).toContain('var(--doc-w)')
  })
})
