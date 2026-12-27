// After a new project (owner, 8 November 2026): staff it with the CEO's help,
// hire by hand, or skip. Either path can be taken later from the project's +.
import { MessagesSquare, UserPlus, X } from 'lucide-react'
import type { Project } from '../types'
import { useDialogAccessibility } from './dialogFocus'
import './teamPage.css'

export function StaffProjectDialog({ project, ceoName, canAskCeo, onAskCeo, onHire, onSkip }: {
  project: Project
  ceoName: string
  canAskCeo: boolean
  onAskCeo: () => void
  onHire: () => void
  onSkip: () => void
}) {
  const { ref, close } = useDialogAccessibility(onSkip)
  return <div className="team-dialog-backdrop" onPointerDown={(event) => { if (event.target === event.currentTarget) close() }}>
    <section ref={ref} tabIndex={-1} className="team-dialog staff-dialog" role="dialog" aria-modal="true" aria-label={`Staff ${project.name}`}>
      <header className="team-dialog-head">
        <div><h2>Who should work on {project.name}?</h2><span>You can change the team any time.</span></div>
        <button type="button" className="icon-button tiny" aria-label="Close" onClick={close}><X size={15} /></button>
      </header>
      <div className="staff-options">
        <button data-dialog-initial-focus type="button" className="staff-option" disabled={!canAskCeo} onClick={onAskCeo}>
          <MessagesSquare size={18} aria-hidden="true" />
          <span><strong>Interview with {ceoName}</strong><small>Explain the project; {ceoName} suggests who to hire.</small></span>
        </button>
        <button type="button" className="staff-option" onClick={onHire}>
          <UserPlus size={18} aria-hidden="true" />
          <span><strong>I'll hire myself</strong><small>Pick employees from the list of specialists.</small></span>
        </button>
      </div>
      <footer className="team-dialog-actions"><button type="button" className="ghost-button small" onClick={close}>Not now</button></footer>
    </section>
  </div>
}
