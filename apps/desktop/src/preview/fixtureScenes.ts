// Development-only conversations for the inspector (`?scene=<id>`): one conversation per state the real
// App can show, so each can be reviewed through the app's own renderers. Every value is a visual fixture.
import type { Session } from '../types'

export type Scene = {
  title?: string
  state?: string
  messages?: Array<Record<string, unknown>>
  tools?: Array<Record<string, unknown>>
  files?: Array<Record<string, unknown>>
  permissions?: Array<Record<string, unknown>>
  delegations?: Array<Record<string, unknown>>
  queue?: Array<Record<string, unknown>>
  queuePaused?: boolean
  resumeOutcome?: 'works' | 'error' | 'busy' | 'repaused' | 'waiting' | 'unconfirmed'
  /** false: the coding agent cannot take a message into a running turn. */
  steer?: boolean
  /** Dev servers the conversation's coding agent started, as `preview.servers` answers. */
  servers?: Array<Record<string, unknown>>
  session?: Partial<Session> & Record<string, unknown>
  extraSessions?: Array<Record<string, unknown>>
  /** The employee the scene opens on (default Codex). */
  agent?: string
}

export const SCENE_SESSION_ID = 'session-scene'

const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString()
let serial = 0
const say = (role: string, content: string, extra: Record<string, unknown> = {}) => {
  serial += 1
  return { id: `scene-m${serial}`, sequence: serial, turnId: 'scene-turn', role, content, createdAt: ago(40 - serial), ...extra }
}
const user = (content: string, extra: Record<string, unknown> = {}) => say('user', content, extra)
const bot = (content: string, extra: Record<string, unknown> = {}) => say('assistant', content, extra)
const notice = (content: string, meta: Record<string, unknown>) => say('notice', content, { meta })
const tool = (id: string, kind: string, title: string, state: string, detail: Record<string, unknown> = {}, extra: Record<string, unknown> = {}) => {
  serial += 1
  return { id, kind, title, state, sequence: serial, turnId: 'scene-turn', startedAt: ago(30), detail, ...extra }
}

/** A step's time, in milliseconds after a fixed start ten minutes ago, so durations read the same on every load. */
const STEP_START = Date.now() - 10 * 60_000
const STEP_AT = (ms: number) => new Date(STEP_START + ms).toISOString()
const STEP_DIFF = `--- a/src/lib/runs.ts
+++ b/src/lib/runs.ts
@@ -10,7 +10,9 @@ export async function getRuns(projectId: string) {
-  const rows = await db.runs.findMany({ where: { projectId } })
-  return rows
-}
+  const rows = await db.runs.findMany({ where: { projectId }, take: 21, cursor })
+  const next = rows.length > 20 ? rows.pop()!.id : null
+  return { rows, next }
+}
+export type RunsPage = Awaited<ReturnType<typeof getRuns>>
+export const RUNS_PAGE = 20`

const MARKDOWN = `# Heading one
## Heading two
### Heading three
#### Heading four

A paragraph with **bold**, *italic*, ~~struck~~ and \`inline code\`, a [link](https://example.com), a bare URL https://example.com/some/long/path?with=query and a file path \`src/ui/App.tsx:42\`.

- A bullet
- Another bullet
  - A nested bullet
    - Nested twice
- [x] A finished task
- [ ] An open task

1. First step
2. Second step
   1. A nested step
3. Third step

> A quote that runs long enough to wrap onto a second line, so you can see how the bar and the text sit together on both.
>
> A second paragraph in the quote.

---

| Name | Status | Cost | Notes |
| :--- | :----: | ---: | --- |
| Parser | Passing | 12 | Left, centre and right aligned columns |
| Fixtures | **Failing** | 1,204 | \`inline code\` inside a cell |
| A row with a longer name | Unknown | 0 | A long note that has to wrap inside its table cell to show how the row grows |

\`\`\`ts
// TypeScript
export function total(lines: Line[]): number {
  return lines.reduce((sum, line) => sum + line.minorUnits, 0)
}
\`\`\`

\`\`\`rust
fn main() { println!("Rust, {}", 1 + 1); }
\`\`\`

\`\`\`powershell
Get-ChildItem -Recurse | Where-Object { $_.Length -gt 1MB }
\`\`\`

\`\`\`json
{ "name": "retinue", "version": "0.1.0-beta.46", "private": true, "tiers": ["viewer", "chat", "operator"] }
\`\`\`

\`\`\`diff
- const total = lines.reduce((a, b) => a + b.amount, 0.0)
+ const total = lines.reduce((a, b) => a + b.minorUnits, 0)
\`\`\`

\`\`\`
A code block with no language at all.
\`\`\``

const RICH = `A bar chart, a line chart and a data table, as an employee can send them:

\`\`\`retinue-chart
{ "type": "bar", "title": "Tests by package", "data": [{ "label": "daemon", "value": 949 }, { "label": "storage", "value": 151 }, { "label": "ui", "value": 1682 }, { "label": "adapters", "value": 120 }] }
\`\`\`

\`\`\`retinue-chart
{ "type": "line", "title": "Cold start, in ms", "data": [{ "label": "beta.42", "value": 410 }, { "label": "beta.43", "value": 380 }, { "label": "beta.44", "value": 395 }, { "label": "beta.45", "value": 360 }, { "label": "beta.46", "value": 352 }] }
\`\`\`

\`\`\`retinue-table
{ "title": "Releases", "caption": "The last three betas", "columns": ["Version", "Headline", "Tests"], "rows": [["beta.44", "Machines and handoff", 2901], ["beta.45", "Accounts, secrets, webhooks", 3050], ["beta.46", "Sub-bots", 3141]] }
\`\`\`

CSV and JSON that can be flipped between code and a table:

\`\`\`csv
employee,turns,cost
Rae,12,0.41
Tom,3,0.07
\`\`\``

const VISUAL = `A mock as a visual reply. Scripts inside it never run:

\`\`\`retinue-visual
<div style="padding:16px;border-radius:12px;background:#eef;color:#223"><h3 style="margin:0">Invoice 104</h3><p style="margin:6px 0 0">Paid on 31 October</p><script>document.body.innerHTML="SCRIPT RAN"</script></div>
\`\`\`

And an SVG:

\`\`\`svg
<svg width="160" height="70" xmlns="http://www.w3.org/2000/svg"><rect width="160" height="70" rx="12" fill="#6a8"/><circle cx="35" cy="35" r="18" fill="#fff"/></svg>
\`\`\``

const LONG_WORD = 'a'.repeat(400)
const LONG_PARAGRAPH = Array.from({ length: 14 }, (_, index) => `Sentence ${index + 1} of a long paragraph, which keeps going so you can judge the line length, the spacing and how the bubble grows when an employee writes a lot in one breath.`).join(' ')
const LONG_CODE = Array.from({ length: 120 }, (_, index) => `const line${index + 1} = compute(${index + 1}) // A comment that makes this line noticeably wider than the bubble it sits in, so it has to scroll`).join('\n')
const WIDE_TABLE = `| ${Array.from({ length: 14 }, (_, index) => `Column ${index + 1}`).join(' | ')} |\n| ${Array.from({ length: 14 }, () => '---').join(' | ')} |\n${Array.from({ length: 12 }, (_, row) => `| ${Array.from({ length: 14 }, (_, cell) => `Row ${row + 1} cell ${cell + 1}`).join(' | ')} |`).join('\n')}`

const shell = (extra: Record<string, unknown> = {}) => ({ id: 'perm-scene', title: 'Allow Claude to use Bash?', tool: 'Bash', command: 'npm test -- invoice', detail: 'Run the invoice parser tests', choices: ['allow_once', 'allow_session', 'deny'], ...extra })
const proposal = (kind: string, payload: Record<string, unknown>, title: string) => ({ id: `perm-proposal-${kind}`, kind: 'proposal', title, detail: null, choices: ['approve', 'reject'], proposal: { id: `perm-proposal-${kind}`, kind, payload } })
const question = (questions: Array<Record<string, unknown>>) => ({ id: 'perm-question-scene', kind: 'question', title: 'Codex has a question', choices: ['answer', 'dismiss'], questions })
const lead = () => [user('Can you make the invoice parser tests pass?'), bot('Sure. I found two failing cases. I need one thing from you first.')]

