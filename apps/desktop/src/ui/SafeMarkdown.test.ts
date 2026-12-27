import { describe, expect, it } from 'vitest'
import { parseMarkdownBlocks, tokenizeInlineMarkdown } from './SafeMarkdown'

describe('safe Markdown parsing', () => {
  it('parses supported block syntax and keeps one list nesting level', () => {
    const blocks = parseMarkdownBlocks('# Heading\n\nParagraph\ncontinued\n\n- one\n  - nested\n\n> quote\n\n| A | B |\n| --- | --- |\n| x | y |\n\n```ts\nconst x = 1\n```')
    expect(blocks.map((block) => block.kind)).toEqual(['heading', 'paragraph', 'list', 'quote', 'table', 'code'])
    expect(blocks[2]?.items).toEqual([{ depth: 0, text: 'one' }, { depth: 1, text: 'nested' }])
    expect(blocks[4]?.rows).toEqual([['A', 'B'], ['x', 'y']])
    expect(blocks[5]).toMatchObject({ language: 'ts', text: 'const x = 1' })
  })

  it('reads deeper headings and thematic breaks, as research reports use them', () => {
    // Owner report, 16 November 2026: "####" and "---" showed as plain text in a report.
    const blocks = parseMarkdownBlocks('#### Risks\nA paragraph\n---\n\n* * *\n\n## Closed ##\n\n- a\n- b')
    expect(blocks.map((block) => block.kind)).toEqual(['heading', 'paragraph', 'rule', 'rule', 'heading', 'list'])
    expect(blocks[0]).toMatchObject({ level: 4, text: 'Risks' })
    expect(blocks[1]).toMatchObject({ text: 'A paragraph' })
    expect(blocks[4]).toMatchObject({ level: 2, text: 'Closed' })
    expect(parseMarkdownBlocks('####### seven')[0]).toMatchObject({ kind: 'paragraph' })
  })

  it('supports ordered lists, emphasis, strong text, inline code, and safe web links', () => {
    expect(parseMarkdownBlocks('1. first\n2. second')[0]).toMatchObject({ kind: 'list', ordered: true })
    const tokens = tokenizeInlineMarkdown('**strong** *em* `code` [web](https://example.invalid/path) [bad](javascript:alert(1))')
    expect(tokens.slice(0, 7)).toEqual([
      { kind: 'strong', text: 'strong' }, { kind: 'text', text: ' ' }, { kind: 'em', text: 'em' }, { kind: 'text', text: ' ' },
      { kind: 'code', text: 'code' }, { kind: 'text', text: ' ' }, { kind: 'link', text: 'web', url: 'https://example.invalid/path' },
    ])
    // The unsafe link stays literal text, however the tokenizer splits it.
    const rest = tokens.slice(7)
    expect(rest.every((token) => token.kind === 'text')).toBe(true)
    expect(rest.map((token) => token.text).join('')).toBe(' [bad](javascript:alert(1))')
  })

  it('keeps underscore identifiers and dunder names literal while allowing boundary emphasis', () => {
    expect(tokenizeInlineMarkdown('foo_bar_baz __init__ _emphasis_')).toEqual([
      { kind: 'text', text: 'foo_bar_baz __init__ ' }, { kind: 'em', text: 'emphasis' },
    ])
  })

  it('falls back to literal text for unmatched or unsupported syntax', () => {
    expect(tokenizeInlineMarkdown('**unfinished and <script>alert(1)</script>')).toEqual([{ kind: 'text', text: '**unfinished and <script>alert(1)</script>' }])
    expect(parseMarkdownBlocks('<img src=x onerror=alert(1)>')[0]).toMatchObject({ kind: 'paragraph', text: '<img src=x onerror=alert(1)>' })
    expect(parseMarkdownBlocks('```unterminated\ntext')).toMatchObject([{ kind: 'literal', text: '```unterminated\ntext' }])
  })

  it('keeps one ordered list through sub-points, blank lines and indented text', () => {
    const blocks = parseMarkdownBlocks('1. Install\n2. Build\n   - the desktop crate\n     1. debug\n        - deeper stays on the third level\n\n   Use a short path.\n\n3. Ship')
    expect(blocks).toHaveLength(1)
    expect(blocks[0]).toMatchObject({ kind: 'list', ordered: true, start: 1 })
    expect(blocks[0]?.items?.map((item) => [item.depth, item.number ?? '-', item.text])).toEqual([
      [0, 1, 'Install'], [0, 2, 'Build'], [1, '-', 'the desktop crate'], [2, 1, 'debug'], [2, '-', 'deeper stays on the third level\n\nUse a short path.'], [0, 3, 'Ship'],
    ])
  })

  it('goes on counting where a paragraph or a code block splits an ordered list', () => {
    const blocks = parseMarkdownBlocks('1. Run\n   ```sh\n   npm test\n     nested\n   ```\n2. Read it\n\nThen:\n\n3. Ship')
    expect(blocks.map((block) => [block.kind, block.start ?? null])).toEqual([['list', 1], ['code', null], ['list', 2], ['paragraph', null], ['list', 3]])
    expect(blocks[1]).toMatchObject({ language: 'sh', text: 'npm test\n  nested' })
  })

  it('starts a new list when the kind changes, and reads tasks and strike-through', () => {
    const blocks = parseMarkdownBlocks('1. one\n- [x] done\n- [ ] open\n- [link](https://example.invalid)')
    expect(blocks.map((block) => block.ordered)).toEqual([true, false])
    expect(blocks[1]?.items).toEqual([{ depth: 0, text: 'done', task: 'done' }, { depth: 0, text: 'open', task: 'open' }, { depth: 0, text: '[link](https://example.invalid)' }])
    expect(tokenizeInlineMarkdown('~~old~~ new, ~5 files, `~~x~~`')).toEqual([
      { kind: 'del', text: 'old' }, { kind: 'text', text: ' new, ~5 files, ' }, { kind: 'code', text: '~~x~~' },
    ])
  })
})
