import type { Session } from '../types'
import { PAUSE_ALL_SETTINGS } from './PausedBanner'

const cancellableStates = new Set(['starting', 'working', 'waiting_permission', 'waiting_user'])

/** The daemon exposes cancellation rather than a resumable pause operation. */
export function sessionsForPauseRequest(sessions: Session[]) {
  return sessions.filter((session) => cancellableStates.has(session.state ?? ''))
}

type Call = <T = unknown>(method: string, params?: Record<string, unknown>) => Promise<T>

export interface PauseAllResult { schedulesPaused: boolean; tasksPaused: boolean; /** Everything asked for was accepted. */ ok: boolean; message: string }

/**
 * Pause all agents from the tray: pause scheduled runs and the task queue, so a
 * freed slot starts nothing new, then ask the daemon to cancel every active session. Every failure is in the returned message, so the
 * owner never believes schedules stopped when they did not (audit F1, 29 November 2026).
 */
export async function requestPauseAll(call: Call, describe: (reason: unknown) => string): Promise<PauseAllResult> {
  const [schedulesSetting, tasksSetting] = PAUSE_ALL_SETTINGS
  let schedulesPaused = false
  let tasksPaused = false
  let scheduleNote = ''
  try { await call('settings.set', { key: schedulesSetting, value: true }); schedulesPaused = true; scheduleNote = 'Scheduled runs are paused.' }
  catch (reason) { scheduleNote = `Scheduled runs could not be paused: ${describe(reason)}` }
  try { await call('settings.set', { key: tasksSetting, value: true }); tasksPaused = true; scheduleNote += ' Queued tasks are paused.' }
  catch (reason) { scheduleNote += ` Queued tasks could not be paused: ${describe(reason)}` }
  const withSchedules = (text: string) => `${scheduleNote} ${text}`
  let sessions: Session[]
  try { sessions = (await call<{ sessions?: Session[] }>('session.list')).sessions ?? [] }
  catch (reason) { return { schedulesPaused, tasksPaused, ok: false, message: withSchedules(`Could not list active sessions: ${describe(reason)}`) } }
  const targets = sessionsForPauseRequest(sessions)
  if (!targets.length) return { schedulesPaused, tasksPaused, ok: schedulesPaused && tasksPaused, message: withSchedules('There are no active sessions to cancel.') }
  const results = await Promise.all(targets.map(async (session) => {
    try { await call('session.cancel', { sessionId: session.id }); return { session, error: null as string | null } }
    catch (reason) { return { session, error: describe(reason) } }
  }))
  const failures = results.filter((result) => result.error)
  return { schedulesPaused, tasksPaused, ok: schedulesPaused && tasksPaused && !failures.length, message: withSchedules(failures.length
    ? `Cancellation requested for ${results.length - failures.length} of ${results.length} active sessions. ${failures.map(({ session, error }) => `${session.title || session.id}: ${error}`).join(' · ')}`
    : `Cancellation requested for ${results.length} active sessions. Provider confirmation may take a moment.`) }
}
