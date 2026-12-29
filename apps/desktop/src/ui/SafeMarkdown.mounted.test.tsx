// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { SafeMarkdown, SafeMarkdownInline } from './SafeMarkdown'

const shellCss = readFileSync(resolve(process.cwd(), 'src/ui/shell.css'), 'utf8')

// The full Lucide set is 1,500 modules that Vitest transforms one by one (about 17 s); one icon stands in for it.
vi.mock('lucide-react/dist/esm/icons/index.js', async () => ({ Crown: (await import('lucide-react')).Crown }))

;(globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
let host: HTMLDivElement
let root: Root
afterEach(() => { if (root) act(() => root.unmount()); host?.remove() })

describe('SafeMarkdown mounted', () => {
  it('draws any Lucide icon a reply names, inside a table too, and leaves an empty header empty', async () => {
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    act(() => root.render(<SafeMarkdown text={['|  | Employee |', '|---|---|', '| :lucide-crown: | CEO |', '| :lucide-search: | Grey |', '| :lucide-not-a-real-icon: | Ada |'].join(String.fromCharCode(10))} onOpenLink={vi.fn()} />))
    await vi.waitFor(() => expect(host.querySelector('svg[aria-label="crown"]')).not.toBeNull())
    expect(host.querySelector('svg[aria-label="search"]')).not.toBeNull()
    expect(host.textContent).not.toContain(':lucide-crown:')
    await vi.waitFor(() => expect(host.textContent).toContain(':lucide-not-a-real-icon:'))
    expect(host.querySelector('th')?.textContent).not.toContain('Column 1')
  })

  it('draws formatting written inside other formatting, so no asterisks are left on screen', () => {
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    act(() => root.render(<><SafeMarkdown text="I am running on ==**Gemini 4 Neon**== and **`cargo`**." onOpenLink={vi.fn()} /><SafeMarkdownInline text="*see ==this==*" onOpenLink={vi.fn()} /></>))
    expect(host.querySelector('mark strong')?.textContent).toBe('Gemini 4 Neon')
    expect(host.querySelector('strong code')?.textContent).toBe('cargo')
    expect(host.querySelector('em mark')?.textContent).toBe('this')
    expect(host.textContent).not.toMatch(/\*|==|`/)
  })

  it('renders active content as elements but keeps HTML injection literal', () => {
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    act(() => root.render(<SafeMarkdown text={'# title\n\n<script>alert(1)</script>\n<img src=x onerror=alert(1)>'} onOpenLink={vi.fn()} />))
    expect(host.querySelector('h2')?.textContent).toBe('title')
    expect(host.querySelector('script, img')).toBeNull()
    expect(host.textContent).toContain('<script>alert(1)</script>')
    expect(host.textContent).toContain('<img src=x onerror=alert(1)>')
  })

  it('opens only a valid web link through its safe opener callback', () => {
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    const onOpenLink = vi.fn()
    act(() => root.render(<SafeMarkdown text="[web](https://example.invalid) [bad](javascript:alert(1))" onOpenLink={onOpenLink} />))
    const links = [...host.querySelectorAll<HTMLAnchorElement>('a.markdown-link')]
    expect(links).toHaveLength(1)
    const click = new MouseEvent('click', { button: 0, bubbles: true, cancelable: true })
    act(() => links[0]!.dispatchEvent(click))
    expect(onOpenLink).toHaveBeenCalledExactlyOnceWith('https://example.invalid/')
    expect(click.defaultPrevented).toBe(true)
    expect(host.textContent).toContain('[bad](javascript:alert(1))')
  })

  it.each([
    ['SafeMarkdown', SafeMarkdown],
    ['SafeMarkdownInline', SafeMarkdownInline],
  ] as const)('%s routes pointer activations through onOpenLink', (_name, Renderer) => {
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    const onOpenLink = vi.fn()
    act(() => root.render(<Renderer text="[web](https://example.invalid)" onOpenLink={onOpenLink} />))
    const link = host.querySelector<HTMLAnchorElement>('a.markdown-link')!
    const url = 'https://example.invalid/'

    const middle = new MouseEvent('auxclick', { button: 1, bubbles: true, cancelable: true })
    act(() => link.dispatchEvent(middle))
    expect(onOpenLink).toHaveBeenCalledExactlyOnceWith(url)
    expect(middle.defaultPrevented).toBe(true)

    onOpenLink.mockClear()
    const right = new MouseEvent('auxclick', { button: 2, bubbles: true, cancelable: true })
    act(() => link.dispatchEvent(right))
    expect(onOpenLink).not.toHaveBeenCalled()
    expect(right.defaultPrevented).toBe(true)

    for (const modifier of ['ctrlKey', 'metaKey'] as const) {
      onOpenLink.mockClear()
      const modified = new MouseEvent('click', { button: 0, [modifier]: true, bubbles: true, cancelable: true })
      act(() => link.dispatchEvent(modified))
      expect(onOpenLink).toHaveBeenCalledExactlyOnceWith(url)
      expect(modified.defaultPrevented).toBe(true)
    }

    onOpenLink.mockClear()
    const plain = new MouseEvent('click', { button: 0, bubbles: true, cancelable: true })
    act(() => link.dispatchEvent(plain))
    expect(onOpenLink).toHaveBeenCalledExactlyOnceWith(url)
    expect(plain.defaultPrevented).toBe(true)

    const middleDown = new MouseEvent('mousedown', { button: 1, bubbles: true, cancelable: true })
    act(() => link.dispatchEvent(middleDown))
    expect(middleDown.defaultPrevented).toBe(true)
    expect(link.getAttribute('draggable')).toBe('false')
  })
  it('turns a bare GitHub repository into a labelled link without fetching metadata', () => {
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    const onOpenLink = vi.fn()
    act(() => root.render(<SafeMarkdown text="See https://github.com/hardbeat920/monocode." onOpenLink={onOpenLink} />))
    const link = host.querySelector<HTMLAnchorElement>('a.markdown-repo-link')!
    expect(link.textContent).toBe('GitHub · hardbeat920/monocode')
    expect(link.href).toBe('https://github.com/hardbeat920/monocode')
    expect(host.textContent?.endsWith('.')).toBe(true)
    act(() => link.click())
    expect(onOpenLink).toHaveBeenCalledExactlyOnceWith(link.href)
  })

  it('clamps long unbroken tokens, link URLs and fenced code blocks inside the transcript column', () => {
    const style = document.createElement('style')
    style.textContent = shellCss
    document.head.append(style)
    try {
      const longToken = 'detail.command/detail.input.command/' + 'segment_'.repeat(20)
      const longUrl = 'https://example.invalid/' + 'very_long_unbroken_path_segment_'.repeat(6)
      const markdown = [
        `Inline \`${longToken}\` and [${longUrl}](${longUrl}).`,
        '',
        '- [TerminalDock.liveTool.mounted.test.tsx](file:///D:/Basem\'s/Coding/Retinue/apps/desktop/src/ui/TerminalDock.liveTool.mounted.test.tsx)',
        '',
        '```ts',
        `const veryLongLine = "${'x'.repeat(180)}"`,
        '```'
      ].join('\n')
      host = document.createElement('div'); document.body.append(host); root = createRoot(host)
      act(() => root.render(
        <section className="message-list">
          <div className="conversation-layout">
            <div className="chat-column">
              <article className="message-row agent">
                <div className="message-content">
                  <div className="message-bubble">
                    <SafeMarkdown text={markdown} onOpenLink={vi.fn()} />
                  </div>
                </div>
              </article>
            </div>
          </div>
        </section>
      ))
      const list = host.querySelector<HTMLElement>('.message-list')!
      const row = host.querySelector<HTMLElement>('.message-row')!
      const content = host.querySelector<HTMLElement>('.message-content')!
      const bubble = host.querySelector<HTMLElement>('.message-bubble')!
      const prose = host.querySelector<HTMLElement>('.safe-markdown')!
      const inlineCode = host.querySelector<HTMLElement>('.safe-markdown p code')!
      const link = host.querySelector<HTMLAnchorElement>('a.markdown-link')!
      const codeBox = host.querySelector<HTMLElement>('.message-code')!
      const pre = host.querySelector<HTMLElement>('.message-code pre')!

      expect(shellCss).toMatch(/\.message-content\s*\{[^}]*grid-template-columns:\s*minmax\(0,\s*1fr\)/)
      expect(getComputedStyle(list).overflowX).toBe('hidden')
      expect(getComputedStyle(list).minWidth).toMatch(/^0(px)?$/)
      expect(getComputedStyle(row).minWidth).toMatch(/^0(px)?$/)
      expect(getComputedStyle(content).minWidth).toMatch(/^0(px)?$/)
      expect(getComputedStyle(bubble).minWidth).toMatch(/^0(px)?$/)
      expect(getComputedStyle(prose).minWidth).toMatch(/^0(px)?$/)
      expect(getComputedStyle(prose).overflowWrap).toBe('anywhere')
      expect(getComputedStyle(inlineCode).overflowWrap).toBe('anywhere')
      expect(getComputedStyle(link).overflowWrap).toBe('anywhere')
      expect(getComputedStyle(codeBox).minWidth).toMatch(/^0(px)?$/)
      expect(getComputedStyle(codeBox).maxWidth).toBe('100%')
      expect(getComputedStyle(pre).overflowX).toBe('auto')
    } finally {
      style.remove()
    }
  })

  it('nests lists inside their item, continues the count, and draws tasks without raw symbols', () => {
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    act(() => root.render(<SafeMarkdown text={'1. one\n2. two\n   - sub\n3. three\n\nNow\n\n4. four\n\n- [x] finished\n- [ ] waiting ~~struck~~'} onOpenLink={vi.fn()} />))
    const lists = [...host.querySelectorAll<HTMLOListElement>('.safe-markdown > ol')]
    expect(lists.map((list) => [list.children.length, list.getAttribute('start')])).toEqual([[3, null], [1, '4']])
    expect(lists[0]!.children[1]!.querySelector('ul > li')?.textContent).toBe('sub')
    const tasks = [...host.querySelectorAll('li.task')]
    expect(tasks.map((task) => [task.textContent, task.querySelector('.plan-mark')?.getAttribute('data-status')])).toEqual([['Done: finished', 'completed'], ['To do: waiting struck', 'pending']])
    expect(host.querySelector('del')?.textContent).toBe('struck')
  })

  it('lays each block out in its own direction and keeps code left to right', () => {
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    act(() => root.render(<SafeMarkdown text={'مرحبا `npm test`\n\n- مرحبا\n- hello\n\n> שלום\n\n| A |  B |\n|---|---|\n| שלום | x |\n\n```sh\nls\n```'} onOpenLink={vi.fn()} />))
    expect([...host.querySelectorAll('.safe-markdown > p, li, blockquote p, td:not(.rich-open-col)')].every((node) => node.getAttribute('dir') === 'auto')).toBe(true)
    expect([host.querySelector('ul')?.getAttribute('dir'), host.querySelector('blockquote')?.getAttribute('dir')]).toEqual(['rtl', 'rtl'])
    expect([host.querySelector('p code')?.getAttribute('dir'), host.querySelector('pre')?.getAttribute('dir')]).toEqual(['ltr', 'ltr'])
  })

  it('colours known code and diff rows, copies the exact text, and wraps long lines on request', async () => {
    host = document.createElement('div'); document.body.append(host); root = createRoot(host)
    const width = vi.spyOn(HTMLElement.prototype, 'scrollWidth', 'get').mockReturnValue(900)
    const writeText = vi.fn(async () => undefined)
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true })
    try {
      act(() => root.render(<SafeMarkdown text={'```ts\nconst a = 1\n```\n\n```diff\n@@ -1 +1 @@\n-old\n+new\n```'} onOpenLink={vi.fn()} />))
      const [code, diff] = [...host.querySelectorAll('.message-code')]
      expect(code!.querySelector('.code-keyword')?.textContent).toBe('const')
      expect([...diff!.querySelectorAll('.code-row')].map((row) => row.className)).toEqual(['code-row hunk', 'code-row removed', 'code-row added'])
      const wrap = [...code!.querySelectorAll('button')].find((button) => button.textContent === 'Wrap')!
      expect([wrap.getAttribute('aria-pressed'), code!.hasAttribute('data-more')]).toEqual(['false', true])
      act(() => wrap.click())
      expect([wrap.getAttribute('aria-pressed'), code!.hasAttribute('data-wrap')]).toEqual(['true', true])
      await act(async () => diff!.querySelector<HTMLButtonElement>('[aria-label="Copy code"]')!.click())
      expect(writeText).toHaveBeenCalledWith('@@ -1 +1 @@\n-old\n+new')
    } finally { width.mockRestore() }
  })
})
