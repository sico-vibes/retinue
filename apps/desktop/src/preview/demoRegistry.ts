import { clipboardReadFailures, dictationReasons, pairingFailures, scaffoldFailures, workflowRpcErrors } from './demoWorkflowErrors'
import { GROUPS, type Step } from './inspector/scenarios'
import { ICON_PACKS } from '../ui/icons/iconPackIds'
import { THINKING_LOADER_IDS, THINKING_LOADER_LABELS } from '../ui/kits/amicro/thinking-loaders/ids'

export type DemoEntry = {
  id: string
  area: string
  label: string
  url: string
  steps?: readonly Step[]
  errorCode?: string
}

const conversation = '/?no-intro&clean&idle&session=session-codex&agent=agent-codex'
const iconDemo = `${conversation}&accent=%235d56cc`
const live = (id: string, area: string, label: string): DemoEntry => ({ id, area, label, url: `${conversation}&demo-live=${id}` })

// Explicit so a new code or alias is caught by the coverage test.
const errorCodes = [
  'invalid_argument', 'invalidargument', 'provider_unavailable', 'providerunavailable', 'no_adapter', 'not_installed',
  'unauthenticated', 'not_signed_in', 'notsignedin', 'auth_required', 'authrequired', 'unauthorized',
  'rate_limited', 'ratelimited', 'overloaded', 'too_many_requests', 'model_unavailable', 'modelunavailable', 'invalid_model',
  'context', 'context_exhausted', 'context_overflow', 'timeout', 'process_exited', 'processexited', 'process_error',
  'permission_denied', 'permissiondenied', 'permission', 'quota', 'quota_exceeded', 'usage_limit', 'budget', 'budget_stop',
  'not_found', 'notfound', 'conflict', 'internal', 'cancelled', 'canceled', 'aborterror', 'provider_error', 'provider',
  'protocol_error', 'config_unsupported', 'config', 'unsupported',
]

const areas: Record<string, string> = {
  main: 'Main shell', launch: 'First run and launch', messages: 'Conversation',
  approvals: 'Approvals', phone: 'Remote', machines: 'Linked machines',
}

const demo = (id: string, area: string, label: string, route: string, steps?: readonly Step[]): DemoEntry => ({ id, area, label, url: route, steps })
const click = (clickText: string): Step => ({ clickText })
const tap = (selector: string): Step => ({ click: selector })
const settings = (page: string, query = '') => `/?no-intro&clean&open=settings:${page}${query}`
const fail = (entry: DemoEntry, method: string, code?: string): DemoEntry => ({
  ...entry, url: `${entry.url}&demo-rpc-error=${method}${code ? `&demo-error-code=${code}` : ''}`,
})
const health = settings('Health')
const connectors = settings('Connectors')
const skills = settings('Skills', '&demo-learned')
const launchers = settings('Agents', '&demo-profiles=saved')
const diagnostics = '/?no-intro&clean&open=diagnostics'
const keyboardSettings = settings('Keyboard')
const newConversationBinding = '[data-shortcut="conversation.new"] .keybinding-keys'
const quickSwitcherBinding = '[data-shortcut="app.quickSwitcher"] .keybinding-keys'
const recordShortcut = tap(newConversationBinding)
const saveShortcut: Step = { press: [newConversationBinding, { key: 'n', ctrlKey: true, altKey: true }] }
const memorySettings = settings('Memory')
const memoryNotes = settings('Memory', '&demo-memory=notes')
const speechSettings = settings('Speech')
const addLauncher: Step[] = [
  click('Add launcher'),
  { type: ['input[aria-label="Profile name"]', 'My Codex launcher'] },
  { type: ['input[aria-label="Profile executable"]', 'C:/Tools/codex.exe'] },
  click('Save launcher'),
]
const phone = '/remote.html?phone=paired'
const changeModel: Step[] = [{ click: 'button.model-pill[aria-haspopup="menu"]' }, { click: '.model-menu [role="menuitemradio"][data-value]:not([data-value="gpt-6.1-sol"])' }]

const pairing = settings('Machines')
const probeMachine: Step[] = [click('Link a machine'), { type: ['.machine-pair input.text-input', 'https://work-laptop.example.ts.net'] }, { click: '.machine-pair button[type=submit]' }]
const pairMachine: Step[] = [...probeMachine, { type: ['.machine-code', 'K7QM-4XPD'] }, { click: '.machine-pair button[type=submit]' }]
const newProject = '/?no-intro&clean&open=new-project&demo-project-folder'
const cloneProject: Step[] = [click('Clone'), { type: ['input[placeholder="https://github.com/owner/repo.git"]', 'https://github.com/example/project.git'] }, { click: 'button[aria-describedby="clone-where"]' }, { click: '.blob-dialog-actions .primary-button' }]
const searchProject: Step[] = [{ type: ['input[aria-label="Search for"]', 'invoice'] }]
const workflowRoutes: Record<keyof typeof workflowRpcErrors, { area: string; label: string; url: string; steps: readonly Step[] }> = {
  'machine.probe': { area: 'Linked machines', label: 'Check machine address', url: pairing, steps: probeMachine },
  'machine.pair.begin': { area: 'Linked machines', label: 'Start machine pairing', url: pairing, steps: pairMachine },
  'project.clone': { area: 'Projects', label: 'Clone repository', url: newProject, steps: cloneProject },
  'project.discover': { area: 'Projects', label: 'Find repositories', url: newProject, steps: [click('Find'), { click: 'button[aria-describedby="discover-where"]' }] },
  'project.content.search': { area: 'Projects', label: 'Search project', url: conversation + '&open=project-search', steps: searchProject },
  'project.create': { area: 'Projects', label: 'Add discovered repository (select one and add it)', url: newProject, steps: [click('Find'), { click: 'button[aria-describedby="discover-where"]' }] },
  'project.update': { area: 'Projects', label: 'Save project settings', url: conversation + '&open=project-settings', steps: [{ click: '.blob-dialog-actions .primary-button' }] },
  'project.delete': { area: 'Projects', label: 'Delete project', url: conversation + '&open=delete-project', steps: [{ click: '.danger-confirm-button' }] },
  'project.sharedSettings.trust': { area: 'Projects', label: 'Trust shared settings file', url: conversation + '&open=project-settings', steps: [click('Trust this file')] },
  'project.sharedSettings.untrust': { area: 'Projects', label: 'Stop using shared settings file', url: conversation + '&open=project-settings&demo-shared=trusted', steps: [click('Stop using it')] },
  'project.sharedSettings.write': { area: 'Projects', label: 'Write shared settings file', url: conversation + '&open=project-settings&demo-shared=missing', steps: [click('Write my saved settings to the file')] },
  'project.scaffold': { area: 'Projects', label: 'Create project', url: newProject, steps: [{ type: ['input[placeholder="my-project"]', 'invoice-tests'] }, { click: 'button[aria-describedby="new-project-where"]' }, click('Create project')] },
  'session.cancel': { area: 'Conversation', label: 'Stop a running turn', url: conversation + '&demo-live=stoppable', steps: [tap('button[aria-label="Cancel turn"]')] },
}

