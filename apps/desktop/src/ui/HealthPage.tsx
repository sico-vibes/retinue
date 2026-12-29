// Settings → Health check: the daemon's `doctor.run` report (coding agents, the
// database, the hook, Remote, the speech model), each with a fix when one exists.
// A fix only ever calls an existing safe daemon method named by the report.
import { useCallback, useEffect, useState, type ReactNode } from 'react'
import { CircleAlert, CircleCheck, CircleHelp, TriangleAlert } from 'lucide-react'
import { rpc } from '../tauri'
import { AbandonedWorktrees } from './AbandonedWorktrees'
import { ReportProblemDialog } from './ReportProblemDialog'
import { SettingsFold, SettingsGroup, SettingsRow } from './SettingsParts'
import { Button, toast } from './parts'

export type HealthCheck = { id: string; area: string; label: string; status: 'ok' | 'warn' | 'fail'; detail: string; fix: { label: string; method: string; params?: Record<string, unknown> } | null }

const AREA_TITLES: Record<string, string> = { runtime: 'Coding agents', database: 'Database', hooks: 'Hook', remote: 'Remote', speech: 'Speech', safety: 'Safety' }

function isCheck(value: unknown): value is HealthCheck {
  const check = value as Partial<HealthCheck> | null
  return !!check && typeof check.id === 'string' && typeof check.label === 'string' && ['ok', 'warn', 'fail'].includes(String(check.status))
}

/** "just now", "4 min ago": when the report on the page was made. */
export function checkedLine(at: number | null, now = Date.now()): string {
  if (at === null) return 'Not checked yet'
  const minutes = Math.floor((now - at) / 60_000)
  return minutes < 1 ? 'Checked just now' : minutes < 60 ? `Checked ${minutes} min ago` : `Checked at ${new Date(at).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })}`
}

export function HealthPage() {
  const [checks, setChecks] = useState<HealthCheck[] | null>(null)
  const [checkedAt, setCheckedAt] = useState<number | null>(null)
  const [failed, setFailed] = useState(false)
  const [checking, setChecking] = useState(true)
  const [problem, setProblem] = useState<string | null>(null)
  const [fixing, setFixing] = useState<string | null>(null)
  const [reporting, setReporting] = useState(false)
  const [, tick] = useState(0)
  const run = useCallback(() => {
    setChecking(true)
    return rpc<{ checks?: unknown[] }>('doctor.run', {})
      .then((result) => { setChecks((result?.checks ?? []).filter(isCheck)); setCheckedAt(Date.now()); setFailed(false) })
      .catch(() => setFailed(true))
      .finally(() => setChecking(false))
  }, [])
  useEffect(() => { void run() }, [run])
  useEffect(() => { const timer = window.setInterval(() => tick((count) => count + 1), 60_000); return () => window.clearInterval(timer) }, [])
  const fix = async (check: HealthCheck) => {
    if (!check.fix) return
    setFixing(check.id); setProblem(null)
    try { await rpc(check.fix.method, check.fix.params ?? {}); toast(`${check.fix.label}: done`) } catch { setProblem(`${check.fix.label} did not work.`) }
    finally { setFixing(null); void run() }
  }
  const wrong = (checks ?? []).filter((check) => check.status !== 'ok').sort((a, b) => Number(b.status === 'fail') - Number(a.status === 'fail'))
  const passed = (checks ?? []).filter((check) => check.status === 'ok')
  const verdict = failed ? 'The health check did not run' : checks === null ? 'Checking…' : checks.length === 0 ? 'No checks were reported' : wrong.length ? `${wrong.length} ${wrong.length === 1 ? 'thing needs' : 'things need'} attention` : 'Everything is running'
  const state = failed || wrong.some((check) => check.status === 'fail') ? 'fail' : wrong.length ? 'warn' : passed.length ? 'ok' : 'unknown'
  return <div className="health-page">
    <SettingsGroup title="Health check" quiet>
      <div className="health-verdict" data-status={state} data-setting="health.check">
        <span className="health-mark" aria-hidden="true">{state === 'ok' ? <CircleCheck size={20} /> : state === 'fail' ? <CircleAlert size={20} /> : state === 'warn' ? <TriangleAlert size={20} /> : <CircleHelp size={20} />}</span>
        <span className="health-copy" role="status"><strong>{verdict}</strong><small>{failed ? "Retinue's background service did not answer. Nothing was changed." : checkedLine(checkedAt)}</small></span>
        <Button busy={checking} disabled={!!fixing} onClick={() => void run()}>Check again</Button>
      </div>
      {problem && <p className="settings-row-problem" role="alert">{problem}</p>}
      {wrong.length > 0 && <ul className="health-list">{wrong.map((check) => <CheckRow key={check.id} check={check}>{check.fix && <Button size="s" busy={fixing === check.id} disabled={!!fixing} onClick={() => void fix(check)}>{check.fix.label}</Button>}</CheckRow>)}</ul>}
      {passed.length > 0 && <SettingsFold label={`${passed.length} ${passed.length === 1 ? 'check' : 'checks'} passed`} hint={[...new Set(passed.map((check) => AREA_TITLES[check.area] ?? check.area))].join(', ')}>
        <ul className="health-list">{passed.map((check) => <CheckRow key={check.id} check={check} />)}</ul>
      </SettingsFold>}
    </SettingsGroup>
    <AbandonedWorktrees />
    <SettingsGroup title="Something still wrong?">
      <SettingsRow settingKey="health.report" hint="Drafts a GitHub issue you read before anything is sent."><Button size="s" onClick={() => setReporting(true)}>Report…</Button></SettingsRow>
    </SettingsGroup>
    {reporting && <ReportProblemDialog onClose={() => setReporting(false)} />}
  </div>
}

function CheckRow({ check, children }: { check: HealthCheck; children?: ReactNode }) {
  return <li data-status={check.status}>
    {check.status === 'ok' ? <CircleCheck size={16} aria-hidden="true" /> : check.status === 'warn' ? <TriangleAlert size={16} aria-hidden="true" /> : <CircleAlert size={16} aria-hidden="true" />}
    <span className="health-copy"><strong>{check.label}</strong>{check.detail && <small>{check.detail}</small>}</span>
    {children}
  </li>
}
