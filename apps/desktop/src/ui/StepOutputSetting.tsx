// Settings › Chat › Storage: clear what commands and tools printed in old conversations. The daemon does the work in the
// background, after a safety copy of the database; this row says what it would free before the owner chooses.
import { useEffect, useState } from 'react'
import { rpc } from '../tauri'
import { megabytes } from './AgentInstall'
import { RowSelect, SettingsRow } from './SettingsParts'

export const STEP_OUTPUT_SETTING = 'storage.toolOutputDays'
type Preview = { conversations: number; rows: number; bytes: number; backupBytes?: number | null }

export const stepOutputDays = (value: unknown): number => value === 7 || value === 30 || value === 90 ? value : 0

/** What clearing frees, or null while it is not known. */
export function stepOutputLine(days: number, preview: Preview | null): string | null {
  if (!preview) return null
  const age = `${days || 30} days`
  if (!preview.rows) return `Nothing older than ${age} to clear.`
  const where = `${preview.conversations} conversation${preview.conversations === 1 ? '' : 's'} idle for ${age}`
  const copy = preview.backupBytes ? ` One safety copy stays (${megabytes(preview.backupBytes)}).` : ''
  return days ? `${megabytes(preview.bytes)} in ${where} is next to go.${copy}` : `Would free about ${megabytes(preview.bytes)} in ${where}.${copy}`
}

export function StepOutputSetting({ days, onSave }: { days: number; onSave: (days: number) => unknown }) {
  const [preview, setPreview] = useState<Preview | null>(null)
  useEffect(() => {
    let live = true
    setPreview(null)
    void rpc<Preview>('storage.toolOutput.preview', { days: days || 30 }).then((reply) => { if (live && typeof reply?.rows === 'number') setPreview(reply) }).catch(() => undefined)
    return () => { live = false }
  }, [days])
  return <SettingsRow settingKey={STEP_OUTPUT_SETTING} hint="Clears what commands and tools printed in idle conversations, and keeps the messages, errors and changed files." detail={stepOutputLine(days, preview) ?? undefined}>
    <RowSelect ariaLabel="Clear old step output" value={String(days)} onSave={(value) => onSave(Number(value))} options={[{ value: '0', label: 'Never' }, { value: '7', label: 'After 7 days' }, { value: '30', label: 'After 30 days' }, { value: '90', label: 'After 90 days' }]} />
  </SettingsRow>
}
