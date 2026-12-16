import { lazy, Suspense, useMemo, useState, type ReactNode } from 'react'
import { VisualReply, visualFence } from './VisualReply'
const OpenUiBlock = lazy(() => import('./openui/OpenUiBlock').then((module) => ({ default: module.OpenUiBlock })))
import { Copy, Github, Paperclip } from 'lucide-react'
import { ReplyIcon } from './replyIcons'
import { RichChart } from './RichChart'
import { RichTable } from './RichTable'
import { isLocalPath, isPreviewablePath } from './mediaScope'
import { LazyMediaDialog as MediaDialog, LazyMediaPreview as MediaPreview } from './LazyMedia'
import { openDocument } from './documentStore'
import { parseChartSpec, parseDelimited, parseTableSpec, tableFromJson, tableFromMarkdownRows, type DataTable, type Parsed } from './richData'

type InlineToken = { kind: 'text' | 'code' | 'strong' | 'em' | 'link' | 'file' | 'mark' | 'icon'; text: string; url?: string }
export type MarkdownBlock = { kind: 'paragraph' | 'heading' | 'quote' | 'code' | 'list' | 'table' | 'literal' | 'image' | 'rule'; text?: string; src?: string; level?: number; language?: string; rows?: string[][]; ordered?: boolean; items?: Array<{ depth: number; text: string }> }

function safeHttpUrl(value: string) {
  try {
    const url = new URL(value)
    return (url.protocol === 'http:' || url.protocol === 'https:') && !url.username && !url.password ? url.href : null
  } catch { return null }
}

export function tokenizeInlineMarkdown(text: string): InlineToken[] {
  const tokens: InlineToken[] = []
  const pattern = /(`[^`\n]+`|==[^=\n]+==|:lucide-[a-z0-9-]+:|\*\*[^*\n]+\*\*|\*[^*\n]+\*|(?<![\p{L}\p{N}_])_[^_\n]+_(?![\p{L}\p{N}_])|\[[^\]\n]+\]\(https?:\/\/[^\s)]+\)|\[[^\]\n]+\]\((?!https?:\/\/)[^\s)]+\)|https?:\/\/[^\s<>"']+)/giu
  let cursor = 0
  for (const match of text.matchAll(pattern)) {
    const index = match.index ?? 0
    if (index > cursor) tokens.push({ kind: 'text', text: text.slice(cursor, index) })
    const value = match[0]
    if (value.startsWith('`')) tokens.push({ kind: 'code', text: value.slice(1, -1) })
    else if (value.startsWith('==')) tokens.push({ kind: 'mark', text: value.slice(2, -2) })
    else if (value.startsWith(':lucide-')) tokens.push({ kind: 'icon', text: value.slice(8, -1) })
    else if (value.startsWith('**') || value.startsWith('__')) tokens.push({ kind: 'strong', text: value.slice(2, -2) })
    else if (value.startsWith('*') || value.startsWith('_')) tokens.push({ kind: 'em', text: value.slice(1, -1) })
    else if (/^https?:\/\//i.test(value)) {
      const { url, suffix } = trimBareUrlPunctuation(value)
      const safeUrl = safeHttpUrl(url)
      tokens.push(safeUrl ? { kind: 'link', text: url, url: safeUrl } : { kind: 'text', text: url })
      if (suffix) tokens.push({ kind: 'text', text: suffix })
    } else {
      const link = /^\[([^\]]+)\]\(([^)]+)\)$/.exec(value)
      const url = link ? safeHttpUrl(link[2]!) : null
      // A link to a file in the project (a document, audio or video the reply produced) opens a preview, never the web.
      const file = !url && link && isLocalPath(link[2]!) && isPreviewablePath(link[2]!) ? link[2]! : null
      tokens.push(url ? { kind: 'link', text: link![1]!, url } : file ? { kind: 'file', text: link![1]!, url: file } : { kind: 'text', text: value })
    }
    cursor = index + value.length
  }
  if (cursor < text.length) tokens.push({ kind: 'text', text: text.slice(cursor) })
  return tokens.length ? tokens : [{ kind: 'text', text }]
}

function trimBareUrlPunctuation(value: string) {
  let end = value.length
  while (end > 0 && /[.,!?;:]/.test(value[end - 1]!)) end -= 1
  for (const [opening, closing] of [['(', ')'], ['[', ']'], ['{', '}']]) {
    while (value.slice(0, end).endsWith(closing) && countCharacter(value.slice(0, end), closing) > countCharacter(value.slice(0, end), opening)) end -= 1
  }
  return { url: value.slice(0, end), suffix: value.slice(end) }
}

