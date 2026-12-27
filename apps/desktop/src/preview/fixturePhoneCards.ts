// Preview only: the cards a paired phone can meet, one at a time, with `?phone-card=<name>` (26 December 2026). The
// fields are what the daemon sends (`approval_card.rs` and `proposals.rs`); nothing here decides anything.
import type { PermissionRequest } from '../types'

const proposal = (kind: string, title: string, payload: Record<string, unknown>, detail: string | null = null): Partial<PermissionRequest> => ({ kind: 'proposal', title, detail, choices: ['approve', 'reject'], proposal: { id: `phone-card-${kind}`, kind, payload } }) as Partial<PermissionRequest>

export const PHONE_CARDS: Record<string, Partial<PermissionRequest>> = {
  edit: {
    kind: 'file', title: 'Edit', tool: 'Edit', choices: ['allow_once', 'deny'], detail: 'src/invoice/export.ts · 6 lines replaced by 9 lines',
    change: '@@ src/invoice/export.ts\n export function toCsv(rows: Row[]) {\n-  const lines = rows.map((row) => row.join(\',\'))\n-  return lines.join(\'\\n\')\n-}\n+  const lines = rows.map((row) => row.map(quoted).join(\',\'))\n+  return [HEADER, ...lines].join(\'\\r\\n\')\n+}\n+\n+/** A value with a comma, a quote or a new line is quoted. */\n+function quoted(value: string) {\n+  return /[",\\n]/.test(value) ? `"${value.replaceAll(\'"\', \'""\')}"` : value\n+}',
  },
  playbook: proposal('playbook', 'Update the CEO\'s playbook', { reason: 'You asked for a short report every Friday.', text: 'Keep the team small.\n\nOn Fridays, send one report: what was finished, what is stuck, and what you need to decide. Keep it under ten lines.\n\nAsk before any work that takes more than a day.' }),
  employee: proposal('bot', 'Create the bot "Scout"', { name: 'Scout', role: 'Research', description: 'Reads the web and writes short notes with sources.', provider: 'claude', model: 'sonnet', approvalMode: 'auto', tags: ['research'], instructions: 'Answer with the source first.\nNever guess a number: say that you could not find it.' }, 'Research · claude'),
  change: proposal('bot', 'Update bot settings', { action: 'update', blob: 'agent-codex', targetName: 'Codex', role: 'Reviewer', instructions: 'Review every change before it is merged. Say what you did not check.', approvalMode: 'ask' }),
  folder: proposal('project', 'Create the project "Shop"', { name: 'Shop', description: 'The new web shop.', folder: { mode: 'new', path: '' }, tags: ['web'] }),
  delete: proposal('agent_call', 'Delete the conversation "Old invoice notes" for good', { action: 'session.delete', params: { sessionId: 'old' } }),
}
