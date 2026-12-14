import { describe, expect, it } from 'vitest'
import { conversationHtml } from './conversationHtml'

const session = {
  id: 's', runtimeId: 'r', title: 'Fix <parser>', projectPath: 'C:/work/app', createdAt: '2026-10-01T10:30:00Z',
  messages: [
    { id: 'u', role: 'user', text: 'Please fix it <script>alert(1)</script>', createdAt: '2026-10-01T10:30:01Z' },
    { id: 'a', role: 'assistant', text: 'Here is the change:\n\n```ts\nconst a = 1 < 2\n```\n\nDone.', createdAt: '2026-10-01T10:30:02Z' },
  ],
  tools: [{ id: 't', title: 'Read C:/secret/file', command: 'secret command', output: 'secret output', status: 'completed', createdAt: '2026-10-01T10:30:03Z' }],
}

describe('conversationHtml', () => {
  it('is one self-contained page that runs nothing', () => {
    const html = conversationHtml(session, 'Helper', new Date('2026-12-14T12:00:00Z'))
    expect(html.startsWith('<!DOCTYPE html>')).toBe(true)
    expect(html).toContain("default-src 'none'")
    expect(html).not.toMatch(/<script|<link|src=|href=/i)
  })
  it('escapes every value and keeps message order and code blocks', () => {
    const html = conversationHtml(session, 'Helper', new Date('2026-12-14T12:00:00Z'))
    expect(html).toContain('<title>Fix &lt;parser&gt;</title>')
    expect(html).toContain('&lt;script&gt;alert(1)&lt;/script&gt;')
    expect(html.indexOf('Please fix it')).toBeLessThan(html.indexOf('Here is the change'))
    expect(html).toContain('<pre>const a = 1 &lt; 2</pre>')
    expect(html).toContain('Employee: Helper')
    expect(html).toContain('Project: app')
  })
  it('renders **bold** and `code` without letting markup through', () => {
    const html = conversationHtml({ ...session, messages: [{ id: 'a', role: 'assistant', text: 'Edit **tests/a.ts** and run `npm <test>`', createdAt: '2026-10-01T10:30:02Z' }] }, 'Helper')
    expect(html).toContain('<strong>tests/a.ts</strong>')
    expect(html).toContain('<code>npm &lt;test&gt;</code>')
  })
  it('shows a step by kind and state only, never its command, output or path', () => {
    const html = conversationHtml(session, 'Helper')
    expect(html).toContain('Tool activity<span class="state">completed</span>')
    for (const secret of ['secret command', 'secret output', 'C:/secret']) expect(html).not.toContain(secret)
  })
})