function countCharacter(value: string, character: string) {
  return value.split(character).length - 1
}

function isTableSeparator(line: string) {
  const cells = line.trim().replace(/^\||\|$/g, '').split('|').map((cell) => cell.trim())
  return cells.length > 1 && cells.every((cell) => /^:?-{3,}:?$/.test(cell))
}

function cells(line: string) { return line.trim().replace(/^\||\|$/g, '').split('|').map((cell) => cell.trim()) }

/** A thematic break: three or more `-`, `*` or `_`, optionally spaced. */
const RULE = /^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/

export function parseMarkdownBlocks(source: string): MarkdownBlock[] {
  const lines = source.replace(/\r\n?/g, '\n').split('\n')
  const blocks: MarkdownBlock[] = []
  let index = 0
  while (index < lines.length) {
    const line = lines[index] ?? ''
    if (!line.trim()) { index += 1; continue }
    const fence = /^```([^`]*)$/.exec(line)
    if (fence) {
      const code: string[] = []
      index += 1
      while (index < lines.length && !/^```\s*$/.test(lines[index] ?? '')) code.push(lines[index++] ?? '')
      if (index < lines.length) {
        index += 1
        blocks.push({ kind: 'code', text: code.join('\n'), language: fence[1]?.trim() ?? '' })
      } else blocks.push({ kind: 'literal', text: [line, ...code].join('\n') })
      continue
    }
    const image = /^!\[([^\]\n]*)\]\(([^)\s]+)(?:\s+"[^"]*")?\)\s*$/.exec(line)
    if (image) { blocks.push({ kind: 'image', text: image[1]!, src: image[2]! }); index += 1; continue }
    if (RULE.test(line)) { blocks.push({ kind: 'rule' }); index += 1; continue }
    const heading = /^(#{1,6})\s+(.+?)(?:\s+#+)?\s*$/.exec(line)
    if (heading) { blocks.push({ kind: 'heading', level: heading[1]!.length, text: heading[2]! }); index += 1; continue }
    if (line.startsWith('|') && isTableSeparator(lines[index + 1] ?? '')) {
      const rows = [cells(line)]
      index += 2
      while (index < lines.length && (lines[index] ?? '').startsWith('|')) rows.push(cells(lines[index++] ?? ''))
      blocks.push({ kind: 'table', rows })
      continue
    }
    if (/^>\s?/.test(line)) {
      const quote: string[] = []
      while (index < lines.length && /^>\s?/.test(lines[index] ?? '')) quote.push((lines[index++] ?? '').replace(/^>\s?/, ''))
      blocks.push({ kind: 'quote', text: quote.join('\n') })
      continue
    }
    if (/^\s*([-*+] |\d+\. )/.test(line)) {
      const items: Array<{ depth: number; text: string }> = []
      const ordered = /^\s*\d+\. /.test(line)
      while (index < lines.length && /^\s*([-*+] |\d+\. )/.test(lines[index] ?? '')) {
        const current = lines[index++] ?? ''
        const depth = Math.min(1, Math.floor((current.match(/^\s*/)?.[0].length ?? 0) / 2))
        items.push({ depth, text: current.replace(/^\s*(?:[-*+] |\d+\. )/, '') })
      }
      blocks.push({ kind: 'list', ordered, items })
      continue
    }
    const paragraph = [line]
    index += 1
    while (index < lines.length && (lines[index] ?? '').trim() && !/^(?:#{1,6}\s|```|>\s?|\s*[-*+] |\s*\d+\. )/.test(lines[index] ?? '') && !RULE.test(lines[index] ?? '') && !(lines[index] ?? '').startsWith('|') ) paragraph.push(lines[index++] ?? '')
    blocks.push({ kind: 'paragraph', text: paragraph.join('\n') })
  }
  return blocks
}

function CodeBlock({ language, code }: { language: string; code: string }) {
  const [copied, setCopied] = useState(false)
  const copy = async () => {
    try { await navigator.clipboard.writeText(code); setCopied(true); window.setTimeout(() => setCopied(false), 1200) } catch { setCopied(false) }
  }
  return <div className="message-code"><div className="message-code-header"><span>{language || 'Code'}</span><button type="button" onClick={() => void copy()} aria-label="Copy code"><Copy size={13} />{copied ? 'Copied' : 'Copy'}</button></div><pre><code>{code}</code></pre></div>
}

function RawNote({ children }: { children: string }) { return <p className="rich-invalid" role="note">{children}</p> }