const ledger = (id: string, status: string, topic: string, target: string, extra: Record<string, unknown> = {}) => ({ id, originSessionId: SCENE_SESSION_ID, originTurnId: 'scene-turn', sideSessionId: `scene-side-${id}`, sideTurnId: null, fromAgentId: 'agent-codex', targetAgentId: target, topic, briefPreview: `${topic}: read the code, then report back.`, status, error: null, workspace: { path: 'C:/work/korus', worktree: null }, createdAt: ago(20), startedAt: status === 'queued' ? null : ago(18), finishedAt: ['running', 'queued'].includes(status) ? null : ago(4), updatedAt: ago(2), ...extra })
const side = (id: string, title: string, agentId: string, state: string) => ({ id: `scene-side-${id}`, runtimeId: agentId === 'agent-claude' ? 'runtime-claude' : agentId === 'agent-opencode' || agentId === 'agent-pololo' ? 'runtime-opencode' : 'runtime-codex', agentId, title, projectPath: 'C:/work/korus', state, updatedAt: ago(5), link: { kind: 'side', peerAgentId: 'agent-codex', peerName: 'Codex', originSessionId: SCENE_SESSION_ID, topic: title }, messages: [{ id: `scene-side-${id}-m`, role: 'user', content: `Hi, it's Codex. ${title}: read the code, then report back.`, createdAt: ago(18), meta: { kind: 'blob_message', fromAgentId: 'agent-codex', fromName: 'Codex' } }] })
const sent = (id: string, peer: string, peerName: string, topic: string, direction = 'sent') => notice(`${topic}: read the code, then report back.`, { kind: 'delegation', direction, delegationId: id, originTurnId: 'scene-turn', peerAgentId: peer, peerName, topic, sideSessionId: `scene-side-${id}` })

const longReviewFolder = 'C:/work/korus-retinue/a-conversation-working-in-its-own-copy'
const resumeScene = (resumeOutcome: NonNullable<Scene['resumeOutcome']>): Scene => ({
  title: 'Resume the queue',
  state: resumeOutcome === 'busy' ? 'working' : 'idle',
  messages: [user('Fix the parser.'), bot('I have started reviewing the parser.')],
  queue: [{ id: 'q1', kind: 'user', text: 'Run the parser tests.' }],
  queuePaused: true,
  resumeOutcome,
})

