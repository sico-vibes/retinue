import type { Session } from '../types'
import { buildConversationItems } from './conversation'
import { entityNoun } from './vocabulary'
import { themeStyle } from '../blob/retinue'

/**
 * A conversation as one self-contained HTML file (14 December 2026, from goose
 * #11977): the messages, styled, with code blocks, and each step of activity as
 * a marked row. No script and no outside resource (a CSP forbids both), so the
 * file opens anywhere and runs nothing; every value is escaped. Like the
 * Markdown export it is made to be shared, so a step shows only its kind and
 * state, never its command, output, path or diff.
 */

export function conversationHtml(session: Session, blobName: string, exportedAt = new Date()): string {
  const projectPath = session.projectPath ?? ''
  const projectName = projectPath.split(/[\\/]/).filter(Boolean).pop() ?? 'Unknown project'
  const dateValue = session.createdAt ?? session.updatedAt ?? exportedAt.toISOString()
  const date = new Date(dateValue)
  const dateLabel = Number.isNaN(date.valueOf()) ? 'Unknown date' : date.toISOString().slice(0, 10)
  const title = line(session.title) || 'Untitled conversation'
  const name = line(blobName) || 'Assistant'
  const body: string[] = []
  for (const item of buildConversationItems(session)) {
    if (item.kind === 'message') {
      const user = String(item.value?.role ?? item.value?.kind ?? '').toLowerCase() === 'user'
      const text = messageText(item.value)
      if (text) body.push(`<article class="msg ${user ? 'you' : 'bot'}"><header>${esc(user ? 'You' : name)}</header>${prose(text)}</article>`)
      continue
    }
    const activity = (item.activity ?? {}) as Record<string, unknown>
    const reported = String(activity.state ?? activity.status ?? '').toLowerCase()
    const state = ['completed', 'failed', 'running', 'started', 'rejected'].includes(reported) ? reported : 'reported'
    const label = item.activityKind === 'file' ? 'File activity' : item.activityKind === 'turn' ? 'Turn activity' : 'Tool activity'
    body.push(`<div class="step ${state}"><span class="dot"></span>${label}<span class="state">${state}</span></div>`)
  }
  const noun = entityNoun(themeStyle(), { capital: true })
  return `<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<title>${esc(title)}</title>
<style>${STYLE}</style></head>
<body><main>
<h1>${esc(title)}</h1>
<p class="facts">${esc(noun)}: ${esc(name)} · Project: ${esc(line(projectName))} · ${esc(dateLabel)}</p>
${body.join('\n')}
<footer>Exported from Retinue on ${esc(exportedAt.toISOString().slice(0, 10))}.</footer>
</main></body></html>
`
}

const STYLE = `:root{color-scheme:light dark;--bg:#f7f7f5;--fg:#1d1d1b;--muted:#6b6b66;--card:#fff;--line:#e4e4df;--you:#ecebff;--add:#1f7a3d;--del:#b3261e}
@media (prefers-color-scheme:dark){:root{--bg:#161615;--fg:#ececea;--muted:#9a9a94;--card:#1f1f1e;--line:#2e2e2c;--you:#2a2840;--add:#5cc27e;--del:#ff8a80}}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--fg);font:15px/1.55 system-ui,-apple-system,"Segoe UI",sans-serif}
main{max-width:820px;margin:0 auto;padding:40px 20px 64px}h1{font-size:22px;margin:0 0 4px}.facts,footer{color:var(--muted);font-size:13px}
.msg{margin:18px 0;padding:12px 14px;border-radius:12px;background:var(--card);border:1px solid var(--line)}.msg.you{background:var(--you);margin-left:15%}
.msg header{font-size:12px;font-weight:600;color:var(--muted);margin-bottom:4px}.msg p{margin:0 0 8px}.msg p:last-child{margin:0}
pre{margin:8px 0;padding:10px 12px;border-radius:8px;background:var(--bg);border:1px solid var(--line);overflow:auto;font:12.5px/1.5 ui-monospace,Consolas,monospace;white-space:pre-wrap;word-break:break-word}
code{font:12.5px ui-monospace,Consolas,monospace;padding:1px 4px;border-radius:4px;background:var(--bg);border:1px solid var(--line)}
.step{margin:6px 0;padding:6px 10px;border-radius:8px;border:1px solid var(--line);font-size:13px;display:flex;align-items:center;gap:8px}
.dot{width:7px;height:7px;border-radius:50%;background:var(--muted);flex:none}.completed .dot{background:var(--add)}.failed .dot,.rejected .dot{background:var(--del)}
.state{margin-left:auto;color:var(--muted);font-size:12px}footer{margin-top:32px}`

/** Paragraphs, fenced code blocks, `inline code` and **bold**; everything is escaped first, so only these tags are ever added. */
function prose(value: string): string {
  return value.split(/(```[^\n]*\n[\s\S]*?```)/g).map((chunk) => {
    const fence = /^```[^\n]*\n([\s\S]*?)```$/.exec(chunk)
    if (fence) return `<pre>${esc(fence[1].replace(/\n$/, ''))}</pre>`
    return chunk.split(/\n{2,}/).map((para) => para.trim()).filter(Boolean).map((para) => `<p>${inline(esc(para)).replace(/\n/g, '<br>')}</p>`).join('')
  }).join('')
}

function inline(escaped: string): string {
  return escaped.split(/(`[^`\n]+`)/g).map((part) => part.length > 2 && part.startsWith('`') && part.endsWith('`') ? `<code>${part.slice(1, -1)}</code>` : part.replace(/\*\*([^*\n]+)\*\*/g, '<strong>$1</strong>')).join('')
}

function messageText(value: Record<string, unknown> | undefined) {
  const content = value?.text ?? value?.content ?? value?.delta
  return typeof content === 'string' ? content.trim() : ''
}
function line(value: unknown): string { return typeof value === 'string' || typeof value === 'number' ? String(value).replace(/[\r\n]+/g, ' ').trim() : '' }
function esc(value: string): string { return value.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;').replace(/'/g, '&#39;') }