export const demoEntries: readonly DemoEntry[] = [
  demo('settings-keyboard-recording', 'Settings', 'Keyboard: record a shortcut', keyboardSettings, [recordShortcut]),
  demo('settings-keyboard-conflict', 'Settings', 'Keyboard: a shortcut is already assigned', keyboardSettings, [recordShortcut, { press: [newConversationBinding, { key: 'k', ctrlKey: true }] }]),
  demo('settings-keyboard-reserved', 'Settings', 'Keyboard: a reserved shortcut', keyboardSettings, [recordShortcut, { press: [newConversationBinding, { key: 'c', ctrlKey: true }] }]),
  demo('settings-keyboard-custom', 'Settings', 'Keyboard: an edited shortcut with Reset', keyboardSettings, [recordShortcut, saveShortcut]),
  demo('settings-keyboard-cleared', 'Settings', 'Keyboard: a cleared shortcut with Reset', keyboardSettings, [tap(quickSwitcherBinding), { press: [quickSwitcherBinding, { key: 'Backspace' }] }]),
  fail(demo('settings-keyboard-save-error', 'Settings', 'Keyboard: a shortcut could not be saved', keyboardSettings, [recordShortcut, saveShortcut]), 'settings.set'),
  demo('settings-memory-empty', 'Settings', 'Memory: no notes yet', memorySettings),
  demo('settings-memory-disabled', 'Settings', 'Memory: note recall is off', memorySettings, [tap('.memory-switches .toggle')]),
  demo('settings-memory-loading', 'Settings', 'Memory: reading notes', settings('Memory', '&demo-memory=loading')),
  demo('settings-memory-notes', 'Settings', 'Memory: a shared note to review and a saved note', memoryNotes),
  demo('settings-memory-no-match', 'Settings', 'Memory: no notes match a search', memoryNotes, [{ type: ['.memory-search', 'missing title'] }]),
  demo('settings-memory-about-limit', 'Settings', 'Memory: the About you text exceeds its limit', memorySettings, [{ type: ['.memory-about textarea', 'x'.repeat(1501)] }]),
  demo('settings-memory-add', 'Settings', 'Memory: add a note', memorySettings, [click('Add note')]),
  demo('settings-memory-edit', 'Settings', 'Memory: edit a saved note', memoryNotes, [tap('.memory-row:not(.unreviewed) button[aria-label^="Edit "]')]),
  demo('settings-memory-note-limit', 'Settings', 'Memory: a note exceeds its character limits', memorySettings, [click('Add note'), { type: ['.memory-dialog input[data-dialog-initial-focus]', 'x'.repeat(121)] }, { type: ['.memory-dialog textarea', 'x'.repeat(2001)] }]),
  fail(demo('settings-memory-read-error', 'Settings', 'Memory: notes could not be read', memorySettings), 'memory.list'),
  fail(demo('settings-memory-note-error', 'Settings', 'Memory: a note could not be saved', memorySettings, [click('Add note'), { type: ['.memory-dialog input[data-dialog-initial-focus]', 'Review the checklist'] }, { type: ['.memory-dialog textarea', 'Keep the checklist beside the project notes.'] }, tap('.memory-dialog .primary-button')]), 'memory.create'),
  demo('settings-dictation-off', 'Settings', 'Dictation is off and models are still readable', speechSettings, [tap('.settings-content [role="switch"][aria-label="Dictation"]')]),
  demo('settings-dictation-loading', 'Settings', 'Dictation: checking for speech models', settings('Speech', '&speech-catalog=loading')),
  demo('settings-dictation-empty', 'Settings', 'Dictation: no speech models were found', settings('Speech', '&speech-catalog=empty')),
  demo('settings-dictation-read-error', 'Settings', 'Dictation: speech models could not be loaded', settings('Speech', '&speech-catalog=error')),
  demo('settings-dictation-downloading', 'Settings', 'Dictation: a speech model is downloading', settings('Speech', '&speech-catalog=downloading')),
  demo('settings-dictation-installed', 'Settings', 'Dictation: choose between installed speech models', settings('Speech', '&speech-catalog=ready')),
  demo('settings-dictation-consent', 'Settings', 'Dictation: confirm before choosing Cloud', speechSettings, [tap('.select-trigger[aria-label^="Transcription engine"]'), tap('.select-option[data-value="automatic"]')]),
  // Showcase (owner, 29 November 2026): one link with a lot of conversations in every status, settled chats and a CEO
  // conversation with assignments in every state. The Employees entry leaves the mode free, so the + menu or the command
  // palette (Switch to Professional mode) flips it in place.
  demo('showcase', 'Showcase', 'Showcase: everything at once (switch modes from the + menu)', '/?no-intro&clean&busy&settled&scene=team'),
  demo('showcase-professional', 'Showcase', 'Showcase in Professional mode', '/?no-intro&clean&busy&settled&scene=team&mode=professional'),
  ...Object.entries(workflowRoutes).flatMap(([key, route]) => {
    const method = key as keyof typeof workflowRpcErrors
    return Object.keys(workflowRpcErrors[method]).map((code) => fail(demo(`workflow-${method}-${code}`, route.area, `${route.label}: ${code.replaceAll('_', ' ')}`, route.url, route.steps), method, code))
  }),
  // Linux port (27 November 2026): `demo-os=linux` shows the Linux wording (secret store, startup, file manager, firewall).
  demo('linux-general', 'Linux', 'Settings on Linux: start when you sign in, keep awake', settings('General', '&demo-os=linux')),
  demo('linux-secrets', 'Linux', 'Secrets kept in the system keyring', settings('Secrets', '&demo-os=linux')),
  demo('linux-vault', 'Linux', 'Vault items kept in the system keyring', settings('Vault', '&demo-os=linux')),
  demo('linux-connectors', 'Linux', 'Connector tokens kept in the system keyring', settings('Connectors', '&demo-os=linux')),
  demo('linux-native-remote', 'Linux', 'Native remote: the Linux firewall is not managed', '/?no-intro&clean&open=settings:Remote&remote-method=native&demo-os=linux'),
  demo('linux-title-bar', 'Linux', 'The drawn Linux title bar: name, minimise, maximise and close', '/?no-intro&clean&idle&demo-os=linux'),
  demo('linux-wayland-companion', 'Linux', 'On Wayland the companion settings say it cannot float or keep its place', conversation + '&companion&mode=home&view=settings&demo-os=linux&wayland'),
  demo('linux-conversation', 'Linux', 'A conversation on Linux (file manager wording in the side panel)', `${conversation}&demo-os=linux`),
  demo('machine-remote-conversation','Linked machines', 'An employee on another machine opens in the conversation pane', '/?no-intro&clean&machines=2&demo-machine-view'),
  demo('send-and-next', 'Conversation', 'Send a message, then open the next conversation that needs you', conversation + '&demo-send-next', [{ type: ['.composer-box textarea', 'Please run the focused tests.'] }]),
  demo('send-and-next-configured', 'Conversation', 'Send and next when Ctrl+Enter is set to send', conversation + '&demo-send-next&send-shortcut=ctrl%2Benter', [{ type: ['.composer-box textarea', 'Please run the focused tests.'] }]),
  demo('conversations-settled', 'Conversation', 'Old conversations settle under a collapsed Settled shelf', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&settled'),
  demo('professional-remote-chat', 'Main shell', 'Professional mode: a chat on another machine opens in a tab, like a local one', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&machines=2&favicon&mode=professional&open-remote'),
  demo('professional-add-project-menu', 'Main shell', 'Professional mode: add a project here or on another device', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&machines=2&favicon&mode=professional&pro-menu=project'),
  demo('professional-new-chat-menu', 'Main shell', 'Professional mode: start a chat here or on another device', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&machines=2&favicon&mode=professional&pro-menu=chat'),
  // 28 November 2026: orchestration, Lanes, thinking and Professional-mode agents.
  demo('orchestration-subagents', 'Conversation', 'Professional mode: the orchestrator’s subagents, one working, two done with their last words, one failed; Waiting on 1 subagent above the composer', '/?no-intro&clean&scene=orchestration&mode=professional&favicon'),
  demo('orchestration-messaged', 'Conversation', 'Employees mode: the same assignments as the Messaged chip, with each reply under its row', '/?no-intro&clean&scene=orchestration'),
  demo('orchestration-lanes-menu', 'Conversation', 'The Lanes menu in the CEO’s conversation: who does each kind of work', '/?no-intro&clean&scene=orchestration&mode=professional&favicon', [tap('.lanes-trigger')]),
  demo('orchestration-lanes-unusable', 'Conversation', 'The Lanes menu with a lane whose coding agent is not set up here', '/?no-intro&clean&scene=orchestration&lane-unusable', [tap('.lanes-trigger')]),
  demo('orchestration-lanes-add', 'Conversation', 'Adding a lane: the work, who does it, the model, the effort and where it applies', '/?no-intro&clean&scene=orchestration&mode=professional&favicon', [tap('.lanes-trigger'), click('Add a lane')]),
  demo('orchestration-retinue-tools', 'Conversation', 'Retinue’s own tools read as sentences with the Retinue mark', '/?no-intro&clean&scene=orchestration&activity'),
  demo('orchestration-lineage', 'Conversation', 'A child conversation names its parent under the header', '/?no-intro&clean&scene=orchestration&mode=professional&favicon', [click('Open')]),
  demo('thinking-line-live', 'Conversation', 'The thinking line while a reply is being written (Settings › Messages)', '/?no-intro&clean&scene=thinking-line&thinking'),
  demo('thinking-line-settled', 'Conversation', 'The thinking line folded into the summary once the turn ends', '/?no-intro&clean&scene=thinking-line-done&thinking', [click('thought once')]),
  demo('thinking-line-off', 'Conversation', 'Thinking off (the default): no thinking line', '/?no-intro&clean&scene=thinking-line'),
  demo('library-composer-working', 'Conversation', 'Library: working status with recorded turn time', '/?no-intro&clean&scene=working&demo-live-status&theme-pack=library'),
  demo('library-composer-thinking', 'Conversation', 'Library: thinking status without showing reasoning text', '/?no-intro&clean&scene=thinking-line&demo-live-status&theme-pack=library'),
  demo('library-composer-waiting', 'Conversation', 'Library: waiting for you with recorded turn time', '/?no-intro&clean&scene=question-single&demo-live-status&theme-pack=library'),
  demo('library-reasoning-live', 'Conversation', 'Library: the live reasoning indicator and its elapsed time', '/?no-intro&clean&scene=thinking-line&thinking&activity&demo-live-status&theme-pack=library'),
  demo('library-reasoning-reduced', 'Conversation', 'Library: the live reasoning indicator with reduced motion', '/?no-intro&clean&scene=thinking-line&thinking&activity&demo-live-status&motion=reduced&theme-pack=library'),
  demo('library-composer-time-missing', 'Conversation', 'Library: the normal working line when turn time is unavailable', '/?no-intro&clean&scene=working&theme-pack=library'),
  demo('professional-plus-menu', 'Main shell', 'Professional mode: the + menu starts chats, projects and tasks, with no hiring words', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&mode=professional&favicon', [tap('[data-testid="create-blob"]')]),
  demo('employees-plus-menu', 'Main shell', 'Employees mode: the + menu, with a switch to Professional mode', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex', [tap('[data-testid="create-blob"]')]),
  demo('professional-device-menu', 'Main shell', 'Professional mode: new chat, folder or clone on one device', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&machines=2&favicon&mode=professional&pro-menu=device'),
  demo('professional-remote-folder', 'Main shell', 'Professional mode: open a folder on another machine', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&machines=2&favicon&mode=professional&remote-project=folder'),
  demo('professional-remote-clone', 'Main shell', 'Professional mode: clone a repository on another machine', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&machines=2&favicon&mode=professional&remote-project=clone'),
  demo('professional-many-devices', 'Main shell', 'Professional mode: four devices (two online, two offline) with many chats', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&machines=many&favicon&settled&mode=professional'),
  demo('local-remote-sidebar', 'Main shell', 'Employees mode: Local | Remote under the CEO, settled conversations docked in one shelf', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&settled&machines=2&sidebar=local'),
  demo('busy-workload', 'Main shell', 'A large workload: seven projects, about 120 conversations with every status, a third settled, four devices', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&busy&settled&machines=many&favicon'),
  demo('local-remote-sidebar-remote', 'Main shell', 'Employees mode: the Remote side lists linked devices', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&machines=2&sidebar=remote'),
  demo('local-remote-sidebar-empty', 'Main shell', 'Employees mode: Remote with no linked device', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&sidebar=remote'),
  demo('professional-mode', 'Main shell', 'Professional mode: plain chat list with provider logos and tabs', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&settled&machines=2&favicon&mode=professional'),
  demo('machine-sidebar-folded', 'Linked machines', 'Other devices in the sidebar, foldable', '/?no-intro&clean&machines=2'),
  demo('machine-invalid-address', 'Linked machines', 'Address fails form validation', pairing, [click('Link a machine'), { type: ['.machine-pair input.text-input', 'not an address'] }]),
  demo('machine-unreachable', 'Linked machines', 'Machine address is unreachable', pairing + '&demo-machine-probe=unreachable', probeMachine),
  demo('machine-wrong-server', 'Linked machines', 'Address is not a Retinue machine', pairing + '&demo-machine-probe=wrong-server', probeMachine),
  ...['expired', 'rejected', 'cancelled', 'failed'].map((state) => demo(`machine-pair-${state}`, 'Linked machines', `Pairing ${state}`, `${pairing}&demo-machine-pair=${state}`, pairMachine)),
  ...Object.entries(pairingFailures).map(([reason, detail]) => demo(`machine-pair-${reason}`, 'Linked machines', detail, `${pairing}&demo-machine-pair=${reason}`, pairMachine)),
  demo('project-shared-settings-invalid', 'Projects', 'Shared settings file is invalid', conversation + '&open=project-settings&demo-shared=invalid'),
  demo('project-invalid-name', 'Projects', 'Project folder name is invalid', newProject, [{ type: ['input[placeholder="my-project"]', 'invalid/name'] }]),
  demo('project-clone-job-failed', 'Projects', 'Clone job fails after starting', newProject + '&clone=fail', cloneProject),
  demo('project-search-invalid-pattern', 'Projects', 'Search pattern is invalid', conversation + '&open=project-search&demo-search-pattern', [{ click: 'button[aria-label="Regular expression"]' }, { type: ['input[aria-label="Search for"]', '('] }]),
  ...Object.entries(clipboardReadFailures).map(([id, message]) => demo(
    `clipboard-image-${id}-error`, 'Clipboard', message, `${conversation}&demo-clipboard=${id}`, [{ paste: '.composer-box textarea' }],
  )),
  demo('clipboard-connect-command-error', 'Clipboard', 'Connect command could not be copied', settings('Connections', '&preset=mcp&demo-clipboard=write'), [{ click: '.connect-command-copy' }]),
  demo('clipboard-image-empty', 'Clipboard', 'Paste with no image (stays quiet)', conversation + '&demo-clipboard=empty', [{ paste: '.composer-box textarea' }]),
  demo('clipboard-image-stage-error', 'Clipboard', 'Pasted image could not be staged', conversation + '&demo-clipboard=stage', [{ paste: '.composer-box textarea' }]),
  ...Object.entries(scaffoldFailures).map(([id, detail]) => demo(`project-scaffold-step-${id}`, 'Projects', detail, newProject + `&demo-scaffold-step=${id}`, workflowRoutes['project.scaffold'].steps)),
  fail(demo('machine-name-save-error', 'Linked machines', 'This machine name could not be saved (edit the name)', pairing), 'machine.self.rename'),
  fail(demo('machine-link-refresh-error', 'Linked machines', 'Linked machine could not be checked (refresh a link)', settings('Machines', '&machines=1')), 'machine.refresh'),
  fail(demo('outside-preview-error', 'Accounts', 'Claude Code settings could not be changed (open outside sessions setup)', settings('General')), 'outside.preview'),
  fail(demo('computer-action-error', 'Companion', 'Linked computer action fails (use a power control)', settings('Computer', '&preset=computer')), 'computer.action'),
  fail(demo('subbot-stop-error', 'Conversation', 'Helpers could not be stopped', conversation + '&subbots=1', [click('Stop all')]), 'delegation.cancelGroup'),
  ...['bubble', 'companion'].flatMap((surface) => [
    demo(`dictation-error-${surface}`, 'Dictation', `Microphone unavailable (${surface})`, `/dictation-preview.html?state=error&surface=${surface}`),
    ...dictationReasons.flatMap((reason, index) => ['missing', 'failed'].map((fallback) => demo(
      `dictation-${surface}-${index}-${fallback}`, 'Dictation', `${reason}: local model ${fallback} (${surface})`,
      `/dictation-preview.html?state=error&surface=${surface}&reason=${encodeURIComponent(reason)}&fallback=${fallback}`,
    ))),
  ]),
  demo('roster-reorder', 'Main shell', 'Reorder Codex employees by dragging in the roster', conversation),
  demo('terminal-shell', 'Main shell', 'The terminal dock: a shell opens in the conversation\'s project folder', `${conversation}&open=terminal`),
  fail(demo('roster-stale', 'Main shell', 'Roster order out of date (drag an employee)', conversation), 'agent.reorder', 'invalid_argument'),
  fail(demo('roster-runtime-missing', 'Main shell', 'Roster runtime unavailable (drag an employee)', conversation), 'agent.reorder', 'not_found'),
  demo('oauth-idle', 'Connectors', 'Browser sign-in ready', connectors + '&demo-oauth=idle'),
  demo('oauth-pending', 'Connectors', 'Browser sign-in pending (can cancel)', connectors + '&demo-oauth=pending', [click('Sign in')]),
  demo('oauth-authorized', 'Connectors', 'Browser sign-in completed', connectors + '&demo-oauth=authorized', [click('Sign in')]),
  demo('oauth-error', 'Connectors', 'Browser sign-in failed', connectors + '&demo-oauth=error', [click('Sign in')]),
  fail(demo('oauth-start-error', 'Connectors', 'Browser sign-in could not start', connectors + '&demo-oauth=idle', [click('Sign in')]), 'connector.oauth.start'),
  fail(demo('oauth-status-error', 'Connectors', 'Browser sign-in status unavailable', connectors + '&demo-oauth=idle'), 'connector.oauth.status'),
  fail(demo('connectors-load-error', 'Connectors', 'Connectors could not be read', connectors), 'connector.list'),
  demo('diagnostics-saved', 'Health', 'Diagnostics saved', diagnostics, [click('Save as')]),
  fail(demo('diagnostics-list-error', 'Health', 'Diagnostics list could not be read', diagnostics), 'diagnostics.preview'),
  demo('diagnostics-dialog-error', 'Health', 'Diagnostics save dialog could not open', diagnostics + '&demo-diagnostics=dialog-error', [click('Save as')]),
  demo('diagnostics-write-error', 'Health', 'Diagnostics file could not be saved', diagnostics + '&demo-diagnostics=write-error', [click('Save as')]),
  fail(demo('worktree-list-error', 'Health', 'Task copies could not be listed', health), 'worktree.abandoned'),
  demo('worktree-unknown', 'Health', 'A leftover task copy whose changes could not be read: kept, with Remove off', health),
  demo('execution-recorded', 'Conversation', 'Recorded effective execution settings', conversation + '&open=bot-edit&demo-execution', [click('Technical details')]),
  demo('employee-runtime-gone', 'Conversation', 'Employee whose coding agent was retired', conversation + '&open=bot-edit&demo-runtime-gone'),
  demo('execution-empty', 'Conversation', 'No recorded execution settings', conversation + '&open=bot-edit', [click('Technical details')]),
  fail(demo('execution-load-error', 'Conversation', 'Effective execution settings unavailable', conversation + '&open=bot-edit', [click('Technical details')]), 'exec.snapshot.latest'),
  demo('model-change-plan', 'Conversation', 'Plan a conversation model change', conversation, changeModel),
  fail(demo('model-change-plan-error', 'Conversation', 'Model change plan unavailable (choose a different model)', conversation, changeModel), 'session.model.plan', 'internal'),
  demo('manager-troubleshoot', 'Conversation', 'Ask the CEO to troubleshoot', conversation + '&demo-troubleshoot', [click('Ask the CEO to troubleshoot')]),
  fail(demo('manager-troubleshoot-error', 'Conversation', 'Troubleshooting could not start', conversation + '&demo-troubleshoot', [click('Ask the CEO to troubleshoot')]), 'manager.troubleshoot', 'internal'),
  demo('message-image-open', 'Conversation', 'Attached image and lightbox', conversation + '&demo-image=ready', [{ click: 'button[aria-label="Open invoice.png"]' }]),
  demo('message-image-missing', 'Conversation', 'Attached image is no longer available', conversation + '&demo-image=missing'),
  demo('owner-grant-live', 'Companion', 'Employee is controlling this computer', conversation + '&demo-owner-grant'),
  demo('owner-grant-stop', 'Companion', 'Stop employee control of this computer', conversation + '&demo-owner-grant', [{ click: '.owner-computer-stop' }]),
  fail(demo('owner-grant-stop-error', 'Companion', 'Stop request fails and the grant stays live', conversation + '&demo-owner-grant', [{ click: '.owner-computer-stop' }]), 'owner_computer.stop'),
  demo('provider-auth-clear', 'Accounts', 'Check sign-in again', settings('Agents', '&demo-auth'), [{ click: '.runtime-sign-in .sign-in-help-actions button' }, { click: '.runtime-sign-in .sign-in-help-actions button + button' }]),
  fail(demo('provider-auth-clear-error', 'Accounts', 'Sign-in recheck failed', settings('Agents', '&demo-auth'), [{ click: '.runtime-sign-in .sign-in-help-actions button' }, { click: '.runtime-sign-in .sign-in-help-actions button + button' }]), 'runtime.auth.clear', 'internal'),
  demo('launcher-empty', 'Accounts', 'No custom launchers', settings('Agents')),
  demo('model-visibility', 'Coding agents', 'Show or hide built-in and custom models', settings('Agents', '&model-visibility=some'), [{ click: '.runtime-entry-head' }]),
  demo('model-visibility-filter-empty', 'Coding agents', 'Model filter with no matching models', settings('Agents', '&model-visibility=some'), [tap('.runtime-entry-head'), { type: ['input[aria-label="Filter models"]', 'no such model'] }]),
  demo('model-visibility-selected', 'Conversation', 'The selected model is hidden', conversation + '&model-visibility=some', [tap('.model-pill')]),
  demo('model-visibility-all-hidden', 'Conversation', 'All models hidden, with a link to Settings', conversation + '&model-visibility=all', [tap('.model-pill')]),
  demo('model-visibility-companion', 'Companion', 'All models hidden in the companion', conversation + '&companion&mode=home&view=chat&model-visibility=all', [tap('.model-pill')]),
  demo('model-visibility-empty', 'Coding agents', 'No models reported', settings('Agents', '&model-visibility=empty'), [{ click: '.runtime-entry-head' }]),
  demo('model-visibility-read-error', 'Coding agents', 'Model list could not be loaded', settings('Agents', '&model-visibility=read-error'), [{ click: '.runtime-entry-head' }]),
  demo('model-visibility-save-error', 'Coding agents', 'Model visibility could not be saved', settings('Agents', '&model-visibility=save-error'), [{ click: '.runtime-entry-head' }, click('Show all')]),
  demo('launcher-saved', 'Accounts', 'Saved custom launcher (can remove)', launchers),
  demo('launcher-add', 'Accounts', 'Save a custom launcher', launchers, addLauncher),
  fail(demo('launcher-list-error', 'Accounts', 'Custom launchers could not load', launchers), 'runtime.profile.list', 'internal'),
  fail(demo('launcher-save-error', 'Accounts', 'Custom launcher could not be saved', launchers, addLauncher), 'runtime.profile.save', 'invalid_argument'),
  fail(demo('launcher-delete-error', 'Accounts', 'Remove launcher fails on confirmation', launchers, [click('Remove')]), 'runtime.profile.delete', 'internal'),
  demo('learned-pending', 'Skills', 'Learned skill awaiting review', skills),
  demo('learned-approved', 'Skills', 'Approve a learned skill', skills, [{ click: '.skills-learned .primary-button' }]),
  demo('learned-edit', 'Skills', 'Edit and approve a learned skill', skills, [{ click: '.skills-learned .secondary-button' }, click('Save and approve')]),
  demo('learned-forget', 'Skills', 'Forget a learned skill', skills, [click('Forget'), { click: '[role="dialog"] .danger-confirm-button' }]),
  fail(demo('learned-list-error', 'Skills', 'Learned skill review unavailable', skills), 'skills.learned.list'),
  fail(demo('learned-approve-error', 'Skills', 'Learned skill could not be approved', skills, [{ click: '.skills-learned .primary-button' }]), 'skills.learned.approve'),
  fail(demo('learned-edit-error', 'Skills', 'Learned skill could not be saved', skills, [{ click: '.skills-learned .secondary-button' }, click('Save and approve')]), 'skills.learned.edit'),
  fail(demo('learned-forget-error', 'Skills', 'Learned skill could not be forgotten', skills, [click('Forget'), { click: '[role="dialog"] .danger-confirm-button' }]), 'skills.learned.forget'),
  fail(demo('skills-load-error', 'Skills', 'Skills could not be loaded', skills), 'skills.list'),
  fail(demo('skills-detail-error', 'Skills', 'This skill could not be read', skills, [{ click: 'button[aria-label="Read invoice-tests"]' }]), 'skills.get'),
  fail(demo('connections-load-error', 'Remote', 'Connection settings could not be read', settings('Connections')), 'external.status'),
  demo('settings-about', 'Settings', 'About Retinue', settings('About')),
  demo('profile-name-ask', 'Main shell', 'Profile plate asks for a name (none set yet)', '/?no-intro&clean&idle&demo-no-name&session=session-codex&agent=agent-codex', [{ click: '.profile-button' }]),
  demo('profile-menu-open', 'Main shell', 'Profile menu opened from the bottom-left plate', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex', [{ click: '.profile-button' }]),
  demo('telemetry-off', 'Privacy', 'Telemetry is off and its queue is empty', settings('Telemetry')),
  demo('telemetry-on', 'Privacy', 'Telemetry shows exactly what would be sent', settings('Telemetry', '&preset=telemetry')),
  demo('telemetry-confirm', 'Privacy', 'Turning telemetry on asks first', settings('Telemetry'), [{ click: '[aria-label="Send anonymous usage data"]' }]),
  demo('telemetry-clear', 'Privacy', 'Clear the telemetry queue', settings('Telemetry', '&preset=telemetry'), [click('Clear')]),
  // The Telemetry page in both looks, light and dark (owner, 12 December 2026).
  demo('telemetry-haze-dark', 'Privacy', 'Telemetry page in Haze, dark', settings('Telemetry', '&preset=telemetry&style=haze&theme=dark')),
  demo('telemetry-haze-light', 'Privacy', 'Telemetry page in Haze, light', settings('Telemetry', '&preset=telemetry&style=haze&theme=light')),
  demo('telemetry-stone-dark', 'Privacy', 'Telemetry page in Stone, dark', settings('Telemetry', '&preset=telemetry&style=stone&theme=dark')),
  demo('telemetry-stone-light', 'Privacy', 'Telemetry page in Stone, light', settings('Telemetry', '&preset=telemetry&style=stone&theme=light')),
  demo('webhook-off', 'Remote', 'Task lists to a dashboard: off, with the address and token to fill in', settings('Connections')),
  demo('webhook-on', 'Remote', 'Task lists to a dashboard: on and delivering', settings('Connections', '&webhook')),
  demo('webhook-failing', 'Remote', 'Task lists to a dashboard: the last delivery failed and changes were dropped', settings('Connections', '&webhook-failing')),
  demo('webhook-consent', 'Remote', 'Turning the dashboard webhook on asks first and says what is sent', settings('Connections', '&webhook'), [{ click: 'button[aria-label="Send task-list changes to a dashboard"]' }, { click: 'button[aria-label="Send task-list changes to a dashboard"]' }]),
  fail(demo('webhook-load-error', 'Remote', 'Webhook settings could not be read', settings('Connections')), 'external.webhook.status'),
  fail(demo('webhook-save-error', 'Remote', 'Webhook could not be changed (turn it off)', settings('Connections', '&webhook'), [{ click: 'button[aria-label="Send task-list changes to a dashboard"]' }]), 'external.webhook.set'),
  demo('mcp-usage', 'Remote', 'MCP usage recorded on this computer', settings('Connections', '&preset=mcp')),
  demo('mcp-clients', 'Remote', 'Coding agents the Retinue MCP can connect to', settings('Connections', '&preset=mcp')),
  demo('mcp-clients-connect', 'Remote', 'Connect a coding agent to the Retinue MCP', settings('Connections', '&preset=mcp'), [{ click: 'button[aria-label="Connect Codex"]' }]),
  demo('mcp-clients-opencode-jsonc', 'Remote', 'OpenCode with its config in opencode.jsonc: connects like any other (issue #18)', settings('Connections', '&preset=mcp&opencode-jsonc'), [{ click: 'button[aria-label="Connect OpenCode"]' }]),
  demo('mcp-clients-opencode-both', 'Remote', 'OpenCode with both opencode.jsonc and opencode.json: says which one to keep (issue #18)', settings('Connections', '&preset=mcp&opencode-both')),
  demo('mcp-clients-connect-all', 'Remote', 'Connect every coding agent at once', settings('Connections', '&preset=mcp'), [click('Connect all')]),
  demo('mcp-clients-disconnect', 'Remote', 'Remove the Retinue MCP from a coding agent', settings('Connections', '&preset=mcp'), [{ click: 'button[aria-label="Disconnect Claude Code"]' }]),
  demo('mcp-clients-off', 'Remote', 'Entries left in coding agents while the MCP is off', settings('Connections', '&preset=mcp'), [{ click: '[aria-label="Let outside sessions use Retinue"]' }]),
  fail(demo('mcp-clients-list-error', 'Remote', 'Coding agents could not be checked', settings('Connections', '&preset=mcp')), 'external.clients.list'),
  fail(demo('mcp-clients-connect-error', 'Remote', 'A coding agent could not be connected', settings('Connections', '&preset=mcp'), [{ click: 'button[aria-label="Connect Codex"]' }]), 'external.clients.connect'),
  fail(demo('mcp-clients-disconnect-error', 'Remote', 'A coding agent could not be disconnected', settings('Connections', '&preset=mcp'), [{ click: 'button[aria-label="Disconnect Claude Code"]' }]), 'external.clients.disconnect'),
  fail(demo('approvals-list-error', 'Approvals', 'Saved approvals could not be read', settings('Approvals')), 'permission.rules.list'),
  fail(demo('approvals-delete-error', 'Approvals', 'Saved approval could not be removed (remove a rule)', settings('Approvals')), 'permission.rules.delete'),
  fail(demo('approvals-update-error', 'Approvals', 'Saved approval could not be changed (change the scope of a rule)', settings('Approvals')), 'permission.rules.update'),
  fail(demo('changes-repository-error', 'Session rail', 'Repository could not be read', conversation + '&open=changes'), 'session.repository'),
  fail(demo('changes-diff-error', 'Session rail', 'Diff could not be read (select a file)', conversation + '&open=changes'), 'session.git.diff'),
  fail(demo('changes-stage-error', 'Session rail', 'Changes could not be staged (stage a file)', conversation + '&open=changes'), 'session.git.stage'),
  fail(demo('changes-revert-error', 'Session rail', 'Changes could not be discarded (discard a file change)', conversation + '&open=changes'), 'session.git.revert'),
  fail(demo('skills-scan-error', 'Skills', 'Skills from coding agents could not be read (scan for skills)', skills), 'skills.scan'),
  fail(demo('connector-tools-error', 'Connectors', 'Connector tools could not be listed (open Tools)', connectors), 'connector.tools'),
  fail(demo('connector-rule-error', 'Connectors', 'Tool rule could not be saved (change a tool rule)', connectors), 'connector.tool.rule'),
  fail(demo('connector-test-error', 'Connectors', 'Connector could not be tested (test a connector)', connectors), 'connector.test'),
  fail(demo('connector-add-error', 'Connectors', 'Connector could not be added (submit the connector form)', connectors), 'connector.add'),
  demo('web-off', 'Retinue Web', 'Settings → Web: off, nothing listening', settings('Web')),
  demo('web-on', 'Retinue Web', 'Settings → Web: on, with two signed-in browsers', settings('Web', '&web=on')),
  demo('web-port-busy', 'Retinue Web', 'Settings → Web: the port is taken (turn it on)', settings('Web', '&web=busy')),
  fail(demo('vault-reveal-error', 'Vault', 'Vault value could not be revealed (reveal a field)', settings('Vault')), 'vault.reveal'),
  fail(demo('vault-save-error', 'Vault', 'Vault item could not be saved (add an item)', settings('Vault')), 'vault.create'),
  fail(demo('vault-request-error', 'Vault', 'Vault request could not be answered (answer the request)', conversation + '&vault=request'), 'vault.use.answer'),
  fail(demo('remote-push-setting-error', 'Remote', 'Host declined the notification setting (change the setting)', settings('Remote')), 'remote.push.set'),
  demo('backup-save-dialog-error', 'Backup', 'Backup save dialog could not open', settings('Backup', '&demo-backup=save-dialog'), [click('Export a backup')]),
  demo('backup-write-error', 'Backup', 'Backup could not be saved', settings('Backup', '&demo-backup=write'), [click('Export a backup')]),
  demo('template-write-error', 'Backup', 'Template could not be saved', settings('Backup', '&demo-backup=write'), [click('Export a template')]),
  demo('backup-file-dialog-error', 'Backup', 'Backup file dialog could not open', settings('Backup', '&demo-backup=open-dialog'), [click('Choose a backup')]),
  demo('backup-read-error', 'Backup', 'Backup could not be read', settings('Backup', '&demo-backup=read'), [click('Choose a backup')]),
  demo('backup-restore-copy', 'Backup', 'A restore names the copy of your data kept from before it', settings('Backup'), [click('Choose a backup'), click('Restore')]),
  fail(demo('backup-restore-error', 'Backup', 'Backup could not be restored', settings('Backup'), [click('Choose a backup'), click('Restore')]), 'backup.import'),
  ...['unsupported', 'off-at-computer', 'blocked', 'off', 'on'].map((state) => demo(
    `push-${state}`, 'Remote', `Phone notifications: ${state.replaceAll('-', ' ')}`, `${phone}&demo-push=${state}`, [click('This device')],
  )),
  demo('push-subscribe', 'Remote', 'Turn phone notifications on', phone + '&demo-push=off', [click('This device'), click('Turn on')]),
  demo('push-unsubscribe', 'Remote', 'Turn phone notifications off', phone + '&demo-push=on', [click('This device'), click('Turn off')]),
  fail(demo('push-key-error', 'Remote', 'Phone notification configuration unavailable', phone + '&demo-push=off', [click('This device')]), 'push.key'),
  fail(demo('push-subscribe-error', 'Remote', 'Phone notifications could not be turned on', phone + '&demo-push=off', [click('This device'), click('Turn on')]), 'push.subscribe'),
  fail(demo('push-unsubscribe-error', 'Remote', 'Phone notifications could not be turned off', phone + '&demo-push=on', [click('This device'), click('Turn off')]), 'push.unsubscribe'),
  demo('side-conversation-archive', 'Conversations', 'A finished side conversation: Archive from its menu (issue #16)', '/?no-intro&clean&idle&session=session-team-leader&agent=agent-codex&side-failed', [tap('.convo-row[data-session-id="session-team-leader"] .convo-twisty'), { contextmenu: '.convo-row[data-session-id="session-team-side"]' }]),
  demo('side-conversation-dismiss', 'Conversations', 'A failed side conversation: Dismiss from its menu (issue #16)', '/?no-intro&clean&idle&session=session-team-leader&agent=agent-codex&side-failed', [tap('.convo-row[data-session-id="session-team-leader"] .convo-twisty'), { contextmenu: '.convo-row[data-session-id="session-team-side-failed"]' }]),
  demo('side-conversation-clear-finished', 'Conversations', 'Clear finished side conversations from the parent (issue #16)', '/?no-intro&clean&idle&session=session-team-leader&agent=agent-codex&side-failed', [tap('.convo-row[data-session-id="session-team-leader"] .convo-action')]),
  demo('running-now-stale-steps', 'Conversation', 'Running now ignores steps a finished turn left marked running (issue #17)', '/?no-intro&clean&scene=orchestration&activity&stale-steps'),
  live('stoppable', 'Conversation', 'Stop a running turn'),
  demo('turn-quiet', 'Conversation', 'A turn with no word for minutes: the composer says so and Stop stays beside it', conversation + '&demo-live=stoppable&demo-quiet-turn'),
  live('streaming', 'Conversation', 'Stream a reply and finish'),
  live('approval', 'Approvals', 'Receive and answer a live approval'),
  live('restarting', 'Connection and service', 'Service restarting'),
  live('gave_up', 'Connection and service', 'Service gave up'),
  live('reconnect', 'Connection and service', 'Disconnect and come back online'),
  live('rate_limited', 'Conversation', 'Rate limited'),
  live('retrying', 'Conversation', 'Retrying'),
  ...['rate_limited', 'retrying', 'sleeping'].map((state): DemoEntry => ({
    id: 'companion-demo-' + state, area: 'Companion',
    label: { rate_limited: 'Rate limited', retrying: 'Retrying', sleeping: 'Sleeping' }[state] ?? state,
    url: conversation + '&companion&mode=home&view=chat&demo-live=' + state,
  })),
  live('paused', 'Conversation', 'Prompt queue paused'),
  { id: 'haze-frame-strain', area: 'Main shell', label: 'Settings while the window is struggling (solid glass)', url: '/?no-intro&clean&open=settings:General&frame-strain' },
  { id: 'first-run', area: 'First run and launch', label: 'First run in the app', url: '/?no-intro&demo-first-run' },
  demo('first-run-agent-install', 'First run and launch', 'Install a missing coding agent during first run', '/?no-intro&clean&demo-first-run&demo-first-install', [tap('button[aria-label="Install Codex"]')]),
  demo('first-run-agent-install-page', 'First run and launch', 'Open the official install page for a missing coding agent', '/?no-intro&clean&demo-first-run&demo-first-install', [tap('button[aria-label="Install Antigravity"]')]),
  { id: 'scan-error', area: 'First run and launch', label: 'Coding agent scan fails', url: '/?no-intro&demo-first-run&demo-scan-error', steps: [{ clickText: 'Scan again' }] },
  { id: 'search-results', area: 'Conversation', label: 'Message search results', url: '/?no-intro&clean&open=search', steps: [{ type: ['input[aria-label="Search message text"]', 'invoice'] }] },
  { id: 'health-checks', area: 'Health', label: 'Health check with a fix', url: '/?no-intro&clean&open=settings:Health' },
  { id: 'health-error', area: 'Health', label: 'Health check could not run', url: '/?no-intro&clean&open=settings:Health&demo-health=error' },
  { id: 'launch-in-app', area: 'First run and launch', label: 'Launch in the main window', url: '/' },
  { id: 'gallery', area: 'Gallery', label: 'Preview gallery', url: '/gallery.html' },
  { id: 'gallery-characters', area: 'Gallery', label: 'Character gallery', url: '/preview.html' },
  { id: 'workspace-shared', area: 'Session rail', label: 'Shared workspace', url: '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&open=inspector' },
  { id: 'workspace-error', area: 'Session rail', label: 'Workspace could not be read', url: '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&open=inspector&demo-rail-error=session.workspace' },
  { id: 'checkpoints', area: 'Session rail', label: 'File checkpoints', url: '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&open=inspector' },
  { id: 'checkpoints-error', area: 'Session rail', label: 'File checkpoints could not be read', url: '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&open=inspector&demo-rail-error=session.checkpoints' },
  { id: 'search-error', area: 'Conversation', label: 'Message search fails', url: '/?no-intro&clean&open=search&demo-search-error', steps: [{ type: ['input[aria-label="Search message text"]', 'invoice'] }] },
  { id: 'native-remote-off', area: 'Remote', label: 'Native remote setup', url: '/?no-intro&clean&open=settings:Remote&remote-method=native' },
  { id: 'native-remote-on', area: 'Remote', label: 'Native remote with devices', url: '/?no-intro&clean&open=settings:Remote&remote-method=native&remote=on&devices=3' },
  { id: 'agent-install', area: 'Coding agents', label: 'Install a coding agent (Codex, consent then progress)', url: settings('Providers', '&preset=agent-install'), steps: [{ click: 'button[aria-label="Update Codex"]' }, click('Update to 1.6.0')] },
  { id: 'agent-install-progress', area: 'Coding agents', label: 'Coding agent install downloading', url: settings('Providers', '&preset=agent-install-progress'), steps: [{ click: 'button[aria-label="Update Codex"]' }, { click: '.agent-install .primary-button' }] },
  { id: 'agent-install-failed', area: 'Coding agents', label: 'Coding agent install fails its checksum', url: settings('Providers', '&preset=agent-install-failed'), steps: [{ click: 'button[aria-label="Update Codex"]' }, { click: '.agent-install .primary-button' }] },
  { id: 'agent-install-damaged', area: 'Coding agents', label: "Retinue's copy of a coding agent is damaged", url: settings('Providers', '&preset=agent-install-damaged'), steps: [{ click: 'button[aria-label="Update Codex"]' }] },
  { id: 'agent-install-link', area: 'Coding agents', label: 'Coding agent with an install page only', url: settings('Providers', '&preset=agent-install'), steps: [{ click: 'button[aria-label="Install Grok Build"]' }] },
  fail(demo('agent-install-plan-error', 'Coding agents', 'Publisher release could not be read', settings('Providers'), [{ click: 'button[aria-label="Update Codex"]' }]), 'runtime.install.plan'),
  { id: 'agent-keep-up-to-date', area: 'Coding agents', label: 'Keep a coding agent up to date', url: settings('Providers', '&preset=agent-install'), steps: [{ click: 'button[aria-label="Update Codex"]' }, { click: 'button[aria-label="Keep Codex up to date"]' }] },
  { id: 'providers-off', area: 'Coding agents', label: 'Optional coding agents turned off', url: settings('Providers', '&providers-off') },
  { id: 'agent-update-adopt', area: 'Coding agents', label: 'Update your own copy of a coding agent', url: settings('Providers', '&preset=agent-install'), steps: [{ click: 'button[aria-label="Update Claude Code"]' }] },
  { id: 'agent-update-busy', area: 'Coding agents', label: 'Update waits for a running turn', url: settings('Providers', '&preset=agent-install&install-busy'), steps: [{ click: 'button[aria-label="Update Codex"]' }] },
  // In-app sign-in for Antigravity and Grok Build (owner, 3 December 2026).
  { id: 'signin-antigravity', area: 'Coding agents', label: 'Sign in to Antigravity in the app (paste the code)', url: settings('Agents', '&signin-agents'), steps: [{ click: '[data-provider="antigravity"] button:has(svg.lucide-log-in)' }] },
  { id: 'signin-grok', area: 'Coding agents', label: 'Sign in to Grok Build in the browser (the CLI opens it)', url: settings('Agents', '&signin-agents'), steps: [{ click: '[data-provider="grok"] button:has(svg.lucide-log-in)' }] },
  { id: 'signin-grok-code', area: 'Coding agents', label: 'Sign in to Grok Build with a device code', url: settings('Agents', '&signin-agents'), steps: [{ click: '[data-provider="grok"] .queue-link' }] },
  { id: 'signin-claude', area: 'Coding agents', label: 'Sign in to Claude Code in the app (no terminal)', url: settings('Agents', '&signin-cli'), steps: [{ click: '[data-provider="claude"] button:has(svg.lucide-log-in)' }] },
  { id: 'signin-claude-code', area: 'Coding agents', label: 'Claude Code sign-in: paste the code the page showed', url: settings('Agents', '&signin-cli'), steps: [{ click: '[data-provider="claude"] button:has(svg.lucide-log-in)' }, { click: '[data-provider="claude"] .queue-link' }] },
  { id: 'signin-codex', area: 'Coding agents', label: 'Sign in to Codex in the app (no terminal)', url: settings('Agents', '&signin-cli'), steps: [{ click: '[data-provider="codex"] button:has(svg.lucide-log-in)' }] },
  { id: 'signin-opencode-chatgpt', area: 'Coding agents', label: 'Sign in to OpenCode with ChatGPT', url: settings('Agents', '&signin-cli'), steps: [{ click: '[data-provider="opencode"] .provider-sign-in-actions .primary-button' }] },
  { id: 'signin-opencode-copilot', area: 'Coding agents', label: 'Sign in to OpenCode with GitHub Copilot (device code)', url: settings('Agents', '&signin-cli'), steps: [{ click: '[data-provider="opencode"] .provider-sign-in-actions .secondary-button' }] },
  { id: 'signin-account', area: 'Coding agents', label: 'Sign in a named Claude Code account in the app', url: settings('Accounts'), steps: [{ click: '.account-row .account-row-main .secondary-button' }, { click: '.account-sign-in.in-app button:has(svg.lucide-log-in)' }] },
  { id: 'signin-no-link', area: 'Coding agents', label: 'Sign-in gives no link', url: settings('Agents', '&signin-agents&signin=no-link'), steps: [{ click: 'button:has(svg.lucide-log-in)' }] },
  { id: 'signin-expired', area: 'Coding agents', label: 'Sign-in expired', url: settings('Agents', '&signin-agents&signin=expired'), steps: [{ click: 'button:has(svg.lucide-log-in)' }] },
  // The one update pill in the top bar (owner, 12 December 2026): the app, the
  // coding agents, or both, in one control and one popover. `?update=` seeds the
  // app phase and `?agent-updates=` the agents (preview/fixtureBridge.ts).
  { id: 'agent-updates-none', area: 'Updates', label: 'Coding-agent updates: none available', url: '/?no-intro&clean&agent-updates=none' },
  { id: 'agent-updates-one', area: 'Updates', label: 'Coding-agent updates: one update ready', url: '/?no-intro&clean&agent-updates=one', steps: [{ click: '[data-update-pill]' }] },
  { id: 'agent-updates-several', area: 'Updates', label: 'Coding-agent updates: several updates ready', url: '/?no-intro&clean&agent-updates=several', steps: [{ click: '[data-update-pill]' }] },
  { id: 'agent-updates-updating', area: 'Updates', label: 'Coding-agent updates: updating in progress', url: '/?no-intro&clean&agent-updates=updating', steps: [{ click: '[data-update-pill]' }, { click: '[data-cli-updates-all]' }] },
  { id: 'agent-updates-failed', area: 'Updates', label: 'Coding-agent updates: an update failed', url: '/?no-intro&clean&agent-updates=failed', steps: [{ click: '[data-update-pill]' }, { click: '[data-cli-updates-all]' }] },
  { id: 'agent-updates-blocked', area: 'Updates', label: 'Coding-agent updates: all blocked with reasons', url: '/?no-intro&clean&agent-updates=blocked', steps: [{ click: '[data-update-pill]' }] },
  { id: 'agent-updates-reasons', area: 'Updates', label: 'Coding-agent updates: ready, needs your OK, cannot update here, own site', url: '/?no-intro&clean&agent-updates=mixed', steps: [{ click: '[data-update-pill]' }] },
  { id: 'agent-updates-running', area: 'Updates', label: "Coding-agent update shows the installer's own progress line", url: '/?no-intro&clean&agent-updates=mixed', steps: [{ click: '[data-update-pill]' }, { click: '[data-cli-updates-all]' }] },
  { id: 'app-update-pill-ready', area: 'Updates', label: 'App update: the one pill says Update, and its popover offers Restart to update', url: '/?no-intro&clean&update=ready&agent-updates=none', steps: [{ click: '[data-update-pill]' }] },
  { id: 'app-update-pill-downloading', area: 'Updates', label: 'App update downloading: the pill shows the percentage and the popover the bar', url: '/?no-intro&clean&update=downloading&agent-updates=none', steps: [{ click: '[data-update-pill]' }] },
  { id: 'app-update-pill-installing', area: 'Updates', label: 'App update installing: the pill says Restarting', url: '/?no-intro&clean&update=installing&agent-updates=none', steps: [{ click: '[data-update-pill]' }] },
  { id: 'app-update-pill-error', area: 'Updates', label: 'App update failed: the pill says so and the popover offers Try again', url: '/?no-intro&clean&update=error&agent-updates=none', steps: [{ click: '[data-update-pill]' }] },
  { id: 'agent-and-app-updates', area: 'Updates', label: 'One pill: the app and coding agents together, with one count', url: '/?no-intro&clean&update=ready&agent-updates=several', steps: [{ click: '[data-update-pill]' }] },
  { id: 'agent-and-app-updating', area: 'Updates', label: 'One pill updating the app and the agents together', url: '/?no-intro&clean&update=downloading&agent-updates=updating', steps: [{ click: '[data-update-pill]' }, { click: '[data-cli-updates-all]' }] },
  { id: 'agent-and-app-blocked', area: 'Updates', label: 'App update ready while every agent is blocked, with the reasons', url: '/?no-intro&clean&update=ready&agent-updates=blocked', steps: [{ click: '[data-update-pill]' }] },
  // Installable themes and the modular look (owner, 10 December 2026).
  { id: 'theme-library-available', area: 'Appearance', label: 'Themes: Library (experiment) ready to install', url: settings('Appearance') },
  { id: 'theme-library-applied-light', area: 'Appearance', label: 'Library theme applied, light, with the animated banner', url: settings('Appearance', '&theme=light&theme-pack=library') },
  { id: 'theme-library-applied-dark', area: 'Appearance', label: 'Library theme applied, dark', url: settings('Appearance', '&theme=dark&theme-pack=library') },
  { id: 'theme-library-home', area: 'Appearance', label: 'Library theme on the main window', url: '/?no-intro&clean&theme-pack=library' },
  { id: 'theme-library-usage', area: 'Appearance', label: 'Usage page banner under the Library theme', url: '/?no-intro&clean&theme-pack=library&open=usage' },
  { id: 'theme-library-question', area: 'Appearance', label: 'A question under the Library theme: designme’s decision prompt, one at a time', url: '/?no-intro&clean&theme-pack=library&scene=question-single' },
  { id: 'theme-library-plan', area: 'Appearance', label: 'A live task list under the Library theme: designme’s step loader (open it for every step)', url: '/?no-intro&clean&theme-pack=library&session=session-codex&agent=agent-codex' },
  { id: 'theme-library-questions', area: 'Appearance', label: 'Several questions under the Library theme, with Skip and the summary', url: '/?no-intro&clean&theme-pack=library&scene=question-several' },
  { id: 'motion-fast', area: 'Appearance', label: 'Motion set to Fast', url: settings('Appearance', '&motion=fast') },
  { id: 'motion-reduced', area: 'Appearance', label: 'Motion set to Reduced', url: settings('Appearance', '&motion=reduced') },
  demo('fonts-open', 'Appearance', 'Font picker: Retinue fonts and installed fonts', settings('Appearance', '&demo-fonts=installed'), [tap('[aria-label^="Interface font"]')]),
  demo('fonts-no-results', 'Appearance', 'Font picker: no fonts match a search', settings('Appearance', '&demo-fonts=installed'), [tap('[aria-label^="Interface font"]'), { type: ['.font-search', 'missing font'] }]),
  demo('fonts-symbol', 'Appearance', 'Font picker: a symbol font shows its name in the UI font and a sample', settings('Appearance', '&demo-fonts=installed'), [tap('[aria-label^="Interface font"]'), { type: ['.font-search', 'wingdings'] }]),
  demo('fonts-unavailable', 'Appearance', 'Font picker: installed fonts are not available', settings('Appearance', '&demo-fonts=denied'), [tap('[aria-label^="Interface font"]')]),
  // Thinking loaders under the Library theme (owner, 11 December 2026): each pick, then both modes.
  ...THINKING_LOADER_IDS.map((id): DemoEntry => demo(`thinking-loader-${id}`, 'Appearance', `Thinking loader: ${THINKING_LOADER_LABELS[id]}`, `${conversation}&theme-pack=library&demo-live-status&scene=working&loader=${id}`)),
  demo('thinking-mode-follow', 'Appearance', 'Thinking loader follows the agent (a running command shows the bar cascade)', `${conversation}&theme-pack=library&demo-live-status&scene=working&thinking-mode=follow`),
  demo('thinking-mode-random', 'Appearance', 'Thinking loader picked per prompt, stable for the turn', `${conversation}&theme-pack=library&demo-live-status&scene=working&thinking-mode=random`),
  demo('thinking-mode-off', 'Appearance', 'Thinking loader off: the plain status mark', `${conversation}&theme-pack=library&demo-live-status&scene=working&thinking-mode=off`),
  ...ICON_PACKS.map(({ id, label }) => demo(`icons-${id}`, 'Appearance', `Icon pack: ${label}`, `${iconDemo}&icons=${id}`)),
  demo('icons-mixed', 'Appearance', 'Mixed icons: Tabler navigation and Kubai colour', `${iconDemo}&icons=kubai-color&icons-nav=tabler`),
  demo('icons-picker', 'Appearance', 'Icon pack picker with mixed navigation', settings('Appearance', '&accent=%235d56cc&icons=kubai-color&icons-nav=tabler'),
    [{ type: ['.settings-search input', 'Icon packs'] }, click('Icon packs')]),
  demo('icons-reduced-motion', 'Appearance', 'Kubai icons with motion reduced', `${iconDemo}&icons=kubai-color&motion=reduced`),
  fail(demo('icons-save-error', 'Appearance', 'Icon pack could not be saved', settings('Appearance', '&icons=lucide'),
    [tap('.icon-pack-choice[data-pack-choice="tabler"]')]), 'settings.set'),

  { id: 'app-update-card', area: 'Updates', label: 'Update card with formatted release notes', url: settings('Updates', '&updates=available&update=downloading') },
  // The in-app update dialog and what the next start says (3 December 2026).
  { id: 'app-update-dialog', area: 'Updates', label: 'Restart to update asks once in a dialog', url: '/?no-intro&clean&update=ready&agent-updates=none', steps: [{ click: '[data-update-pill]' }, { click: '[data-update-app-action]' }] },
  { id: 'app-update-dialog-running', area: 'Updates', label: 'The dialog shows the update running until Retinue closes', url: '/?no-intro&clean&update=ready&agent-updates=none&updates=available', steps: [{ click: '[data-update-pill]' }, { click: '[data-update-app-action]' }, { click: '[data-update-dialog-confirm]' }] },
  { id: 'app-update-outcome-updated', area: 'Updates', label: 'Updated to the new version, after the restart', url: '/?no-intro&clean&update-outcome=updated&agent-updates=none' },
  { id: 'app-update-outcome-incomplete', area: 'Updates', label: 'The update did not finish, after the restart', url: '/?no-intro&clean&update-outcome=incomplete&agent-updates=none' },
  // Merge card and auto-merge (3 December 2026).
  demo('merge-card', 'Conversation', 'Merge a finished task: branch to base, files with +/−, Show more', '/?no-intro&clean&scene=proposal-merge'),
  demo('merge-auto-confirm', 'Conversation', 'Turning on auto-merge asks for confirmation and says what it means', '/?no-intro&clean&scene=proposal-merge', [{ click: '[data-auto-merge]' }]),
  demo('merge-auto-on', 'Conversation', 'Merge card with auto-merge on for this repository', '/?no-intro&clean&scene=proposal-merge&automerge=on'),
  { id: 'import-projects', area: 'Import', label: 'Import: project cards and search', url: '/?no-intro&clean&open=import', steps: [{ click: '.import-conversations .blob-dialog-actions .primary-button' }] },
  { id: 'import-suggestions', area: 'Import', label: 'Import: who gets each conversation, before anything is written', url: '/?no-intro&clean&open=import&import-hire', steps: [{ click: '.import-conversations .blob-dialog-actions .primary-button' }, { type: ['input[aria-label="Search conversations"]', 'Install coding'] }, click('Choose all listed'), { click: '.import-conversations .blob-dialog-actions .primary-button' }, { click: '.import-conversations .blob-dialog-actions .primary-button' }] },
  { id: 'import-hire', area: 'Import', label: 'Import: hire an employee for a coding agent nobody uses', url: '/?no-intro&clean&open=import&import-hire', steps: [{ click: '.import-conversations .blob-dialog-actions .primary-button' }, { type: ['input[aria-label="Search conversations"]', 'Install coding'] }, click('Choose all listed'), { click: '.import-conversations .blob-dialog-actions .primary-button' }, { click: '.import-conversations .blob-dialog-actions .primary-button' }, click('Hire OpenCode helper')] },
  { id: 'pause-all', area: 'Conversation', label: 'Tray: Pause all agents asks first, then reports schedules and each cancellation', url: '/?no-intro&clean&busy&open=pause-all', steps: [click('Pause all')] },
  { id: 'queue-waiting-paused', area: 'Conversation', label: 'Messages waiting in a paused queue, shown on the employee and the conversation', url: '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&queue-paused' },
  { id: 'agents-providers-off', area: 'Coding agents', label: 'Agents page leaves out agents turned off in Providers', url: settings('Agents', '&providers-off') },
  { id: 'import-seen', area: 'Import', label: 'Import: a conversation that is already here', url: '/?no-intro&clean&open=import&import-seen', steps: [{ click: '.import-conversations .blob-dialog-actions .primary-button' }] },
  fail(demo('import-projects-error', 'Import', 'Import: conversations could not be listed', '/?no-intro&clean&open=import', [{ click: '.import-conversations .blob-dialog-actions .primary-button' }]), 'import.projects'),
  { id: 'imported-read-only', area: 'Import', label: 'Imported conversation, read only', url: '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&preset=imported' },
  { id: 'imported-carry-over', area: 'Import', label: 'Give an imported conversation to another employee', url: '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&preset=imported', steps: [click('Give this to another employee…')] },
  fail(demo('imported-continue-error', 'Import', 'Imported conversation could not be handed over', '/?no-intro&clean&idle&session=session-codex&agent=agent-codex&preset=imported', [click('Continue with Codex')]), 'import.continue'),
  { id: 'vault-list', area: 'Vault', label: 'Saved vault items', url: '/?no-intro&clean&open=settings:Vault' },
  { id: 'vault-empty', area: 'Vault', label: 'Empty vault', url: '/?no-intro&clean&open=settings:Vault&vault=empty' },
  { id: 'vault-request', area: 'Vault', label: 'Waiting vault use request', url: '/?no-intro&clean&session=session-codex&agent=agent-codex&vault=request' },
  { id: 'usage-limits', area: 'Usage and limits', label: 'Usage: Limits for all five agents and a named account, reading left', url: '/?no-intro&clean&open=usage&analytics=limits&usage-display=left' },
  { id: 'usage-limits-used', area: 'Usage and limits', label: 'Usage: Limits reading used', url: '/?no-intro&clean&open=usage&analytics=limits&usage-display=used' },
  { id: 'usage-limits-stale', area: 'Usage and limits', label: 'Usage: a stale reading keeps its last numbers', url: '/?no-intro&clean&open=usage&analytics=limits&quota-stale&usage-display=left' },
  { id: 'usage-limits-sidebar', area: 'Usage and limits', label: 'Usage panel: every limit, account and reset credit, reading left', url: '/?no-intro&clean&idle&usage-display=left', steps: [{ click: '.sidebar-usage' }] },
  { id: 'usage-limits-sidebar-used', area: 'Usage and limits', label: 'Usage panel: reading used', url: '/?no-intro&clean&idle&usage-display=used', steps: [{ click: '.sidebar-usage' }] },
  { id: 'usage-limits-read-off', area: 'Usage and limits', label: 'Usage: reading is off, with the switch in Settings', url: '/?no-intro&clean&open=usage&analytics=limits&quota-read-off' },
  { id: 'usage-limits-signed-out', area: 'Usage and limits', label: 'Usage: an agent is signed out', url: '/?no-intro&clean&open=usage&analytics=limits&quota-signed-out' },
  { id: 'usage-limits-unavailable', area: 'Usage and limits', label: 'Usage: a reading is unavailable, never 0%', url: '/?no-intro&clean&open=usage&analytics=limits&quota-unavailable' },
  { id: 'usage-limits-empty', area: 'Usage and limits', label: 'Usage: no readings at all', url: '/?no-intro&clean&open=usage&analytics=limits&no-quota' },
  { id: 'usage-reset-choices', area: 'Usage and limits', label: 'Reset credit: choose which one', url: '/?no-intro&clean&open=usage&analytics=limits', steps: [click('Use a reset')] },
  { id: 'usage-reset-card', area: 'Usage and limits', label: 'Reset credit: the owner card', url: '/?no-intro&clean&open=usage&analytics=limits', steps: [click('Use a reset'), click('Continue')] },
  { id: 'usage-reset-spent', area: 'Usage and limits', label: 'Reset credit: reset applied', url: '/?no-intro&clean&open=usage&analytics=limits&reset-outcome=reset', steps: [click('Use a reset'), click('Continue'), click('Approve and spend')] },
  { id: 'usage-reset-nothing', area: 'Usage and limits', label: 'Reset credit: nothing to reset', url: '/?no-intro&clean&open=usage&analytics=limits&reset-outcome=nothingToReset', steps: [click('Use a reset'), click('Continue'), click('Approve and spend')] },
  { id: 'usage-reset-denied', area: 'Usage and limits', label: 'Reset credit: denied, nothing spent', url: '/?no-intro&clean&open=usage&analytics=limits', steps: [click('Use a reset'), click('Continue'), click('Deny')] },
  fail(demo('usage-reset-error', 'Usage and limits', 'Reset credit: the provider could not be reached', '/?no-intro&clean&open=usage&analytics=limits', [click('Use a reset'), click('Continue')]), 'quota.consumeResetCredit', 'unavailable'),
  { id: 'usage-analytics-empty', area: 'Usage and limits', label: 'Usage analytics with no data', url: '/?no-intro&clean&open=usage&analytics=empty' },
  { id: 'usage-analytics-error', area: 'Usage and limits', label: 'Usage analytics could not load', url: '/?no-intro&clean&open=usage&analytics=error' },
  { id: 'project-start-suggestions', area: 'Conversation', label: 'Suggestions for a new project conversation', url: '/?no-intro&clean&scene=empty-conversation' },
  // The corner status card (lane G8 prototype, 11 December 2026). The card has no host screen yet: these entries open
  // `corner-status.html`, which draws it in every state and look so the owner can judge the cut before it is adopted.
  { id: 'corner-status-all', area: 'Corner status (prototype)', label: 'Corner card: every state, Haze dark', url: '/corner-status.html?state=all&style=haze&theme=dark' },
  { id: 'corner-status-working', area: 'Corner status (prototype)', label: 'Corner card: working', url: '/corner-status.html?state=working&style=haze&theme=dark' },
  { id: 'corner-status-waiting', area: 'Corner status (prototype)', label: 'Corner card: waiting for you', url: '/corner-status.html?state=waiting&style=haze&theme=dark' },
  { id: 'corner-status-done', area: 'Corner status (prototype)', label: 'Corner card: done', url: '/corner-status.html?state=done&style=haze&theme=dark' },
  { id: 'corner-status-error', area: 'Corner status (prototype)', label: 'Corner card: error', url: '/corner-status.html?state=error&style=haze&theme=dark' },
  { id: 'corner-status-light', area: 'Corner status (prototype)', label: 'Corner card: Haze light', url: '/corner-status.html?state=all&style=haze&theme=light' },
  { id: 'corner-status-stone', area: 'Corner status (prototype)', label: 'Corner card: Stone dark', url: '/corner-status.html?state=all&style=stone&theme=dark' },
  { id: 'corner-status-corners', area: 'Corner status (prototype)', label: 'Corner card: flat and round corners', url: '/corner-status.html?state=all&style=haze&theme=dark&corners=2' },
  { id: 'corner-status-fallback', area: 'Corner status (prototype)', label: 'Corner card: rounded fallback (no border-shape)', url: '/corner-status.html?state=all&style=haze&theme=dark&fallback' },
  ...errorCodes.map((errorCode): DemoEntry => ({ ...live(`error-${errorCode}`, 'Provider errors', errorCode), errorCode })),
  ...GROUPS.flatMap((group) => group.scenarios.map((scenario): DemoEntry => {
    const area = scenario.id === 'main-disconnected' ? 'Connection and service'
      : /[?&]open=schedules(?:&|$)/.test(scenario.url) ? 'Schedules and automations'
      : /[?&](?:open=usage|no-usage-bar|quota-error|no-quota)(?:&|$)/.test(scenario.url) ? 'Usage and limits'
      : /[?&]open=tasks(?:&|$)/.test(scenario.url) ? 'Tasks'
      : /[?&](?:remote=|open=settings:Remote)/.test(scenario.url) ? 'Remote'
      : areas[group.id] ?? group.title
    return {
      id: scenario.id, area, label: scenario.title,
      url: scenario.url.startsWith('/?') || scenario.url === '/'
        ? `${scenario.url}${scenario.url.includes('?') ? '&' : '?'}no-intro${scenario.raw ? '' : '&clean'}`
        : scenario.url,
      steps: scenario.steps,
    }
  })),
]

