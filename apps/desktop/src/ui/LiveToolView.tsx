// Read-only live view of one tool record inside the terminal dock.
// Retinue cannot attach a shell (pty) to the coding agent's own child process:
// this view shows only the command and output the daemon recorded from the agent.
import { useEffect, useRef } from 'react'
import type { JsonRecord, Session } from '../types'
import { maskSecrets, outputStreaming, useActivityProvider } from './liveOutput'

export type LiveToolTarget = {
  sessionId: string
  toolId: string
  label: string
  agentName: string
}

export type LiveToolSnapshot = {
  command: string
  output: string
  result: string
  error: string
  state: 'running' | 'done' | 'failed' | 'stopped'
  exitCode: number | null
  masked: boolean
}

type ToolRecord = Record<string, unknown> & { detail?: Record<string, unknown> | null }

const text = (value: unknown) => (typeof value === 'string' ? value.trim() : '')
const rawText = (value: unknown) => (typeof value === 'string' ? value : '')

function parseInput(detail: JsonRecord): JsonRecord {
  let input = detail.input ?? detail.arguments
  if (typeof input === 'string') {
    try { input = JSON.parse(input) } catch { return {} }
  }
  return input && typeof input === 'object' && !Array.isArray(input) ? (input as JsonRecord) : {}
}

/** Find a tool record by session and tool id across all sessions. */
export function findLiveTool(sessions: readonly Session[] | undefined, sessionId: string, toolId: string): ToolRecord | null {
  const session = sessions?.find((item) => item.id === sessionId)
  if (!session) return null
  const tools = (session.tools ?? []) as ToolRecord[]
  return tools.find((tool) => text(tool.id) === toolId) ?? null
}

/** Extract the exact command, output, and status from a daemon tool record. */
export function readLiveTool(tool: ToolRecord | null, fallbackLabel: string): LiveToolSnapshot | null {
  if (!tool) return null
  const detail = (tool.detail && typeof tool.detail === 'object' && !Array.isArray(tool.detail) ? tool.detail : {}) as JsonRecord
  const input = parseInput(detail)
  const rawCommand =
    text(detail.command)
    || text(input.command)
    || text(detail.pattern)
    || text(input.pattern)
    || text(detail.query)
    || text(input.query)
    || text(detail.path)
    || text(input.file_path)
    || text(input.filePath)
    || text(input.path)
    || text(detail.url)
    || text(input.url)
    || text(detail.label)
    || text(tool.title)
    || fallbackLabel

  const commandMask = maskSecrets(rawCommand)
  const outputMask = maskSecrets(rawText(detail.output))
  const resultMask = maskSecrets(rawText(detail.result))
  const errorMask = maskSecrets(rawText(detail.error))

  const rawState = String(tool.state ?? tool.status ?? '').toLowerCase()
  const resultStatus = String(detail.resultStatus ?? '').toLowerCase()
  let state: LiveToolSnapshot['state'] = 'done'
  if (['running', 'pending', 'started', 'working', 'in_progress'].includes(rawState)) state = 'running'
  else if (['error', 'failed', 'rejected', 'declined'].includes(rawState) || ['failed', 'declined'].includes(resultStatus)) state = 'failed'
  else if (['cancelled', 'stopped'].includes(rawState)) state = 'stopped'

  return {
    command: commandMask.text,
    output: outputMask.text,
    result: resultMask.text,
    error: errorMask.text,
    state,
    exitCode: typeof detail.exitCode === 'number' && Number.isFinite(detail.exitCode) ? detail.exitCode : null,
    masked: commandMask.masked || outputMask.masked || resultMask.masked || errorMask.masked
  }
}

const STATE_LABEL: Record<LiveToolSnapshot['state'], string> = {
  running: 'Running',
  done: 'Finished',
  failed: 'Failed',
  stopped: 'Stopped'
}

/**
 * Read-only live view of a single agent tool record inside the terminal dock.
 * Honest about what it is: live updates from the agent's tool record, not an interactive shell.
 */
export function LiveToolView({ target, snapshot }: { target: LiveToolTarget; snapshot: LiveToolSnapshot }) {
  const provider = useActivityProvider()
  const bodyRef = useRef<HTMLDivElement | null>(null)
  const pinned = useRef(true)
  const bodyText = snapshot.output || snapshot.result
  useEffect(() => {
    const node = bodyRef.current
    if (node && pinned.current) node.scrollTop = node.scrollHeight
  }, [bodyText, snapshot.error, snapshot.state])

  const emptyNote = snapshot.state === 'running'
    ? outputStreaming(provider).note
    : snapshot.state === 'failed'
      ? 'The command failed with no output reported.'
      : snapshot.state === 'stopped'
        ? 'Stopped with no output reported.'
        : 'Finished with no output reported.'

  return <div className="live-tool-view" aria-label={`Live from the agent: ${target.label}, read-only`}>
    <header className="live-tool-head">
      <div className="live-tool-meta">
        <span className="live-tool-badge">Live from the agent</span>
        <span className="live-tool-readonly">Read-only</span>
        <span className="live-tool-agent">{target.agentName}</span>
        <span className={`live-tool-state state-${snapshot.state}`} role="status">
          {STATE_LABEL[snapshot.state]}
          {snapshot.exitCode !== null ? ` · exit ${snapshot.exitCode}` : ''}
        </span>
      </div>
      <code className="live-tool-command" title={snapshot.command}><span aria-hidden="true">$ </span>{snapshot.command}</code>
    </header>
    <div ref={bodyRef} className="live-tool-body" tabIndex={0} aria-label="Tool output, read-only" onScroll={(event) => { const node = event.currentTarget; pinned.current = node.scrollHeight - node.scrollTop - node.clientHeight < 48 }}>
      {bodyText ? <pre className="live-tool-output">{bodyText}</pre> : !snapshot.error && <p className="live-tool-note">{emptyNote}</p>}
      {snapshot.error && <pre className="live-tool-error">{snapshot.error}</pre>}
      {snapshot.masked && <p className="live-tool-note">Possible keys and passwords are hidden here. The agent's full output is unchanged.</p>}
    </div>
  </div>
}
