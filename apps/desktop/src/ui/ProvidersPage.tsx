// Every coding agent Retinue knows (owner, 11 November 2026): Claude Code, Codex and OpenCode are always on; the others
// are off until they are switched on. The daemon owns the list and the rule (`provider.list`, and `runtimes.disabled` for
// the switch). Since 22 December 2026 they are rows of the one Coding agents list (CodingAgentsPage.tsx).
import { useCallback, useEffect, useState } from 'react'
import { rpc } from '../tauri'
import { ProviderLogo } from './providerBrand'
import { RowCopy } from './SettingsParts'
import { Button, LoadError, Switch } from './parts'
import { INSTALL_PROVIDERS } from './AgentInstall'
import './accounts.css'

export interface ProviderRow {
  provider: string
  displayName: string
  main: boolean
  enabled: boolean
  found: boolean
  version?: string | null
  installHint?: string | null
}

const text = (value: unknown) => typeof value === 'string' && value.trim() ? value.trim() : null

export function parseProviders(reply: unknown): ProviderRow[] {
  const list = (reply as { providers?: unknown } | null)?.providers
  if (!Array.isArray(list)) return []
  return list.flatMap((item): ProviderRow[] => {
    const row = item as Record<string, unknown>
    const provider = text(row.provider)
    if (!provider) return []
    return [{ provider, displayName: text(row.displayName) ?? provider, main: row.main === true, enabled: row.enabled === true, found: row.found === true, version: text(row.version), installHint: text(row.installHint) }]
  })
}

/** What one row says under the name. Never a guess: an agent that was not found says so. */
export function providerLine(row: ProviderRow): string {
  if (!row.found) return row.installHint ? `Not installed. ${row.installHint}` : 'Not installed on this computer'
  const found = row.version ? `Installed · ${row.version}` : 'Installed'
  if (row.main) return found
  return row.enabled ? found : `${found} · Off: not offered to employees`
}

export const installable = (provider: string) => (INSTALL_PROVIDERS as readonly string[]).includes(provider)

/** The daemon's list of every coding agent Retinue knows, and a way to read it again. */
export function useProviderList() {
  const [rows, setRows] = useState<ProviderRow[] | null>(null)
  const [failed, setFailed] = useState(false)
  const load = useCallback(() => {
    void rpc<unknown>('provider.list', {}).then((reply) => { setRows(parseProviders(reply)); setFailed(false) }).catch(() => { setRows((current) => current ?? []); setFailed(true) })
  }, [])
  useEffect(load, [load])
  return { rows, failed, load }
}

/** Coding agents with no installed copy in the list above: not installed yet, or switched off. */
export function OtherAgents({ rows, failed, load, disabled, onChange, onInstall }: {
  rows: readonly ProviderRow[]
  failed: boolean
  load: () => void
  /** The stored `runtimes.disabled` list. An optional provider's own id in it means off. */
  disabled: readonly string[]
  /** Saves the next `runtimes.disabled` list; `false` or a rejection means it did not save. */
  onChange: (next: string[]) => unknown
  onInstall: (row: ProviderRow) => void
}) {
  const toggle = async (row: ProviderRow, on: boolean) => {
    if (await onChange(on ? disabled.filter((id) => id !== row.provider) : [...new Set([...disabled, row.provider])]) === false) return false
    // What the daemon says is true replaces what was shown at once.
    load()
  }
  return <>
    {failed && <LoadError title="The list of coding agents could not be read." onRetry={load} />}
    {rows.map((row) => <div key={row.provider} className="settings-row" data-setting="runtimes.disabled">
      <ProviderLogo provider={row.provider} size={24} />
      <RowCopy label={row.displayName} hint={providerLine(row)} />
      <span className="provider-row-actions">
        {!row.found && installable(row.provider) && <Button size="s" aria-label={`Install ${row.displayName}`} onClick={() => onInstall(row)}>Install…</Button>}
        {row.found && installable(row.provider) && <Button size="s" tone="quiet" aria-label={`Update ${row.displayName}`} onClick={() => onInstall(row)}>Update…</Button>}
        {!row.main && <Switch settingKey="runtimes.disabled" label={`Use ${row.displayName}`} checked={row.enabled} onSave={(on) => toggle(row, on)} />}
      </span>
    </div>)}
  </>
}