const SCENES: Record<string, () => Scene> = {
  markdown: () => ({ title: 'Everything Markdown can do', messages: [user('Show me everything Markdown can do.'), bot(MARKDOWN)] }),
  rich: () => ({ title: 'Charts and tables', messages: [user('Show the numbers.'), bot(RICH)] }),
  visual: () => ({ title: 'Visual replies', messages: [user('Mock the invoice card.'), bot(VISUAL)] }),
  languages: () => ({ title: 'Other languages', messages: [
    user('هل يمكنك مراجعة هذا الملف وإخباري بما تغير؟'),
    bot('نعم. وجدت **حالتين** فاشلتين في `tests/invoice.test.ts`.\n\n- الأولى في تحليل العملة.\n- الثانية في الإجماليات.\n\nMixed text: راجعت `src/ui/App.tsx` and the 3 tests.'),
    user('日本語と中文のテキストも見せてください。한국어도요. Emoji too: 🤖🎉✅'),
    bot('日本語のテキストです。中文文本在这里。한국어 텍스트입니다. Ελληνικά, Русский текст, עברית.'),
  ] }),
  'user-messages': () => ({ title: 'Your messages', messages: [
    user('Short.'),
    user('A message with a few lines.\n\nIt has a blank line, and\na single line break too.'),
    user(LONG_PARAGRAPH),
    user('Mentioning @Pololo and @Claude, with `inline code` and a path C:\\work\\korus\\src\\App.tsx.'),
    user('Sent from another app through the Retinue connection.', { meta: { origin: { kind: 'mcp', client: 'claude-code' } } }),
    user('Here are two screenshots.', { attachments: [{ name: 'screenshot-1.png' }, { name: 'a-very-long-file-name-that-has-to-be-shortened-somewhere.png' }] }),
    user('Change this part, please.', { meta: { annotations: [{ quote: 'I will switch totals to integer minor units and parse the locale first.', note: 'Keep the old rounding for refunds.' }, { quote: 'Running the suite now.', note: 'Only the invoice suite.' }] } }),
    bot('A reply with reactions under it.', { reactions: [{ emoji: '👍', count: 1 }, { emoji: '🎉', count: 1 }] }),
    bot('The first reply, which the next message answers.', { id: 'scene-replied' }),
    user('Answering a particular message.', { meta: { replyTo: { messageId: 'scene-replied', sourceSessionId: SCENE_SESSION_ID, author: 'Codex', excerpt: 'The first reply, which the next message answers.' } } }),
  ] }),
  overflow: () => ({ title: 'A very long conversation title that has to be shortened wherever it appears in the app, because it will not fit', messages: [
    user('Show me the worst cases for layout.'),
    bot(`One unbroken word: ${LONG_WORD}`),
    bot(LONG_PARAGRAPH),
    bot(`\`\`\`ts\n${LONG_CODE}\n\`\`\``),
    bot(WIDE_TABLE),
    user(`One unbroken word from you: ${LONG_WORD}`),
  ] }),
  thinking: () => ({ title: 'Thinking and plans', messages: [
    user('Plan the port.'),
    say('thinking', 'The user wants a plan. I should read the current picker first, then check which tokens it uses, then write the steps.'),
    say('plan', '1. Vendor the dropdown into `src/ui/effort`.\n2. Replace its colours with theme tokens.\n3. Wire it to the session lock and add keyboard tests.', { meta: { kind: 'plan' } }),
    bot('That is the plan. Say the word and I will start.'),
  ] }),
  notices: () => ({ title: 'Every notice', messages: [
    user('Show every notice.'),
    notice("Limited until 14:00. I'll pick up when the window opens.", { kind: 'usage_limit' }),
    notice('This conversation started a new provider session. It kept a summary.', { kind: 'context_reset' }),
    notice('This conversation started a new provider session, and the earlier context was lost.', { kind: 'context_reset', contextLost: true }),
    notice('Generating an image…', { kind: 'generated_image', mediaId: 'img-pending', status: 'pending' }),
    notice('Generated an image: sunrise.png', { kind: 'generated_image', mediaId: 'img-ready', status: 'ready', name: 'sunrise.png', bytes: 182_400, mediaType: 'image/png', provider: 'codex' }),
    notice("The image couldn't be generated: The image didn't arrive.", { kind: 'generated_image', mediaId: 'img-failed', status: 'failed', detail: "The image didn't arrive." }),
    notice('Pull request opened: Tidy the settings page', { kind: 'pull_request', url: 'https://github.com/example/site/pull/42', number: 42, title: 'Tidy the settings page' }),
    notice('The provider stopped. Trying again in 30 seconds.', { kind: 'auto_retry', status: 'scheduled' }),
    notice('Tried again, and it worked.', { kind: 'auto_retry', status: 'done' }),
    notice('Gave up after 3 tries.', { kind: 'auto_retry', status: 'failed' }),
    user('Please continue where you stopped.', { meta: { kind: 'auto_retry' } }),
    notice('Running the setup script…', { kind: 'setup_script', status: 'running' }),
    notice('The setup script failed: npm ci exited with code 1.', { kind: 'setup_script', status: 'failed', detail: 'npm ci exited with code 1.' }),
    notice("This conversation's separate copy of the project had been emptied, so it was restored from retinue/task.", { kind: 'worktree', direction: 'restored' }),
    notice('Created Scout.', { kind: 'blob_created', agentId: 'agent-pololo', name: 'Scout' }),
    bot('And a normal reply after them all.'),
  ] }),
  activity: () => ({ title: 'Every kind of step', messages: [user('Run everything.'), bot('Done. Here is every kind of step I took.')], tools: [
    tool('s-cmd-ok', 'commandExecution', 'npm test -- invoice', 'completed', { command: 'npm test -- invoice', output: ' PASS  tests/invoice.test.ts\n Tests: 14 passed', exitCode: 0 }),
    { ...tool('s-cmd-cleared', 'commandExecution', 'npm run build', 'completed', { command: 'npm run build', exitCode: 0 }), outputRemoved: true, outputBytes: 184_000 },
    tool('s-cmd-fail', 'commandExecution', 'cargo clippy', 'failed', { command: 'cargo clippy -- -D warnings', output: 'error: unused variable: `total`\n  --> src/parser.rs:12:9', exitCode: 101 }),
    tool('s-cmd-run', 'commandExecution', 'npm run build', 'running', { command: 'npm run build', output: 'vite v8.0.3 building for production...\ntransforming (412) src/ui/App.tsx' }),
    tool('s-cmd-long', 'commandExecution', 'A long command', 'completed', { command: `node scripts/${'long-path/'.repeat(30)}run.mjs --flag`, output: Array.from({ length: 200 }, (_, index) => `output line ${index + 1}`).join('\n'), exitCode: 0 }),
    tool('s-cmd-secret', 'commandExecution', 'Using a token', 'completed', { command: 'curl -H "Authorization: Bearer sk-fake-preview-token-1234567890abcdef" https://example.com', output: 'token=sk-fake-preview-token-1234567890abcdef', exitCode: 0 }),
    tool('s-read', 'read', 'Read', 'completed', { path: 'src/ui/App.tsx', tool: 'Read' }),
    tool('s-grep', 'search', 'Search', 'completed', { query: 'parseInvoice', tool: 'Grep', output: 'src/parser.ts:12\ntests/invoice.test.ts:4' }),
    tool('s-web', 'webSearch', 'Searched: effort picker react', 'completed', { query: 'effort picker react' }),
    tool('s-mcp', 'mcpToolCall', 'github · list_pull_requests', 'completed', { tool: 'github · list_pull_requests', input: '{\n  "state": "open"\n}', result: '3 open pull requests' }),
    tool('s-mcp-fail', 'mcpToolCall', 'github · merge', 'failed', { tool: 'github · merge', error: 'Not allowed: the branch is protected.' }),
    tool('s-skill', 'mcpToolCall', 'retinue · load_skill', 'completed', { tool: 'retinue · load_skill', input: '{\n  "name": "pdf"\n}', result: 'Loaded.' }),
    tool('s-agent', 'Agent', 'Agent', 'completed', { tool: 'Agent', subagent: { type: 'general-purpose', model: 'haiku', description: 'Count the invoice fixtures' }, output: 'Async agent launched successfully. (internal)\nagentId: a1 (internal ID)\nThe agent is working in the background.\nThere are 12 invoice fixtures.' }),
    tool('s-agent-read', 'read', 'Read', 'completed', { path: 'tests/fixtures/invoices.json' }, { parentToolCallId: 's-agent' }),
    tool('s-agent-grep', 'search', 'Search', 'completed', { query: 'invoice', output: '12 matches' }, { parentToolCallId: 's-agent' }),
  ], files: [
    { id: 's-file-1', turnId: 'scene-turn', sequence: 90, path: 'src/parser.ts', createdAt: ago(5), detail: { path: 'src/parser.ts', change: 'modify', diff: '-  return total * 1.0\n+  return total' } },
    { id: 's-file-2', turnId: 'scene-turn', sequence: 91, path: 'docs/effort-picker.md', createdAt: ago(5), detail: { path: 'docs/effort-picker.md', change: 'add', diff: '+# Effort picker options\n+- PostHog ReasoningLevelDropdown (MIT)' } },
    { id: 's-file-3', turnId: 'scene-turn', sequence: 92, path: 'src/old.ts', createdAt: ago(5), detail: { path: 'src/old.ts', change: 'delete', diff: '-export const old = true' } },
  ] }),
  // Owner, 14 December 2026: status notes and a recovered error fold into one divider; the reply stays in view.
  'notice-run': () => ({ title: 'A noisy turn, folded', state: 'completed', messages: [
    user('Update the changelog for the release.'),
    notice('The provider is overloaded. Retrying in 10 seconds.', { kind: 'auto_retry', status: 'scheduled' }),
    user('Continue.', { meta: { kind: 'auto_retry' } }),
    say('error', 'The connection to the coding agent dropped.\nconnection reset', { kind: 'error' }),
    notice('Reconnected to the coding agent and resumed the conversation.', { kind: 'resume' }),
    bot('Updated CHANGELOG.md with the 14 fixes and 6 features, grouped by area.'),
  ] }),
  'notice-run-open-error': () => ({ title: 'A noisy turn that still needs you', state: 'error', messages: [
    user('Update the changelog for the release.'),
    notice('The provider is overloaded. Retrying in 10 seconds.', { kind: 'auto_retry', status: 'scheduled' }),
    user('Continue.', { meta: { kind: 'auto_retry' } }),
    notice('Reconnected to the coding agent and resumed the conversation.', { kind: 'resume' }),
    say('error', 'The turn could not be completed.\noperation timed out', { kind: 'error' }),
  ] }),
  'turn-failed-before-reply': () => ({ title: 'Failed before replying', state: 'error', messages: [user('Run the tests.'), say('error', 'The turn could not be completed.\noperation timed out', { kind: 'error' })] }),
  'turn-failed': () => ({ title: 'Failed after replying', state: 'error', messages: [user('Run the tests.'), bot('Starting now.')], session: { turns: [{ id: 'scene-turn', state: 'error', failureClass: 'process_exited', failureMessage: 'The coding agent stopped unexpectedly.', completedAt: ago(5) }] } }),
  // 14 December 2026: the failure card with what Retinue did (a retry declined, the message received) and the step.
  'turn-failed-long': () => ({ title: 'Failed, with a long reason', state: 'error', messages: [user('Run the tests.'), bot('Starting now.')], session: { turns: [{ id: 'scene-turn', state: 'error', failureClass: 'config_unsupported', problem: { code: 'config_unsupported', line: 'Codex does not accept the setting model_reasoning_summary in this version, so the turn could not start. Update Codex, or remove the setting and send the message again.', actions: ['update_agent', 'open_settings'], retryable: false, healing: null }, completedAt: ago(5) }] } }),
  'turn-failed-recovery': () => ({ title: 'Failed, with what Retinue did', state: 'error', messages: [user('Run the tests.'), bot('Starting now.')], session: { turns: [{ id: 'scene-turn', state: 'error', failureClass: 'provider_error', failureMessage: 'The coding agent stopped unexpectedly.', step: 'thread/resume', delivery: 'acknowledged', attempt: 3, retryDecision: { decision: 'decline', reason: 'max_attempts' }, completedAt: ago(5) }] } }),
  'turn-stalled': () => ({ title: 'Stopped after going silent', state: 'error', messages: [user('Run the tests.'), bot('Starting now.')], session: { turns: [{ id: 'scene-turn', state: 'error', failureClass: 'timeout', failureMessage: 'The provider stopped making progress before the turn completed.', completedAt: ago(5) }] } }),
  'turn-cancelled': () => ({ title: 'Cancelled before replying', state: 'idle', messages: [user('Run the tests.')], session: { turns: [{ id: 'scene-turn', state: 'cancelled', failureClass: 'cancelled', completedAt: ago(5) }] } }),
  working: () => ({ title: 'A turn in progress', state: 'working', messages: [user('Fix the parser.'), bot('Looking at the parser now, and I have started to write a repl')], tools: [tool('w1', 'commandExecution', 'npm test', 'running', { command: 'npm test', output: 'running 14 tests' })] }),
  cancelling: () => ({ title: 'Stopping', state: 'cancelling', messages: [user('Fix the parser.'), bot('Looking at the parser now.')] }),
  limited: () => ({ title: 'At the usage limit', state: 'limited', messages: [user('Keep going.'), notice("Limited until 14:00. I'll pick up when the window opens.", { kind: 'usage_limit' })], session: { provider: 'claude', limitedUntil: new Date(Date.now() + 2 * 3_600_000).toISOString() } }),
  'empty-conversation': () => ({ title: 'New chat', state: 'idle', messages: [] }),
  context: () => ({ title: 'Nearly full context', state: 'idle', messages: [user('How much room is left?'), bot('Not much.')], session: { contextUsed: 372_000, contextSize: 400_000, modelLock: { model: 'gpt-6.1-sol', thinking: 'high' } } }),

  'approval-shell': () => ({ title: 'Approve a command', state: 'waiting_permission', messages: lead(), permissions: [shell()] }),
  'approval-always': () => ({ title: 'Approve, with Always', state: 'waiting_permission', messages: lead(), permissions: [shell({ rememberable: true, rememberLabel: 'Run `npm test`', projectName: 'Board' })] }),
  'approval-long': () => ({ title: 'Approve a long command', state: 'waiting_permission', messages: lead(), permissions: [shell({ command: `powershell -NoProfile -Command "${Array.from({ length: 30 }, (_, index) => `Get-ChildItem C:\\work\\folder-${index} -Recurse`).join('; ')}"`, detail: 'A long description of what this command is about to do, which needs to wrap onto more than one line inside the card.' })] }),
  'approval-file': () => ({ title: 'Approve a file edit', state: 'waiting_permission', messages: lead(), permissions: [{ id: 'perm-file', title: 'Allow Claude to use Edit?', tool: 'Edit', command: null, detail: 'src/parser.ts · 1 line replaced by 1 line', choices: ['allow_once', 'allow_session', 'deny'], category: 'file_edit' }] }),
  'approval-access': () => ({ title: 'Approve more access', state: 'waiting_permission', messages: lead(), permissions: [{ id: 'perm-access', title: 'Give Codex more access?', tool: 'More access', command: null, detail: 'Use the network · Write C:/work/korus/dist · To fetch the exchange rates and save them', choices: ['allow_once', 'deny'] }] }),
  'approval-hidden': () => ({ title: 'Approve a command with a credential', state: 'waiting_permission', messages: lead(), permissions: [shell({ command: 'API_KEY=[hidden] npm run release -- --user "$RELEASE_USER"', detail: 'Publish the package · Runs outside the sandbox' })] }),
  'approval-expiring': () => ({ title: 'Approve before it expires', state: 'waiting_permission', messages: lead(), permissions: [shell({ expiresAt: new Date(Date.now() + 3 * 60_000).toISOString() })] }),
  'approval-many': () => ({ title: 'Several approvals waiting', state: 'waiting_permission', messages: lead(), permissions: [shell({ id: 'perm-a' }), shell({ id: 'perm-b', command: 'git push origin main', title: 'Push to GitHub' }), shell({ id: 'perm-c', command: 'rm -rf build', title: 'Delete a folder' })] }),
  'question-single': () => ({ title: 'One question', state: 'waiting_permission', messages: lead(), permissions: [question([{ id: 'q1', header: 'Direction', question: 'Which direction should the effort picker follow?', options: [{ label: 'PostHog fork', description: 'Closest behaviour, MIT licensed' }, { label: '21st.dev model select', description: 'One popover for effort, context and fast' }, { label: 'Build our own' }], multiSelect: false, allowOther: true }])] }),
  'question-multi': () => ({ title: 'Pick several', state: 'waiting_permission', messages: lead(), permissions: [question([{ id: 'q1', header: 'Platforms', question: 'Which platforms must this support?', options: [{ label: 'Windows' }, { label: 'macOS' }, { label: 'Linux' }, { label: 'Phone', description: 'Only the remote view' }], multiSelect: true, allowOther: false }])] }),
  // What fills the window, by the coding agent's own names.
  'context-parts': () => ({ title: 'What fills the window', state: 'idle', messages: [user('How much room is left?'), bot('A little over half.')], session: { contextUsed: 91_400, contextSize: 200_000, contextCategories: [
    { name: 'System prompt', kind: 'used', tokens: 3_200 }, { name: 'System tools', kind: 'used', tokens: 14_800 }, { name: 'MCP tools', kind: 'used', tokens: 9_600 }, { name: 'Memory files', kind: 'used', tokens: 2_100 }, { name: 'Skills', kind: 'used', tokens: 1_700 }, { name: 'Messages', kind: 'used', tokens: 60_000 },
    { name: 'Free space', kind: 'free', tokens: 75_600 }, { name: 'Autocompact buffer', kind: 'buffer', tokens: 33_000 },
  ] } }),
  // A message put into a running turn that ended before it was read.
  'steer-unread': () => ({ title: 'A message that was not read', state: 'cancelled', messages: [user('Fix the parser.'), bot('I started with the lexer.'), { ...user('Use pnpm, not npm.'), meta: { kind: 'steer', unread: true } }] }),
  // A task copy that starts without changes that were not saved to the project.
  'worktree-left-out': () => ({ title: 'Started in its own copy', messages: [notice('This copy starts from the last commit, so 3 uncommitted changes in the project are not in it.', { kind: 'worktree', direction: 'leftOut', leftOut: 3 }), user('Upgrade the date library.'), bot('Done. The tests pass.')] }),
  'question-several': () => ({ title: 'Several questions', state: 'waiting_permission', messages: lead(), permissions: [question([
    { id: 'q1', header: 'Scope', question: 'How far should this go?', options: [{ label: 'Only the parser' }, { label: 'The whole module' }], multiSelect: false, allowOther: false },
    { id: 'q2', header: 'Tests', question: 'Should I add tests?', options: [{ label: 'Yes' }, { label: 'No' }], multiSelect: false, allowOther: true },
    { id: 'q3', header: 'Notes', question: 'Anything else I should know? This question is long on purpose, to show how a question wraps when it has much more to say than usual.', options: [], multiSelect: false, allowOther: true },
  ])] }),
  'proposal-bot': () => ({ title: 'Proposal: an employee', state: 'waiting_permission', messages: lead(), permissions: [proposal('bot', { name: 'Scout', role: 'Research', description: 'Finds references and open-source options.', instructions: 'Search first. Answer concisely, with sources.', provider: 'opencode', model: 'opencode-go/preview', thinking: 'high', approvalMode: 'ask', project: 'project-board', tags: ['research', 'ui'], look: { shape: 'cloud', seed: 'scout' } }, 'Create the employee "Scout"')] }),
  'proposal-project': () => ({ title: 'Proposal: a project', state: 'waiting_permission', messages: lead(), permissions: [proposal('project', { name: 'Marketing site', description: 'The public site and its copy.', folder: { mode: 'new', path: '' }, tags: ['web'] }, 'Create the project "Marketing site"')] }),
  'proposal-task': () => ({ title: 'Proposal: a task', state: 'waiting_permission', messages: lead(), permissions: [proposal('task', { bot: 'agent-pololo', botName: 'Pololo', project: 'project-board', projectName: 'Board', topic: 'Effort picker research', brief: 'Find an open-source effort picker like the 21st.dev one, and report the best three.', doneGoal: 'Three ranked options, each with a licence.', reportBack: 'A short list with links.' }, 'Assign "Effort picker research"')] }),
  'proposal-task-group': () => ({ title: 'Proposal: a task batch', state: 'waiting_permission', messages: lead(), permissions: [
    { id: 'perm-proposal-task-1', kind: 'proposal', title: 'Assign "Import the parser"', detail: null, choices: ['approve', 'reject'], proposal: { id: 'perm-proposal-task-1', kind: 'task', payload: { bot: 'agent-pololo', botName: 'Pololo', project: 'project-board', projectName: 'Board', topic: 'Import the parser', brief: 'Import the invoice parser and its tests.', doneGoal: 'The parser imports cleanly.', reportBack: 'Results and open questions.', groupId: 'waveora-fixes' } } },
    { id: 'perm-proposal-task-2', kind: 'proposal', title: 'Assign "Test the parser"', detail: null, choices: ['approve', 'reject'], proposal: { id: 'perm-proposal-task-2', kind: 'task', payload: { bot: 'agent-pololo', botName: 'Pololo', project: 'project-board', projectName: 'Board', topic: 'Test the parser', brief: 'Add the missing parser tests.', doneGoal: 'The tests pass.', reportBack: 'Results and open questions.', groupId: 'waveora-fixes' } } },
  ] }),
  // 14 December 2026: a turn that ended with no reply and no tool call gets one automatic follow-up, shown as a chip.
  'empty-turn': () => ({ title: 'An empty turn, continued once', state: 'completed', messages: [
    user('Rename the settings keys to the new scheme.'),
    notice('The agent finished without a reply. Asking it to continue once.', { kind: 'empty_turn', status: 'continuing' }),
    user('Your last turn ended without a reply: no answer and no tool call. Continue the work now and report what you did, or say plainly what is blocking you. Do not re-plan.', { meta: { kind: 'empty_turn_continuation' } }),
    bot('Renamed the 14 keys in settings.ts and updated the three readers. Tests pass.'),
  ] }),
  'empty-turn-unanswered': () => ({ title: 'An empty turn, still unanswered', state: 'completed', messages: [
    user('Rename the settings keys to the new scheme.'),
    notice('The agent finished without a reply. Asking it to continue once.', { kind: 'empty_turn', status: 'continuing' }),
    user('Your last turn ended without a reply: no answer and no tool call. Continue the work now and report what you did, or say plainly what is blocking you. Do not re-plan.', { meta: { kind: 'empty_turn_continuation' } }),
    notice('The agent finished without a reply again. Send a message to try another approach.', { kind: 'empty_turn', status: 'unanswered' }),
  ] }),
  // 14 December 2026: a hire card says what the employee runs on and its first task (Paperclip's hire payload).
  'proposal-hire': () => ({ title: 'Proposal: hire', state: 'waiting_permission', messages: lead(), permissions: [
    { id: 'perm-proposal-hire-1', kind: 'proposal', title: 'Hire Wolfie into Board', detail: null, choices: ['approve', 'reject'], proposal: { id: 'perm-proposal-hire-1', kind: 'hire', payload: { projectId: 'project-board', projectName: 'Board', presetId: 'wolfie', nickname: 'Wolfie', role: 'Frontend engineer', portrait: '', reason: 'The settings pages need building.', firstTask: 'Build the notification settings page', groupId: 'hire-group' } } },
    { id: 'perm-proposal-hire-2', kind: 'proposal', title: 'Hire Pololo into Board', detail: null, choices: ['approve', 'reject'], proposal: { id: 'perm-proposal-hire-2', kind: 'hire', payload: { projectId: 'project-board', projectName: 'Board', agentId: 'agent-pololo', nickname: 'Pololo', role: 'UI/UX designer', portrait: '', reason: 'Finds the component references first.', groupId: 'hire-group' } } },
  ] }),
  // 15 December 2026: the CEO's group cards. A new group with no project asks for one before Approve; the others say
  // which group and which employee.
  'proposal-group': () => ({ title: 'Proposal: groups', state: 'waiting_permission', messages: lead(), permissions: [
    proposal('group', { action: 'create', name: 'Launch crew', memberIds: ['agent-pololo', 'agent-invoice'], leadId: 'agent-pololo', preset: null }, 'Create the group "Launch crew"'),
    proposal('group', { action: 'add_member', groupId: 'group-1', groupName: 'Design', agentId: 'agent-invoice', agentName: 'Invoice parser' }, 'Add Invoice parser to the group "Design"'),
    proposal('group', { action: 'remove_member', groupId: 'group-1', groupName: 'Design', agentId: 'agent-old', agentName: 'Old', mode: 'finish' }, 'Remove Old from the group "Design"'),
    proposal('group', { action: 'archive', groupId: 'group-2', groupName: 'Release' }, 'Archive the group "Release"'),
  ].map((card, index) => ({ ...card, id: `${card.id}-${index + 1}`, proposal: { ...card.proposal, id: `${card.id}-${index + 1}` } })) }),
  // 16 December 2026: a member's conversation shows what a group asked, not the composed prompt.
  'group-turn': () => ({ title: 'Design · a group turn', state: 'idle', messages: [
    { id: 'group-turn-asked', role: 'user', content: 'Group "Design". These are the recent messages you have not seen:', createdAt: new Date().toISOString(), meta: { kind: 'group_turn', groupId: 'group-1', groupName: 'Design', triggerMessageId: 'gm-1', authorName: 'Owner', triggerText: 'Can you check the **empty state** before we ship?' } },
    { id: 'group-turn-reply', role: 'assistant', content: 'Checked. The empty state reads well.', createdAt: new Date().toISOString() },
  ] }),
  'proposal-merge': () => ({ title: 'Proposal: merge', state: 'waiting_permission', messages: lead(), permissions: [{ ...proposal('merge', { action: 'merge', worktree: 'C:/work/korus-retinue/task', repo: 'C:/work/korus', branch: 'retinue/effort-picker', baseBranch: 'main', baseCommit: 'abc1234', conversation: SCENE_SESSION_ID, botName: 'Pololo', taskTitle: 'Effort picker research', files: ['apps/web/src/components/add-product-dialog.tsx','apps/web/src/components/admin-review-client.tsx','apps/web/src/app/[locale]/products/page.tsx','apps/web/messages/en.json','apps/web/messages/ar.json','apps/web/e2e/fullstack-tracking.spec.ts','apps/web/openapi.json','apps/web/playwright.config.ts','.specify/memory/constitution.md','apps/web/src/components/price-history-chart.tsx','apps/web/src/components/api-status.tsx','apps/web/src/app/[locale]/admin/stores/page.tsx'], fileStats: [{path: 'apps/web/src/components/add-product-dialog.tsx',added: 412,removed: 0,new: true},{path: 'apps/web/src/components/admin-review-client.tsx',added: 233,removed: 12,new: true},{path: 'apps/web/src/app/[locale]/products/page.tsx',added: 96,removed: 31,new: false},{path: 'apps/web/messages/en.json',added: 58,removed: 4,new: false},{path: 'apps/web/messages/ar.json',added: 58,removed: 4,new: false},{path: 'apps/web/e2e/fullstack-tracking.spec.ts',added: 190,removed: 0,new: true},{path: 'apps/web/openapi.json',added: 2840,removed: 0,new: true},{path: 'apps/web/playwright.config.ts',added: 24,removed: 2,new: false},{path: '.specify/memory/constitution.md',added: 12,removed: 9,new: false},{path: 'apps/web/src/components/price-history-chart.tsx',added: 301,removed: 0,new: true},{path: 'apps/web/src/components/api-status.tsx',added: 44,removed: 0,new: true},{path: 'apps/web/src/app/[locale]/admin/stores/page.tsx',added: 128,removed: 6,new: false}], diffSummary: '12 files changed, +4346 −68, 6 new' }, 'Merge "Effort picker research"'), detail: '12 files changed, +4346 −68, 6 new · branch retinue/effort-picker' }] }),
  // 24 December 2026: on the phone the approval is offered although the CEO's card, which waits for the computer, is older.
  'phone-requests': () => ({ title: 'Two requests', state: 'waiting_permission', messages: lead(), permissions: [proposal('playbook', { reason: 'You asked me to always check licences first.', text: '# How I work' }, 'Update the CEO’s playbook'), shell()] }),
  'proposal-update': () => ({ title: 'Proposal: update an employee', state: 'waiting_permission', messages: lead(), permissions: [proposal('bot', { action: 'update', blob: 'agent-pololo', targetName: 'Pololo', role: 'Lead designer', thinking: 'max', approvalMode: 'auto', instructions: 'Lead the design work, and ask before changing tokens.' }, 'Update Pololo')] }),
  'proposal-playbook': () => ({ title: 'Proposal: the playbook', state: 'waiting_permission', messages: lead(), permissions: [proposal('playbook', { reason: 'You asked me to always check licences first.', text: '# How I work\n\nI am the Manager. I check licences before suggesting a library.\n\n## Proposing a team\n\nOne employee per responsibility.' }, 'Change the playbook')] }),
  'proposal-profile': () => ({ title: 'Proposal: your profile', state: 'waiting_permission', messages: lead(), permissions: [proposal('profile', { category: 'style', key: 'tone', value: 'Direct, plain English. No filler.' }, 'Remember your tone')] }),
  'proposal-permission': () => ({ title: 'Proposal: permission', state: 'waiting_permission', messages: lead(), permissions: [proposal('permission', { conversation: 'Invoice parser tests', mode: 'auto' }, 'Change this employee to Auto')] }),
  'proposal-open': () => ({ title: 'Proposal: open a conversation', state: 'waiting_permission', messages: lead(), permissions: [proposal('task', { action: 'open', title: 'Effort picker research', conversation: 'session-team-side' }, 'Open a conversation')] }),

  // 28 November 2026: the CEO as orchestrator. Four children, one still working, two done with their last words and
  // one failed, each on a lane; the conversation is idle, so the composer says what it waits on. Retinue's own tools
  // wear its mark.
  orchestration: () => ({ title: 'Ship the settings polish', state: 'idle', agent: 'agent-manager', session: { agentId: 'agent-manager', runtimeId: 'runtime-opencode' }, messages: [
    user('Polish the settings dialog: fixed width, the usage chart line, and the onboarding corners. Frontend to Claude, backend to Codex, research to OpenCode.'),
    bot('Splitting it into four parts on your lanes.'),
    sent('o1', 'agent-claude', 'Claude', 'Fixed-width settings dialog'),
    sent('o2', 'agent-codex', 'Codex', 'Model-written titles'),
    sent('o3', 'agent-opencode', 'OpenCode', 'How T3 Code shows subagents'),
    sent('o4', 'agent-claude', 'Claude', 'Onboarding preview corners'),
  ], tools: [
    tool('o-t1', 'mcpToolCall', 'retinue · list_blobs', 'completed', { tool: 'retinue · list_blobs' }),
    tool('o-t2', 'mcpToolCall', 'retinue · message_blob', 'completed', { tool: 'retinue · message_blob', input: { blob: 'Claude', message: 'Make the settings dialog a fixed width.' } }),
    tool('o-t3', 'mcpToolCall', 'retinue · spawn_subbots', 'completed', { tool: 'retinue · spawn_subbots', input: { subbots: [{ name: 'Research' }] } }),
  ], delegations: [
    ledger('o1', 'completed', 'Fixed-width settings dialog', 'agent-claude', { role: 'frontend', provider: 'claude', model: 'claude-opus-5-5', replyPreview: 'Done: the dialog is min(1080px, 100vw - 56px) wide in both looks, and switching pages no longer changes it.' }),
    ledger('o2', 'running', 'Model-written titles', 'agent-codex', { role: 'backend', provider: 'codex', model: 'gpt-6.2-sol' }),
    ledger('o3', 'completed', 'How T3 Code shows subagents', 'agent-opencode', { role: 'research', provider: 'opencode', model: 'deepseek-v4.1-flash', replyPreview: "One record per child with a provider mark, a status dot, the reply's first line and the elapsed time; the header dims when nothing runs." }),
    ledger('o4', 'failed', 'Onboarding preview corners', 'agent-claude', { role: 'frontend', provider: 'claude', model: 'claude-opus-5-5', error: 'The usage limit was reached. Resets at 18:00.' }),
  ], extraSessions: [side('o1', 'Fixed-width settings dialog', 'agent-claude', 'idle'), side('o2', 'Model-written titles', 'agent-codex', 'working'), side('o3', 'How T3 Code shows subagents', 'agent-opencode', 'idle'), side('o4', 'Onboarding preview corners', 'agent-claude', 'idle')] }),
  // 28 November 2026: the thinking line, live (one quiet line above the work) with `?thinking`.
  'thinking-line': () => ({ title: 'Thinking, shown', state: 'working', messages: [
    user('Why does the export button do nothing on Safari?'),
    say('thinking', 'The click handler is attached in a useEffect. Safari blocks downloads that do not come from a user gesture. **Checking the handler.** The export builds a Blob URL after an await, so the gesture is lost by then. I should create the link synchronously and fill it later.'),
  ], tools: [
    tool('th1', 'read', 'Read src/export.ts', 'completed', { path: 'src/export.ts' }),
    tool('th2', 'commandExecution', 'npm test -- export', 'running', { command: 'npm test -- export' }),
  ] }),
  // The same turn once it has finished: the thinking becomes one "Thought for 12 s" line at the right of the reply's footer that opens to the thoughts (13 December 2026; footer 31 December 2026).
  'thinking-line-done': () => ({ title: 'Thinking, settled', state: 'idle', messages: [
    user('Why does the export button do nothing on Safari?'),
    say('thinking', 'The click handler is attached in a useEffect. Safari blocks downloads that do not come from a user gesture.', { createdAt: STEP_AT(0), updatedAt: STEP_AT(5_000) }),
    say('thinking', 'Safari blocks downloads that do not come from a user gesture. The Blob URL is made after an await, so the gesture is lost. I will create the link synchronously.', { createdAt: STEP_AT(6_000), updatedAt: STEP_AT(12_000) }),
    bot('Safari drops the download because the link is created after an `await`. I now create it inside the click and fill it when the file is ready.'),
  ], tools: [
    tool('td1', 'read', 'Read src/export.ts', 'completed', { path: 'src/export.ts' }),
    tool('td2', 'edit', 'Edited src/export.ts', 'completed', { path: 'src/export.ts' }),
  ] }),
  // Step lines (owner, 13 December 2026, after chatcn): a bold verb, the target in mono, an edit's size and the time each step took.
  'step-lines': () => ({ title: 'Step lines', state: 'idle', messages: [
    user('Fix the empty state of the runs list and run the tests.'),
    bot('Done. The runs list shows its empty state again, and the tests pass.'),
  ], tools: [
    tool('sl1', 'read', 'Read src/app/runs/page.tsx', 'completed', { path: 'src/app/runs/page.tsx' }, { startedAt: STEP_AT(0), completedAt: STEP_AT(254) }),
    tool('sl2', 'search', 'Searched getRuns(', 'completed', { pattern: 'getRuns(', path: 'src/lib' }, { startedAt: STEP_AT(400), completedAt: STEP_AT(3_800) }),
    tool('sl3', 'edit', 'Edited src/lib/runs.ts', 'completed', { path: 'src/lib/runs.ts', diff: STEP_DIFF }, { startedAt: STEP_AT(4_000), completedAt: STEP_AT(4_210) }),
    tool('sl4', 'commandExecution', 'npm test -- runs', 'completed', { command: 'npm test -- runs', output: '✓ runs list (9 tests)\n\nTests  9 passed', exitCode: 0 }, { startedAt: STEP_AT(4_500), completedAt: STEP_AT(16_700) }),
    tool('sl5', 'commandExecution', 'npm run lint', 'failed', { command: 'npm run lint', output: 'src/lib/runs.ts:14 unused variable', exitCode: 1 }, { startedAt: STEP_AT(17_000), completedAt: STEP_AT(19_400) }),
  ] }),
  // 14 December 2026: a long turn. Each kind of step shows five rows and scrolls the rest.
  'step-lines-long': () => ({ title: 'A long turn, five rows each', state: 'idle', messages: [
    user('Wire the troubleshoot report through the daemon and run the gates.'),
    bot('Done. Twelve files edited, the gates pass.'),
  ], tools: [
    ...Array.from({ length: 12 }, (_, index) => tool(`sll-e${index}`, 'edit', `Edited crates/retinue-daemon/src/troubleshoot_part_${index + 1}.rs`, 'completed', { path: `crates/retinue-daemon/src/troubleshoot_part_${index + 1}.rs`, diff: STEP_DIFF }, { startedAt: STEP_AT(index * 2_000), completedAt: STEP_AT(index * 2_000 + 900) })),
    ...Array.from({ length: 8 }, (_, index) => tool(`sll-c${index}`, 'commandExecution', `cargo test -p retinue-daemon part_${index + 1}`, index === 6 ? 'failed' : 'completed', { command: `cargo test -p retinue-daemon part_${index + 1}`, output: index === 6 ? 'test part_7 ... FAILED' : 'test result: ok', exitCode: index === 6 ? 101 : 0 }, { startedAt: STEP_AT(30_000 + index * 3_000), completedAt: STEP_AT(31_500 + index * 3_000) })),
    ...Array.from({ length: 3 }, (_, index) => tool(`sll-r${index}`, 'read', `Read docs/ipc-contract.md part ${index + 1}`, 'completed', { path: 'docs/ipc-contract.md' }, { startedAt: STEP_AT(60_000 + index * 500), completedAt: STEP_AT(60_200 + index * 500) })),
  ] }),
  // An approval drawn as its step: the edit's line, its diff in place, Always allow, and Deny / Allow at the end.
  'step-approval': () => ({ title: 'Approval in its step', state: 'waiting_permission', messages: [
    user('Make the runs list load 20 at a time.'),
  ], tools: [
    tool('sa1', 'read', 'Read src/lib/runs.ts', 'completed', { path: 'src/lib/runs.ts' }, { startedAt: STEP_AT(0), completedAt: STEP_AT(180) }),
    tool('sa2', 'edit', 'Edited src/lib/runs.ts', 'pending', { path: 'src/lib/runs.ts', diff: STEP_DIFF }, { startedAt: STEP_AT(400) }),
  ], session: { turns: [{ id: 'scene-turn', state: 'working', createdAt: ago(1) }] }, permissions: [
    { id: 'scene-step-permission', title: 'Edit a file', kind: 'edit', detail: 'Codex wants to change src/lib/runs.ts.', choices: ['allow_once', 'allow_session', 'deny'], rememberable: true, rememberLabel: 'Edit files in this project' },
  ] }),
  // A running turn with a task list: the working line carries both.
  'plan-pinned': () => ({ title: 'A task list while it works', state: 'working', messages: [
    user('Add cursor pagination to the runs list.'),
  ], tools: [
    tool('pp1', 'read', 'Read src/lib/runs.ts', 'completed', { path: 'src/lib/runs.ts' }, { startedAt: STEP_AT(0), completedAt: STEP_AT(200) }),
    tool('pp2', 'edit', 'Edited src/lib/runs.ts', 'running', { path: 'src/lib/runs.ts' }, { startedAt: new Date(Date.now() - 4_000).toISOString() }),
  ], session: { turns: [{ id: 'scene-turn', state: 'working', createdAt: ago(1), plan: { items: [
    { text: 'Read how the runs list loads', status: 'completed' },
    { text: 'Add a cursor to getRuns', status: 'completed' },
    { text: 'Load 20 at a time with Load more', status: 'in_progress' },
    { text: 'Test the empty and last pages', status: 'pending' },
    { text: 'Open a draft pull request', status: 'pending' },
  ] } }] } }),
  // The same list once the turn was stopped with steps left: one still line.
  'plan-settled': () => ({ title: 'A task list after the turn', state: 'idle', messages: [
    user('Add cursor pagination to the runs list.'),
  ], tools: [
    tool('ps1', 'read', 'Read src/lib/runs.ts', 'completed', { path: 'src/lib/runs.ts' }, { startedAt: STEP_AT(0), completedAt: STEP_AT(200) }),
    tool('ps2', 'edit', 'Edited src/lib/runs.ts', 'completed', { path: 'src/lib/runs.ts' }, { startedAt: STEP_AT(200), completedAt: STEP_AT(400) }),
  ], session: { turns: [{ id: 'scene-turn', state: 'completed', createdAt: ago(1), completedAt: ago(0), plan: { items: [
    { text: 'Read how the runs list loads', status: 'completed' },
    { text: 'Add a cursor to getRuns', status: 'completed' },
    { text: 'Load 20 at a time with Load more', status: 'in_progress' },
    { text: 'Test the empty and last pages', status: 'pending' },
    { text: 'Open a draft pull request', status: 'pending' },
  ] } }] } }),
  team: () => ({ title: 'Assignments in every state', state: 'idle', messages: [
    user('Split this up across the team.'),
    bot('Sending it out now.'),
    sent('a', 'agent-pololo', 'Pololo', 'Research the picker'),
    sent('b', 'agent-claude', 'Claude', 'Write the copy'),
    sent('c', 'agent-opencode', 'OpenCode', 'Check the licences'),
    sent('d', 'agent-invoice', 'Invoice helper', 'Update the fixtures'),
    sent('e', 'agent-pololo', 'Pololo', 'Draw the icon'),
    sent('f', 'agent-claude', 'Claude', 'Review the plan'),
    sent('g', 'agent-opencode', 'OpenCode', 'Tidy the docs'),
  ], delegations: [
    ledger('a', 'running', 'Research the picker', 'agent-pololo'),
    ledger('b', 'queued', 'Write the copy', 'agent-claude', { queueReason: 'slots' }),
    ledger('c', 'queued', 'Check the licences', 'agent-opencode', { queueReason: 'busy' }),
    ledger('d', 'completed', 'Update the fixtures', 'agent-invoice', { doneGoal: 'All 14 fixtures pass.', workspace: { path: 'C:/work/korus-retinue/fixtures', worktree: { repo: 'C:/work/korus', branch: 'retinue/fixtures', path: 'C:/work/korus-retinue/fixtures' } } }),
    ledger('e', 'failed', 'Draw the icon', 'agent-pololo', { error: 'The coding agent stopped unexpectedly.' }),
    ledger('f', 'cancelled', 'Review the plan', 'agent-claude'),
    ledger('g', 'interrupted', 'Tidy the docs', 'agent-opencode'),
  ], extraSessions: [side('a', 'Research the picker', 'agent-pololo', 'working'), side('b', 'Write the copy', 'agent-claude', 'idle'), side('c', 'Check the licences', 'agent-opencode', 'idle'), side('d', 'Update the fixtures', 'agent-invoice', 'completed'), side('e', 'Draw the icon', 'agent-pololo', 'failed'), side('f', 'Review the plan', 'agent-claude', 'completed'), side('g', 'Tidy the docs', 'agent-opencode', 'completed')] }),
  chips: () => ({ title: 'Team messages', state: 'idle', messages: [
    user('Ask the team.'),
    notice('Find an effort picker.', { kind: 'delegation', direction: 'sent', peerAgentId: 'agent-pololo', peerName: 'Pololo', topic: 'Effort picker', sideSessionId: 'session-team-side' }),
    notice('Could not reach Pololo: that employee is archived.', { kind: 'delegation', direction: 'failed', peerAgentId: 'agent-pololo', peerName: 'Pololo', topic: 'Effort picker' }),
    user('[Update from Pololo]\nWaiting for your approval.', { meta: { kind: 'blob_update', fromAgentId: 'agent-pololo', fromName: 'Pololo', sideSessionId: 'session-team-side', requestKind: 'approval', title: 'Run npm test' } }),
    user('[Update from Pololo]\nHas a question for you.', { meta: { kind: 'blob_update', fromAgentId: 'agent-pololo', fromName: 'Pololo', sideSessionId: 'session-team-side', requestKind: 'question', title: 'Which direction?' } }),
    user('[Reply from Pololo]\nNothing pixel-exact exists as a package. Closest: a PostHog dropdown, and a model selector on 21st.dev.', { meta: { kind: 'blob_reply', fromAgentId: 'agent-pololo', fromName: 'Pololo', sideSessionId: 'session-team-side' } }),
    notice('Created Scout.', { kind: 'blob_created', agentId: 'agent-pololo', name: 'Scout' }),
    bot('Pololo found it. Fork the PostHog one?'),
  ] }),

  queue: () => ({ title: 'Messages waiting', state: 'working', messages: [user('Fix the parser.'), bot('Working on it.')], queue: [
    { id: 'q1', kind: 'user', text: 'After that, run the whole suite.' },
    { id: 'q2', kind: 'user', text: 'And then write a short summary of what changed, with the file names, and put it in the notes. This one is long so it has to wrap inside the row.' },
    { id: 'q3', kind: 'send_later', text: 'Check the nightly build.', dueAt: new Date(Date.now() + 3 * 3_600_000).toISOString() },
    { id: 'q4', kind: 'retry', text: 'Please continue where you stopped.', dueAt: new Date(Date.now() + 90_000).toISOString() },
    { id: 'q5', kind: 'send_later', text: 'Carry on when the limit resets.', whenLimitResets: true },
    { id: 'q6', kind: 'user', text: 'This one could not be sent.', status: 'failed', error: 'The coding agent stopped unexpectedly.' },
  ] }),
  'queue-no-steer': () => ({ title: 'Messages waiting, no steering', state: 'working', steer: false, messages: [user('Fix the parser.'), bot('Working on it.')], queue: [
    { id: 'q1', kind: 'user', text: 'Use the staging database, not production.' },
    { id: 'q2', kind: 'user', text: 'After that, run the whole suite.' },
  ] }),
  'limited-controls': () => ({ title: 'At the usage limit', state: 'limited', messages: [user('Keep going.'), notice('The usage limit was reached.', { kind: 'usage_limit', resetAt: new Date(Date.now() + 2 * 3_600_000).toISOString(), state: 'waiting' })], session: { provider: 'claude', limitedUntil: new Date(Date.now() + 2 * 3_600_000).toISOString(), limitAutoResume: true } }),
  'limited-guessed': () => ({ title: 'At a usage limit with no reset time', state: 'limited', messages: [user('Keep going.')], session: { provider: 'antigravity', limitedUntil: new Date(Date.now() + 15 * 60_000).toISOString(), limitGuessed: true, limitAutoResume: true } }),
  servers: () => ({ title: 'Started a dev server', state: 'working', messages: [user('Start the site so I can look at it.'), bot('It is running on port 5173.')], servers: [
    { port: 5173, url: 'http://127.0.0.1:5173/', pid: 4242, process: 'node.exe', answeredHtml: true },
    { port: 8787, url: 'http://127.0.0.1:8787/', pid: 4250, process: 'node.exe', answeredHtml: false },
  ] }),
  // 29 November 2026: a turn that edited the same files more than once. The review card shows one row per file with the
  // edits summed, and the clipped diff keeps Undo off for that file and for the turn.
  'review-turn': () => ({
    title: 'Fix the start-up timeout',
    messages: [user('The coding agent times out at launch. Find out why and fix it.'), bot('Fixed: the catalog probe now waits for the ACP handshake, with a test.', { turnId: 'scene-turn' })],
    files: [
    { id: 'rt-1', turnId: 'scene-turn', sequence: 81, path: 'crates/retinue-daemon/src/catalog.rs', createdAt: ago(19), detail: { path: 'crates/retinue-daemon/src/catalog.rs', change: 'modify', diff: '@@ -1,2 +1,4 @@\n-old line 0\n-old line 1\n+new line 0\n+new line 1\n+new line 2\n+new line 3' } },
    { id: 'rt-2', turnId: 'scene-turn', sequence: 82, path: 'crates/retinue-adapter-acp/src/catalog.rs', createdAt: ago(18), detail: { path: 'crates/retinue-adapter-acp/src/catalog.rs', change: 'modify', diff: '@@ -1,2 +1,5 @@\n-old line 0\n-old line 1\n+new line 0\n+new line 1\n+new line 2\n+new line 3\n+new line 4' } },
    { id: 'rt-3', turnId: 'scene-turn', sequence: 83, path: 'crates/retinue-adapter-acp/tests/acp_exec.rs', createdAt: ago(17), detail: { path: 'crates/retinue-adapter-acp/tests/acp_exec.rs', change: 'modify', diff: '@@ -1,0 +1,13 @@\n+new line 0\n+new line 1\n+new line 2\n+new line 3\n+new line 4\n+new line 5\n+new line 6\n+new line 7\n+new line 8\n+new line 9\n+new line 10\n+new line 11\n+new line 12' } },
    { id: 'rt-4', turnId: 'scene-turn', sequence: 84, path: 'crates/retinue-daemon/src/catalog.rs', createdAt: ago(16), detail: { path: 'crates/retinue-daemon/src/catalog.rs', change: 'modify', diff: '@@ -1,3 +1,6 @@\n-old line 0\n-old line 1\n-old line 2\n+new line 0\n+new line 1\n+new line 2\n+new line 3\n+new line 4\n+new line 5' } },
    { id: 'rt-5', turnId: 'scene-turn', sequence: 85, path: 'crates/retinue-adapter-acp/src/catalog.rs', createdAt: ago(15), detail: { path: 'crates/retinue-adapter-acp/src/catalog.rs', change: 'modify', diff: '@@ -1,3 +1,3 @@\n-old line 0\n-old line 1\n-old line 2\n+new line 0\n+new line 1\n+new line 2' } },
    { id: 'rt-6', turnId: 'scene-turn', sequence: 86, path: 'crates/retinue-adapter-acp/src/lib.rs', createdAt: ago(14), detail: { path: 'crates/retinue-adapter-acp/src/lib.rs', change: 'modify', diff: '@@ -1,3 +1,1 @@\n-old line 0\n-old line 1\n-old line 2\n+new line 0' } },
    { id: 'rt-7', turnId: 'scene-turn', sequence: 87, path: '.claude/skills/retinue-development/references/lessons.md', createdAt: ago(13), detail: { path: '.claude/skills/retinue-development/references/lessons.md', change: 'modify', diff: '@@ -1,1 +1,2 @@\n-old line 0\n+new line 0\n+new line 1' } },
    { id: 'rt-8', turnId: 'scene-turn', sequence: 88, path: 'crates/retinue-daemon/src/catalog.rs', createdAt: ago(12), detail: { path: 'crates/retinue-daemon/src/catalog.rs', change: 'modify', diff: '@@ -1,4 +1,9 @@\n-old line 0\n-old line 1\n-old line 2\n-old line 3\n+new line 0\n+new line 1\n+new line 2\n+new line 3\n+new line 4\n+new line 5\n+new line 6\n+new line 7\n+new line 8', diffClipped: true } },
    ],
  }),
  'review-long-path': () => ({
    title: 'Review a long file path',
    session: { link: { worktree: { path: longReviewFolder } } },
    messages: [user('Update the conversation suggestions.'), bot('I updated the suggestions.', { turnId: 'scene-turn' })],
    files: [{ id: 'long-review-file', turnId: 'scene-turn', path: longReviewFolder + '/apps/desktop/src/ui/conversations/suggestions/sessionSuggestions.ts', detail: { diff: '@@ -1 +1,2 @@\n-old\n+new\n+test' } }],
  }),
  // The performance benchmark's long conversation (docs/research/performance-2026-11.md, section 8):
  // 1,000 messages, every fourth reply a full Markdown document.
  'bench-long': () => ({
    title: 'A 1,000-message conversation',
    messages: Array.from({ length: 1000 }, (_, index) => index % 2 === 0
      ? user(`Question ${index / 2 + 1}: can you check the next part of the change?`, { turnId: `bench-turn-${index >> 1}` })
      : bot(index % 8 === 7 ? MARKDOWN : `Done. Part ${(index + 1) / 2} is checked and the tests pass.`, { turnId: `bench-turn-${index >> 1}` })),
  }),
  'queue-resume-works': () => resumeScene('works'),
  'queue-resume-error': () => resumeScene('error'),
  'queue-resume-busy': () => resumeScene('busy'),
  'queue-resume-repaused': () => resumeScene('repaused'),
  'queue-resume-limited': () => ({
    ...resumeScene('waiting'),
    state: 'limited',
    session: { limitedUntil: new Date(Date.now() + 3_600_000).toISOString() },
    queue: [{ id: 'q1', kind: 'send_later', whenLimitResets: true, text: 'Run the parser tests after the reset.' }],
  }),
  'queue-resume-snoozed': () => ({
    ...resumeScene('waiting'),
    state: 'limited',
    session: { limitSnoozed: true },
    queue: [{ id: 'q1', kind: 'send_later', whenLimitResets: true, text: 'Run the parser tests after the reset.' }],
  }),
  'queue-resume-scheduled': () => ({
    ...resumeScene('waiting'),
    queue: [{ id: 'q1', kind: 'send_later', dueAt: new Date(Date.now() + 3_600_000).toISOString(), text: 'Run the parser tests in an hour.' }],
  }),
  'queue-resume-failed': () => ({
    ...resumeScene('waiting'),
    queue: [{ id: 'q1', kind: 'user', status: 'failed', error: 'The coding agent could not start the turn.', text: 'Run the parser tests.' }],
  }),
  'queue-resume-waiting': () => resumeScene('waiting'),
  'queue-resume-unconfirmed': () => resumeScene('unconfirmed'),
  'queue-paused': () => ({ title: 'Queue paused', state: 'idle', messages: [user('Fix the parser.'), bot('Done.')], queue: [{ id: 'q1', kind: 'user', text: 'After that, run the whole suite.' }, { id: 'q2', kind: 'user', text: 'Addition to this lane from the owner (same rules, same report; add it to what you are doing, do not restart). ## Task D: the screen inside the app. The owner wants to open the live screen inside the window, watch, and take control when needed. ' + 'averyveryverylongunbrokenwordthatcannotwrap'.repeat(8) }], queuePaused: true }),
}

export const sceneIds = () => Object.keys(SCENES)
export function sceneFor(id: string | null): Scene | null {
  const make = id ? SCENES[id] : undefined
  return make ? make() : null
}