function DualView({ table, code, language, initial }: { table: DataTable; code: string; language: string; initial: 'table' | 'code' }) {
  const [view, setView] = useState<'table' | 'code'>(initial)
  return <div className="rich-dual">
    <div className="rich-switch" role="group" aria-label="View"><button type="button" aria-pressed={view === 'table'} onClick={() => setView('table')}>Table</button><button type="button" aria-pressed={view === 'code'} onClick={() => setView('code')}>Raw</button></div>
    {view === 'table' ? <RichTable table={table} label={`${language.toUpperCase()} data as a table`} /> : <CodeBlock language={language} code={code} />}
  </div>
}

/** A fenced block: our declarative chart and table blocks, delimited data and JSON lists get a data view; everything else stays code. */
function FencedBlock({ language, code }: { language: string; code: string }) {
  const tag = language.trim().toLowerCase().split(/\s+/)[0] ?? ''
  const parsed = useMemo((): { kind: 'chart'; result: ReturnType<typeof parseChartSpec> } | { kind: 'table'; result: Parsed<DataTable> } | { kind: 'dual'; result: Parsed<DataTable>; initial: 'table' | 'code' } | null => {
    if (tag === 'retinue-chart') return { kind: 'chart', result: parseChartSpec(code) }
    if (tag === 'retinue-table') return { kind: 'table', result: parseTableSpec(code) }
    if (tag === 'csv' || tag === 'tsv') return { kind: 'dual', result: parseDelimited(code), initial: 'table' }
    if (tag === 'json') return /^\s*\[/.test(code) ? { kind: 'dual', result: tableFromJson(code), initial: 'code' } : null
    return null
  }, [tag, code])
  if (tag === 'openui') return <Suspense fallback={<CodeBlock language={language} code={code} />}><OpenUiBlock code={code} renderCode={() => <CodeBlock language={language} code={code} />} /></Suspense>
  if (!parsed) {
    const visual = visualFence(language, code)
    return visual ? <VisualReply code={code} start={visual.start} renderCode={() => <CodeBlock language={language} code={code} />} /> : <CodeBlock language={language} code={code} />
  }
  if (!parsed.result.ok) {
    return parsed.kind === 'dual' ? <CodeBlock language={language} code={code} /> : <><RawNote>{`This ${parsed.kind} block can't be drawn: ${parsed.result.reason} The raw block follows.`}</RawNote><CodeBlock language={language} code={code} /></>
  }
  if (parsed.kind === 'chart') return <RichChart spec={parsed.result.value} label={parsed.result.value.title ?? 'Chart'} />
  if (parsed.kind === 'table') return <RichTable table={parsed.result.value} label={parsed.result.value.title ?? 'Table'} />
  // A one-row JSON list is not worth a table view.
  if (parsed.initial === 'code' && parsed.result.value.rows.length < 2) return <CodeBlock language={language} code={code} />
  return <DualView table={parsed.result.value} code={code} language={tag} initial={parsed.initial} />
}

function MarkdownTable({ rows, renderCell }: { rows: string[][]; renderCell: (cell: string, key: string) => ReactNode }) {
  const table = useMemo(() => tableFromMarkdownRows(rows), [rows])
  if (!table.ok) return <RawNote>{table.reason}</RawNote>
  return <RichTable table={table.value} label="Table" renderCell={renderCell} />
}

/** An image the model wrote as Markdown: a file inside the project is previewed through the daemon; a web address is never fetched. */
function MarkdownImage({ alt, src, onOpenLink }: { alt: string; src: string; onOpenLink: (url: string) => void }) {
  if (isLocalPath(src)) return <MediaPreview path={src} alt={alt} />
  const url = safeHttpUrl(src)
  return <p className="markdown-remote-image">{url ? <><span>Remote image not loaded: </span><SafeLink url={url} text={alt || url} onOpenLink={onOpenLink} /></> : <span>Image not shown: {alt || 'unsupported address'}</span>}</p>
}

/** A link to a project file: opens it in the document panel beside the chat, or in a dialog where there is no panel (the companion). */
function FileLink({ path, text }: { path: string; text: string }) {
  const [open, setOpen] = useState(false)
  const show = () => { if (!openDocument(path, text)) setOpen(true) }
  return <>
    <button type="button" className="markdown-file-link" title={`Open ${path}`} onClick={show}><Paperclip size={12} aria-hidden="true" />{text}</button>
    {open && <MediaDialog path={path} title={text} onClose={() => setOpen(false)} />}
  </>
}

function SafeLink({ url, text, onOpenLink }: { url: string; text: string; onOpenLink: (url: string) => void }) {
  const parsed = new URL(url)
  const repository = parsed.hostname.toLowerCase() === 'github.com' && /^\/[^/]+\/[^/]+\/?$/.test(parsed.pathname) && text === url
    ? parsed.pathname.replace(/^\//, '').replace(/\/$/, '') : null
  return <a
    className={`markdown-link${repository ? ' markdown-repo-link' : ''}`}
    href={url}
    target="_blank"
    rel="noopener noreferrer"
    draggable={false}
    onClick={(event) => {
      event.preventDefault()
      if (event.button === 0) onOpenLink(url)
    }}
    onAuxClick={(event) => {
      event.preventDefault()
      if (event.button === 1) onOpenLink(url)
    }}
    onMouseDown={(event) => {
      if (event.button === 1) event.preventDefault()
    }}
  >{repository ? <><Github size={13} aria-hidden="true" /><span>GitHub · {repository}</span></> : text}</a>
}

export function SafeMarkdown({ text, onOpenLink }: { text: string; onOpenLink: (url: string) => void }) {
  const inline = (value: string, keyPrefix: string): ReactNode => tokenizeInlineMarkdown(value).map((token, index) => {
    const key = `${keyPrefix}-${index}`
    if (token.kind === 'code') return <code key={key}>{token.text}</code>
    if (token.kind === 'mark') return <mark key={key} className="reply-mark">{inline(token.text, key)}</mark>
    if (token.kind === 'icon') return <ReplyIcon key={key} name={token.text} />
    if (token.kind === 'strong') return <strong key={key}>{inline(token.text, key)}</strong>
    if (token.kind === 'em') return <em key={key}>{inline(token.text, key)}</em>
    if (token.kind === 'link') return <SafeLink key={key} url={token.url!} text={token.text} onOpenLink={onOpenLink} />
    if (token.kind === 'file') return <FileLink key={key} path={token.url!} text={token.text} />
    return <span key={key}>{token.text}</span>
  })
  return <div className="safe-markdown">{parseMarkdownBlocks(text).map((block, index) => {
    const key = `block-${index}`
    if (block.kind === 'literal') return <p key={key} className="markdown-literal">{block.text}</p>
    if (block.kind === 'code') return <FencedBlock key={key} language={block.language ?? ''} code={block.text ?? ''} />
    if (block.kind === 'image') return <MarkdownImage key={key} alt={block.text ?? ''} src={block.src ?? ''} onOpenLink={onOpenLink} />
    if (block.kind === 'heading') { const content = inline(block.text ?? '', key); return block.level === 1 ? <h2 key={key}>{content}</h2> : block.level === 2 ? <h3 key={key}>{content}</h3> : block.level === 3 ? <h4 key={key}>{content}</h4> : <h5 key={key}>{content}</h5> }
    if (block.kind === 'rule') return <hr key={key} />
    if (block.kind === 'quote') return <blockquote key={key}>{(block.text ?? '').split('\n').map((line, lineIndex) => <p key={`${key}-${lineIndex}`}>{inline(line, `${key}-${lineIndex}`)}</p>)}</blockquote>
    if (block.kind === 'list') {
      const Tag = block.ordered ? 'ol' : 'ul'
      return <Tag key={key}>{(block.items ?? []).map((item, itemIndex) => <li key={`${key}-${itemIndex}`} className={item.depth ? 'nested' : undefined}>{inline(item.text, `${key}-${itemIndex}`)}</li>)}</Tag>
    }
    if (block.kind === 'table') return <MarkdownTable key={key} rows={block.rows ?? []} renderCell={(cell, cellKey) => inline(cell, `${key}-${cellKey}`)} />
    return <p key={key}>{inline(block.text ?? '', key)}</p>
  })}</div>
}

/** Inline-only Markdown for mixed text such as a chat message with @mentions. */
export function SafeMarkdownInline({ text, onOpenLink }: { text: string; onOpenLink: (url: string) => void }): ReactNode {
  return <>{tokenizeInlineMarkdown(text).map((token, index) => {
    if (token.kind === 'code') return <code key={index}>{token.text}</code>
    if (token.kind === 'mark') return <mark key={index} className="reply-mark"><SafeMarkdownInline text={token.text} onOpenLink={onOpenLink} /></mark>
    if (token.kind === 'icon') return <ReplyIcon key={index} name={token.text} />
    if (token.kind === 'strong') return <strong key={index}><SafeMarkdownInline text={token.text} onOpenLink={onOpenLink} /></strong>
    if (token.kind === 'em') return <em key={index}><SafeMarkdownInline text={token.text} onOpenLink={onOpenLink} /></em>
    if (token.kind === 'link') return <SafeLink key={index} url={token.url!} text={token.text} onOpenLink={onOpenLink} />
    if (token.kind === 'file') return <FileLink key={index} path={token.url!} text={token.text} />
    return <span key={index}>{token.text}</span>
  })}</>
}
