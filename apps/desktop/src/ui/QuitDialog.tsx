// Quitting stops every coding agent with the app, so it asks first while any is
// running or waiting (23 December 2026). With nothing running it just quits.
import { ConfirmDialog } from './ConfirmDialog'

export function quitImpactCopy(count: number): string {
  if (count < 1) return 'Work is still running. It stops when Retinue closes.'
  return `${count === 1 ? '1 conversation is' : `${count} conversations are`} running or waiting for you. ${count === 1 ? 'It stops' : 'They stop'} when Retinue closes.`
}

export function QuitDialog({ affected, onQuit, onCancel }: { affected: number; onQuit: () => Promise<void>; onCancel: () => void }) {
  return <ConfirmDialog title="Quit Retinue?" body={quitImpactCopy(affected)} confirmLabel="Quit" cancelLabel="Keep working" tone="warning" onConfirm={onQuit} onCancel={onCancel} />
}
