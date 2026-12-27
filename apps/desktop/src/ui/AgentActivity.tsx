// Settings > Connections > Agent activity (C-10): the calls outside agents made, newest first, from `external.activity`.
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react'
import { Bot } from 'lucide-react'
import { listenForDaemonEvents, rpc } from '../tauri'
import { agentName, callLine, normalizeAgentCalls, onlyReads, type AgentCall } from './agentCalls'
import { usedAgo } from './agoText'
import { EmptyState } from './EmptyState'
import { Button, LoadError, Switch } from './parts'
import { Select } from './Select'
import { SettingsGroup } from './SettingsParts'
import { LoadingBlock } from './Skeleton'

const FIRST = 8
/** `refresh` changes when the daemon says the connection was used; `children` are the page's own rows below the list. */
export function AgentActivity({ refresh, children }: { refresh: string | null; children?: ReactNode }) {
  const [calls, setCalls] = useState<AgentCall[] | null>(null)
  const [failed, setFailed] = useState(false)
  const [client, setClient] = useState('')
  const [changesOnly, setChangesOnly] = useState(false)
  const [all, setAll] = useState(false)
  const load = useCallback(() => rpc<unknown>('external.activity', { limit: 100 }).then((raw) => { setCalls(normalizeAgentCalls(raw)); setFailed(false) }).catch(() => setFailed(true)), [])
  useEffect(() => { void load() }, [load, refresh])
  useEffect(() => {
    let live = true, off: (() => void) | null = null
    void Promise.resolve(listenForDaemonEvents((event) => { if (event.type === 'external.activity.added') void load() })).then((stop) => { if (live) off = stop; else stop?.() }).catch(() => undefined)
    return () => { live = false; off?.() }
  }, [load])
  const clients = useMemo(() => [...new Set((calls ?? []).map((call) => call.client))], [calls])
  const shown = (calls ?? []).filter((call) => (!client || call.client === client) && (!changesOnly || (call.outcome === 'ok' && !onlyReads(call.action))))
  return <SettingsGroup title="Agent activity">
    <div data-setting="external.activity">
      {failed && <LoadError title="The activity did not load" detail="Nothing was changed. Retinue could not read the list just now." onRetry={() => void load()} />}
      {!calls && !failed && <LoadingBlock label="Loading activity…" lines={3} />}
      {calls && calls.length > 0 && <div className="agent-activity-filters">
        {clients.length > 1 && <Select variant="muted" ariaLabel="Whose activity" value={client} options={[{ value: '', label: 'Every agent' }, ...clients.map((name) => ({ value: name, label: agentName(name) }))]} onChange={setClient} />}
        <span className="agent-activity-only"><span id="agent-activity-only">Only what changed something</span><Switch small labelledBy="agent-activity-only" checked={changesOnly} onSave={setChangesOnly} /></span>
      </div>}
      {calls && !shown.length && !failed && <EmptyState icon={Bot}>{calls.length ? 'Nothing here with these filters.' : 'No agent has used Retinue yet.'}</EmptyState>}
      {shown.length > 0 && <ul className="agent-activity">{(all ? shown : shown.slice(0, FIRST)).map((call) => <li key={call.id} data-outcome={call.outcome}><span title={call.action}>{callLine(call, agentName(call.client))}</span><time dateTime={call.at}>{usedAgo(call.at)}</time></li>)}</ul>}
      {!all && shown.length > FIRST && <div className="settings-add-row"><Button tone="quiet" size="s" onClick={() => setAll(true)}>Show all {shown.length}</Button></div>}
    </div>
    {children}
  </SettingsGroup>
}
