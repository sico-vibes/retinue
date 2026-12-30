import { platform as hostPlatform } from '../transport/platform'
import { startAtLoginLabel } from './platformCopy'
// What the Settings search can find. Each entry points at a page and a row on it, which the sheet scrolls to and
// flashes; where the row is not showing (a switch above it is off) it lands on the group, so keep the `group` strings
// equal to the `SettingsGroup title` values.

export type SettingsPageName = 'General' | 'Appearance' | 'Chat' | 'Speech' | 'Keyboard' | 'Companion' | 'Agents' | 'Accounts' | 'Providers' | 'Manager' | 'Approvals' | 'Memory' | 'Skills' | 'Remote' | 'Machines' | 'Connections' | 'Computer' | 'Secrets' | 'Connectors' | 'Vault' | 'Channels' | 'Web' | 'Updates' | 'Backup' | 'Health' | 'Telemetry' | 'About'

/** The page list, for anything that has to validate an incoming page name. */
export const SETTINGS_PAGE_NAMES: readonly SettingsPageName[] = ['General', 'Appearance', 'Chat', 'Speech', 'Keyboard', 'Companion', 'Agents', 'Accounts', 'Providers', 'Manager', 'Approvals', 'Memory', 'Skills', 'Remote', 'Machines', 'Connections', 'Computer', 'Secrets', 'Connectors', 'Vault', 'Channels', 'Web', 'Updates', 'Backup', 'Health', 'Telemetry', 'About']

/**
 * The page out of an open-settings event payload (C13): a known page name, or
 * null when the payload carries none, so an unknown or absent value just opens
 * the sheet on its current page.
 */
export function settingsPageFromEvent(payload: unknown): SettingsPageName | null {
  return typeof payload === 'string' && (SETTINGS_PAGE_NAMES as readonly string[]).includes(payload) ? payload as SettingsPageName : null
}

export interface SettingsIndexEntry {
  page: SettingsPageName
  group: string
  /** The row's own name, exactly as the page shows it. */
  label: string
  /** Extra words people might type. */
  keywords: string
  /** The row's stable name: the daemon setting it writes, or, with `via`, a name of the same shape. On the page as `data-setting`. */
  key: string
  /** Set when the row writes no `settings.set` key: it goes through its own daemon method, stays in this window, or only shows something. */
  via?: 'method' | 'window' | 'view'
  /** The row that opens to show this one. */
  within?: string
}

// Rows are grouped by page, in the order the pages show them. This is the one list of settings: search reads it, a
// `SettingsRow` takes its `data-setting` from it, and settingsParity.test.ts holds it against the daemon's own list
// (crates/retinue-daemon/src/setting_catalog.rs), which is what agents read.
const ROWS = [
  { key: 'profile.picture', via: 'window', page: 'General', group: 'Your profile', label: 'Picture', keywords: 'profile picture photo avatar upload image me account' },
  { key: 'profile.name', page: 'General', group: 'Your profile', label: 'Name', keywords: 'profile name me account called' },
  // A getter: read on use, because `tauri.ts` imports this file before the platform module is ready.
  { key: 'window.startAtLogin', via: 'window', page: 'General', group: 'Startup', get label() { return startAtLoginLabel(hostPlatform().os) }, keywords: 'startup login autostart boot sign in' },
  { key: 'closeToTray', page: 'General', group: 'Startup', label: 'Close to tray', keywords: 'minimise background quit exit' },
  { key: 'notifications.enabled', page: 'General', group: 'Notifications', label: 'Notify when an employee finishes or needs approval', keywords: 'notifications alerts toast approval' },
  { key: 'experimental.approvalBadge', page: 'General', group: 'Notifications', label: 'Taskbar badge', keywords: 'taskbar tray windows waiting approval' },
  { key: 'concurrency.botsAtOnce', page: 'General', group: 'Work', label: 'Employees working at once', keywords: 'concurrency parallel limit queue waiting slots agents' },
  { key: 'power.keepAwake', page: 'General', group: 'Work', label: 'Keep this computer awake while employees work', keywords: 'sleep power idle' },
  { key: 'experimental.resumeAfterUsageLimits', page: 'General', group: 'Work', label: 'Resume after usage limits', keywords: 'quota reset continue limit' },
  { key: 'experimental.autoRetry', page: 'General', group: 'Work', label: 'Automatic retry', keywords: 'overloaded rate limit continue' },
  { key: 'retry.maxWaitSecs', page: 'General', group: 'Work', label: 'Longest retry delay', keywords: 'automatic retry wait hours' },
  { key: 'experimental.usageBar', page: 'General', group: 'Usage', label: 'Usage bar', keywords: 'quota plan limits bottom window' },
  { key: 'experimental.usageTips', page: 'General', group: 'Usage', label: 'Usage tips', keywords: 'quota limit notice' },
  { key: 'usage.readCliSignIns', page: 'General', group: 'Usage', label: 'Read sign-ins for usage', keywords: 'usage quota credentials claude opencode limits' },
  { key: 'editorExecutable', page: 'General', group: 'Editor', label: 'Editor executable', keywords: 'open files vscode notepad' },
  { key: 'editorArgs', page: 'General', group: 'Editor', label: 'Arguments', keywords: 'editor arguments json file project' },

  { key: 'appearance.theme', page: 'Appearance', group: 'Colour', label: 'Dark or light', keywords: 'theme dark light system mode night day' },
  { key: 'appearance.accent', page: 'Appearance', group: 'Colour', label: 'Accent', keywords: 'color colour highlight primary brand' },
  { key: 'appearance.style', page: 'Appearance', group: 'Look', label: 'Look', keywords: 'haze stone theme style characters' },
  { key: 'appearance.layout', page: 'Appearance', group: 'Look', label: 'Window layout', keywords: 'classic desk column sidebar now bar' },
  { key: 'window.workMode', via: 'window', page: 'Appearance', group: 'Look', label: 'Interface', keywords: 'interface mode employees professional tabs plain list orchestrator' },
  { key: 'appearance.themePack', page: 'Appearance', group: 'Themes', label: 'Themes', keywords: 'theme pack install midnight paper ember forest graphite lilac workspace library market json file' },
  { key: 'appearance.textSize', page: 'Appearance', group: 'Text and spacing', label: 'Text size', keywords: 'larger smaller zoom' },
  { key: 'appearance.density', page: 'Appearance', group: 'Text and spacing', label: 'Density', keywords: 'compact roomy spacing rows' },
  { key: 'appearance.font', page: 'Appearance', group: 'Text and spacing', label: 'Interface font', keywords: 'font typeface sans pixel display' },
  { key: 'appearance.headingFont', page: 'Appearance', group: 'Text and spacing', label: 'Heading font', keywords: 'font typeface titles pair' },
  { key: 'appearance.monoFont', page: 'Appearance', group: 'Text and spacing', label: 'Code font', keywords: 'mono monospace font editor code' },
  { key: 'experimental.runtimeLogos', page: 'Appearance', group: 'Employee list', label: 'Coding agent logos', keywords: 'claude codex opencode logo sidebar header runtime' },
  { key: 'experimental.sidebarModel', page: 'Appearance', group: 'Employee list', label: 'Model and effort under the name', keywords: 'sidebar subtitle model effort' },
  { key: 'window.haze', via: 'window', page: 'Appearance', group: 'More', label: 'Haze background', keywords: 'haze opacity strength shade colour mist transparent see through' },
  { key: 'window.haze.opacity', via: 'window', within: 'window.haze', page: 'Appearance', group: 'More', label: 'Background opacity', keywords: 'haze transparent see through desktop' },
  { key: 'window.haze.strength', via: 'window', within: 'window.haze', page: 'Appearance', group: 'More', label: 'Haze strength', keywords: 'mist colour vivid plain' },
  { key: 'window.haze.shade', via: 'window', within: 'window.haze', page: 'Appearance', group: 'More', label: 'Shade', keywords: 'haze darker calm panels' },
  { key: 'window.haze.tint', via: 'window', within: 'window.haze', page: 'Appearance', group: 'More', label: 'Haze colour', keywords: 'mist tint accent color' },
  { key: 'appearance.corners', page: 'Appearance', group: 'More', label: 'Corners', keywords: 'corner radius round soft sharp flat square' },
  { key: 'appearance.iconPack', page: 'Appearance', group: 'More', label: 'Icons', keywords: 'icon packs kubai lucide phosphor tabler iconoir hugeicons mixed navigation sidebar animated multicolour colour color' },
  { key: 'appearance.iconPackNav', within: 'appearance.iconPack', page: 'Appearance', group: 'More', label: 'Mix packs', keywords: 'icons navigation sidebar separate pack' },
  { key: 'appearance.iconColor', within: 'appearance.iconPack', page: 'Appearance', group: 'More', label: 'Kubai colour', keywords: 'icons multicolour accent text colour ink' },
  { key: 'window.chatBackground', via: 'window', page: 'Appearance', group: 'More', label: 'Chat background', keywords: 'image picture wallpaper dither ascii halftone scanlines haze effect' },
  { key: 'window.chatBackground.matchColors', via: 'window', within: 'window.chatBackground', page: 'Appearance', group: 'More', label: 'Match colours to the picture', keywords: 'chat background palette mist accent' },
  { key: 'window.chatBackground.effect', via: 'window', within: 'window.chatBackground', page: 'Appearance', group: 'More', label: 'Effect', keywords: 'chat background dither ascii halftone scanlines haze' },
  { key: 'window.chatBackground.scope', via: 'window', within: 'window.chatBackground', page: 'Appearance', group: 'More', label: 'Show on', keywords: 'chat background empty all conversations' },
  { key: 'window.chatBackground.emptyOpacity', via: 'window', within: 'window.chatBackground', page: 'Appearance', group: 'More', label: 'Empty chat visibility', keywords: 'chat background opacity' },
  { key: 'window.chatBackground.sessionOpacity', via: 'window', within: 'window.chatBackground', page: 'Appearance', group: 'More', label: 'Conversation visibility', keywords: 'chat background opacity' },
  { key: 'appearance.motion', page: 'Appearance', group: 'More', label: 'Motion', keywords: 'animations speed reduced slow fast movement' },
  { key: 'appearance.thinkingLoaders', page: 'Appearance', group: 'More', label: 'Thinking indicator', keywords: 'loader spinner random pool working mark' },

  { key: 'appearance.thinkingLoaderPool', within: 'appearance.thinkingLoaders', page: 'Appearance', group: 'More', label: 'Loaders the random choice uses', keywords: 'thinking indicator loader pool' },

  { key: 'companion.visible', via: 'window', page: 'Companion', group: 'Window', label: 'Show companion', keywords: 'floating avatar desktop' },
  { key: 'companion.openAtStartup', page: 'Companion', group: 'Window', label: 'Open the companion when Retinue starts', keywords: 'floating avatar desktop startup' },
  { key: 'companion.hotkey', page: 'Companion', group: 'Window', label: 'Show/hide with Ctrl+Alt+B', keywords: 'show or hide shortcut hotkey keyboard ctrl alt' },
  { key: 'companion.monitor', via: 'window', page: 'Companion', group: 'Position', label: 'Display', keywords: 'companion monitor screen' },
  { key: 'companion.startPosition', page: 'Companion', group: 'Position', label: 'Start position', keywords: 'companion place corner bottom centre' },
  { key: 'companion.resetPosition', via: 'view', page: 'Companion', group: 'Position', label: 'Reset position', keywords: 'companion move place edge corner screen' },
  { key: 'companion.soundsEnabled', page: 'Companion', group: 'Attention', label: 'Sounds', keywords: 'audio cues mute quiet' },
  { key: 'companion.soundVolume', page: 'Companion', group: 'Attention', label: 'Volume', keywords: 'sounds audio loud quiet' },
  { key: 'companion.focusMode', page: 'Companion', group: 'Attention', label: 'Focus mode', keywords: 'quiet peek interrupt concentrate' },
  { key: 'outside.watch', via: 'method', page: 'Companion', group: 'Attention', label: 'Watch Claude Code outside Retinue', keywords: 'terminal hooks outside sessions editor cli' },

  { key: 'shortcuts.sendAndNext', via: 'view', page: 'Keyboard', group: 'Composer', label: 'Send and open the next waiting chat', keywords: 'send and next approval question waiting ctrl enter cmd' },
  { key: 'experimental.shortcuts', page: 'Keyboard', group: 'Keyboard shortcuts', label: 'Shortcut list', keywords: 'keyboard shortcuts ctrl slash sheet' },
  { key: 'shortcuts.bindings', page: 'Keyboard', group: 'Keyboard shortcuts', label: 'Keyboard shortcuts', keywords: 'keybinding keys hotkey rebind quick switcher terminal' },

  { key: 'speech.enabled', page: 'Speech', group: 'Microphone', label: 'Dictation', keywords: 'microphone voice talk' },
  { key: 'speech.shortcut', via: 'view', page: 'Speech', group: 'Microphone', label: 'Keyboard shortcut', keywords: 'dictation ctrl e keys' },
  { key: 'speech.engine', page: 'Speech', group: 'Microphone', label: 'Transcription engine', keywords: 'cloud on device local' },
  { key: 'speech.model', page: 'Speech', group: 'Speech model', label: 'Speech model', keywords: 'download size language parakeet whistle' },

  { key: 'composer.sendShortcut', page: 'Chat', group: 'Sending', label: 'Send a message with', keywords: 'enter ctrl shift send shortcut new line composer' },
  { key: 'composer.busySendMode', page: 'Chat', group: 'Sending', label: 'When you send while an employee is working', keywords: 'steer queue message enter keyboard busy send' },
  { key: 'queue.staleDiscard.enabled', page: 'Chat', group: 'Sending', label: 'Discard queued messages that wait too long', keywords: 'queue stale old expire remove' },
  { key: 'queue.staleDiscard.afterHours', page: 'Chat', group: 'Sending', label: 'Discard them after', keywords: 'queue stale hours days' },
  { key: 'exec_gate.codex.steer', page: 'Chat', group: 'Steering', label: 'Steer a running Codex turn', keywords: 'steer codex running' },
  { key: 'exec_gate.claude.steer', page: 'Chat', group: 'Steering', label: 'Steer a running Claude Code turn', keywords: 'steer claude running send now' },
  { key: 'exec_gate.opencode.steer', page: 'Chat', group: 'Steering', label: 'Steer a running OpenCode turn', keywords: 'steer opencode running send now' },
  { key: 'chat.followUpSuggestions', page: 'Chat', group: 'Conversations', label: 'Show follow-up suggestions', keywords: 'next prompt ghost text tab draft' },
  { key: 'chat.showThinking', page: 'Chat', group: 'Conversations', label: "Show the model's thinking", keywords: 'reasoning thoughts brain line' },
  { key: 'experimental.activityDetails', page: 'Chat', group: 'Conversations', label: 'Agent activity', keywords: 'steps commands files diffs tools' },
  { key: 'experimental.messageActions', page: 'Chat', group: 'Conversations', label: 'Message actions', keywords: 'react reply copy message' },
  { key: 'experimental.changeReview', page: 'Chat', group: 'Conversations', label: 'Change review', keywords: 'diff keep revert files changed' },
  { key: 'experimental.autoTitles', page: 'Chat', group: 'Conversations', label: 'Automatic titles', keywords: 'name conversation first prompt' },
  { key: 'experimental.search', page: 'Chat', group: 'Conversations', label: 'Search all conversations', keywords: 'find messages history' },
  { key: 'experimental.undo', page: 'Chat', group: 'Conversations', label: 'Undo', keywords: 'archive delete eight seconds restore' },
  { key: 'settled.autoDelete.enabled', page: 'Chat', group: 'Settled chats', label: 'Delete settled chats after a while', keywords: 'settled clean up old remove automatic' },
  { key: 'settled.autoDelete.afterHours', page: 'Chat', group: 'Settled chats', label: 'Delete them after', keywords: 'settled hours days weeks' },
  { key: 'storage.toolOutputDays', page: 'Chat', group: 'Storage', label: 'Clear old step output', keywords: 'storage disk space database size clean up commands tools logs' },
  { key: 'experimental.sessionAwareness', page: 'Chat', group: 'What an employee reads first', label: 'Who else is working', keywords: 'aware other sessions devices computers linked online note' },
  { key: 'prompts.contextFirst', page: 'Chat', group: 'What an employee reads first', label: 'Context before your message', keywords: 'prompt order context first instructions compare' },

  { key: 'manager.profile', via: 'method', page: 'Manager', group: 'Profile', label: 'CEO', keywords: 'chief of staff model personality name look manager leader' },
  { key: 'delegation.paused', page: 'Manager', group: 'Hand-offs', label: 'Pause new hand-offs', keywords: 'manager delegate assign teammate pause stop new work' },
  { key: 'manager.schedules', via: 'view', page: 'Manager', group: 'Schedules', label: 'Schedules', keywords: 'automations repeat next run routine' },
  { key: 'manager.facts', via: 'method', page: 'Manager', group: 'What it knows about you', label: 'What the CEO knows', keywords: 'profile preferences facts lock learned' },
  { key: 'manager.playbook', via: 'method', page: 'Manager', group: 'Playbook', label: 'CEO playbook', keywords: 'interview plan team guide history restore' },

  { key: 'runtimes', via: 'view', page: 'Agents', group: 'Coding agents', label: 'Coding agents', keywords: 'claude codex opencode grok antigravity runtime scan sign in install update version' },
  { key: 'accounts', via: 'method', within: 'runtimes', page: 'Agents', group: 'Coding agents', label: 'Accounts', keywords: 'add an account sign in login several second work personal claude codex opencode' },
  { key: 'models.hidden', within: 'runtimes', page: 'Agents', group: 'Coding agents', label: 'Model visibility', keywords: 'hide models model list show enable disable filter' },
  { key: 'models.custom', via: 'method', within: 'runtimes', page: 'Agents', group: 'Coding agents', label: 'Custom models', keywords: 'model id effort catalog not listed' },
  { key: 'runtimes.disabled', within: 'runtimes', page: 'Agents', group: 'Coding agents', label: 'Use this coding agent', keywords: 'provider providers turn on off optional grok antigravity disable' },
  { key: 'claude.enableWorkflows', page: 'Agents', group: 'Claude Code', label: 'Dynamic workflows and Ultracode', keywords: 'effort claude workflow ultracode' },
  { key: 'launchers', via: 'method', page: 'Agents', group: 'Custom launchers', label: 'Custom launchers', keywords: 'profile command arguments executable' },

  { key: 'experimental.memory', page: 'Memory', group: 'Memory', label: 'Let employees use memory', keywords: 'remember notes shared recall facts' },
  { key: 'memory.sharedAgentWrites', page: 'Memory', group: 'Memory', label: 'Let employees suggest shared notes', keywords: 'memory shared everyone project approve' },
  { key: 'profile.about', page: 'Memory', group: 'About you', label: 'About you', keywords: 'memory profile preferences note every employee reads' },
  { key: 'skills.enabled', page: 'Skills', group: 'Skills', label: 'Let employees use skills', keywords: 'skill pool shared instructions scripts skill.md' },
  { key: 'skills.import', via: 'method', page: 'Skills', group: 'Import skills', label: 'Copy skills into Retinue', keywords: 'import claude codex opencode folder copy add' },

  { key: 'remote.enabled', via: 'method', page: 'Remote', group: 'Turn on', label: 'Allow remote devices', keywords: 'phone browser pwa relay outside away mobile android iphone' },
  { key: 'remote.pair', via: 'method', page: 'Remote', group: 'Add a device', label: 'Pair a device', keywords: 'qr code scan phone tablet connect' },
  { key: 'remote.devices', via: 'method', page: 'Remote', group: 'Devices', label: 'Devices', keywords: 'paired phones tablets browsers list remove revoke tier' },
  { key: 'remote.push', via: 'method', page: 'Remote', group: 'Phone notifications', label: 'Tell my phone when an employee needs me', keywords: 'push notice alert mobile' },
  { key: 'remote.approvals', via: 'method', page: 'Remote', group: 'Safety', label: 'Approve requests from remote devices', keywords: 'permission approval remote security' },
  { key: 'remote.idleRemoval', via: 'method', page: 'Remote', group: 'Safety', label: 'Remove devices that go quiet', keywords: 'idle expire sign out days' },
  { key: 'remote.quietHours', via: 'method', page: 'Remote', group: 'Safety', label: 'Quiet hours', keywords: 'night read only send schedule' },
  { key: 'remote.activity', via: 'view', page: 'Remote', group: 'Recent activity', label: 'Recent activity', keywords: 'log connections pairings approvals denied history' },
  { key: 'machine.name', via: 'method', page: 'Machines', group: 'This machine', label: "This machine's name", keywords: 'computer laptop rename' },
  { key: 'projects.devices.enabled', page: 'Machines', group: 'Projects from your other devices', label: 'Let them start projects here', keywords: 'phone laptop vps clone folder remote project base folder' },
  { key: 'projects.devices.folder', page: 'Machines', group: 'Projects from your other devices', label: 'Folder they may use', keywords: 'projects base folder devices clone' },
  { key: 'machine.link', via: 'method', page: 'Machines', group: 'Other machines', label: 'Link a machine', keywords: 'computer laptop second pair take over handoff move' },
  { key: 'web.enabled', via: 'method', page: 'Web', group: 'Retinue Web', label: 'Use Retinue in a browser', keywords: 'retinue web localhost tab open in browser sign in link' },
  { key: 'web.port', via: 'method', page: 'Web', group: 'Retinue Web', label: 'Port', keywords: 'web address localhost 127.0.0.1' },
  { key: 'web.open', via: 'method', page: 'Web', group: 'Retinue Web', label: 'Open in browser', keywords: 'web sign in link once' },
  { key: 'web.sessions', via: 'method', page: 'Web', group: 'Signed-in browsers', label: 'Signed-in browsers', keywords: 'web browser session sign out revoke' },
  { key: 'channel.telegram', via: 'method', page: 'Channels', group: 'Telegram', label: 'Telegram', keywords: 'chat app phone message ceo bot botfather' },
  { key: 'channel.whatsapp', via: 'method', page: 'Channels', group: 'WhatsApp', label: 'WhatsApp', keywords: 'chat app phone message ceo qr business api' },
  { key: 'channel.approvals', via: 'method', page: 'Channels', group: 'Telegram', label: 'Approval buttons', keywords: 'chat app allow deny telegram whatsapp' },
  { key: 'connectors', via: 'method', page: 'Connectors', group: 'Connected', label: 'Connectors', keywords: 'mcp server app integration linear notion github sentry stripe supabase tools' },
  { key: 'external.enabled', via: 'method', page: 'Connections', group: 'Access', label: 'Let outside sessions use Retinue', keywords: 'mcp claude code connect terminal outside session external tools delegate' },
  { key: 'external.tier', via: 'method', page: 'Connections', group: 'Access', label: 'What they may do', keywords: 'mcp level view chat operator access' },
  { key: 'external.ownerLevel', via: 'method', page: 'Connections', group: 'Access', label: 'Let them run the whole app', keywords: 'mcp owner level everything' },
  { key: 'mcp.allowDeletionWithoutAsking', page: 'Connections', group: 'Access', label: 'Allow permanent deletion without asking', keywords: 'mcp delete for good card' },
  { key: 'external.fullAccess', via: 'method', page: 'Connections', group: 'Access', label: 'Let them give employees Full access', keywords: 'mcp bypass approvals' },
  { key: 'external.paused', via: 'method', page: 'Connections', group: 'Access', label: 'Pause outside agents', keywords: 'mcp stop hold agents claude code codex read only' },
  { key: 'external.lastUsed', via: 'view', page: 'Connections', group: 'Access', label: 'Last used', keywords: 'mcp when client' },
  { key: 'external.rotate', via: 'method', page: 'Connections', group: 'Access', label: 'Reset access', keywords: 'mcp key token rotate revoke' },
  { key: 'external.clients', via: 'method', page: 'Connections', group: 'Coding agents', label: 'Connect your coding agents', keywords: 'mcp claude code codex opencode coding agents add connect' },
  { key: 'external.activity', via: 'view', page: 'Connections', group: 'Agent activity', label: 'Agent activity', keywords: 'mcp calls list history audit what did they do usage' },
  { key: 'external.command', via: 'view', page: 'Connections', group: 'Other apps', label: 'Connect another app', keywords: 'mcp command claude mcp add copy' },
  { key: 'external.webhook.enabled', via: 'method', page: 'Connections', group: 'Send task lists to a dashboard', label: 'Send task-list changes', keywords: 'webhook post dashboard todo https' },
  { key: 'external.webhook.url', via: 'method', page: 'Connections', group: 'Send task lists to a dashboard', label: 'Address', keywords: 'webhook url https dashboard' },
  { key: 'external.webhook.token', via: 'method', page: 'Connections', group: 'Send task lists to a dashboard', label: 'Bearer token', keywords: 'webhook authorization secret' },
  { key: 'external.webhook.last', via: 'view', page: 'Connections', group: 'Send task lists to a dashboard', label: 'Last delivery', keywords: 'webhook failed delivered' },
  { key: 'computer.link', via: 'method', page: 'Computer', group: 'Link a computer', label: 'Link a computer on your server', keywords: 'vps server harbor remote desktop cloud machine token address browser computer use' },
  { key: 'computer.employees', via: 'method', page: 'Computer', group: 'Employees', label: 'Let employees use this computer', keywords: 'vps server tools mcp exec commands browser automation' },
  { key: 'computer.routines', via: 'method', page: 'Computer', group: 'Routines', label: 'Routines', keywords: 'cron schedule vps server run now' },
  { key: 'experimental.ownerComputer', page: 'Computer', group: 'This computer', label: 'Let employees control this computer', keywords: 'screen mouse keyboard desktop control own pc' },

  { key: 'permissions.default_mode', page: 'Approvals', group: 'Defaults', label: 'Default approval', keywords: 'default approval mode permissions ask auto bypass full access accept edits' },
  { key: 'experimental.botLock', page: 'Approvals', group: 'Defaults', label: 'Lock an employee', keywords: 'lock unlock freeze settings badge' },
  { key: 'approval.rules', via: 'method', page: 'Approvals', group: 'Always allowed', label: 'Always allowed', keywords: 'approvals permissions always allow rules remembered trust remove' },
  { key: 'vault.items', via: 'method', page: 'Vault', group: 'Items', label: 'Vault', keywords: 'password login card credit card api key note authenticator 2fa totp fill' },
  { key: 'vault.activity', via: 'view', page: 'Vault', group: 'Recent activity', label: 'Vault activity', keywords: 'audit history used revealed' },
  { key: 'secrets', via: 'method', page: 'Secrets', group: 'Saved', label: 'Secrets', keywords: 'environment token key credential manager password' },
  { key: 'telemetry.enabled', via: 'method', page: 'Telemetry', group: 'Usage data', label: 'Send anonymous usage data', keywords: 'telemetry privacy analytics opt in share counts' },
  { key: 'telemetry.installId', via: 'method', page: 'Telemetry', group: 'Usage data', label: 'Install id', keywords: 'telemetry uuid reset identity' },
  { key: 'telemetry.queue', via: 'view', page: 'Telemetry', group: 'Usage data', label: 'Queue', keywords: 'telemetry waiting events batch' },
  { key: 'telemetry.events', via: 'view', page: 'Telemetry', group: 'Usage data', label: 'Exactly what would be sent', keywords: 'telemetry queue events clear see' },
  { key: 'telemetry.clear', via: 'method', page: 'Telemetry', group: 'Usage data', label: 'Clear the queue', keywords: 'telemetry remove waiting events' },

  { key: 'updates.version', via: 'method', page: 'Updates', group: 'Updates', label: 'Updates and version', keywords: 'release check upgrade about' },
  { key: 'updates.channel', via: 'method', page: 'Updates', group: 'Updates', label: 'Channel', keywords: 'updates beta stable release' },
  { key: 'updates.autoDownload', via: 'method', page: 'Updates', group: 'Updates', label: 'Download updates automatically', keywords: 'updates background automatic' },
  { key: 'backup.export', via: 'method', page: 'Backup', group: 'Export', label: 'Export a backup', keywords: 'save file employees memory skills schedules automations settings' },
  { key: 'backup.restore', via: 'method', page: 'Backup', group: 'Restore', label: 'Restore a backup', keywords: 'import load file recover move computer' },
  { key: 'health.check', via: 'method', page: 'Health', group: 'Health check', label: 'Health check', keywords: 'doctor diagnose repair fix broken sign in login database hook problems' },
  { key: 'health.report', via: 'method', page: 'Health', group: 'Something still wrong?', label: 'Report a problem', keywords: 'github issue bug wrong help' },
  { key: 'health.setup', via: 'view', page: 'Health', group: 'Support', label: 'Run setup again', keywords: 'welcome onboarding first run' },
  { key: 'health.diagnostics', via: 'method', page: 'Health', group: 'Support', label: 'Export diagnostics', keywords: 'logs report problem support zip upload debug' },
  { key: 'about', via: 'view', page: 'About', group: 'Retinue', label: 'About Retinue', keywords: 'version release notes licence license github source report problem' },
] as const satisfies readonly SettingsIndexEntry[]

/** The name of a row that is in the list: a row with any other name does not compile. */
export type SettingKey = typeof ROWS[number]['key']
export const SETTINGS_INDEX: readonly SettingsIndexEntry[] = ROWS

const BY_KEY = new Map(SETTINGS_INDEX.map((entry) => [entry.key, entry]))
export function settingEntry(key: SettingKey): SettingsIndexEntry { return BY_KEY.get(key)! }

/** Accounts and Providers were pages of their own until 22 December 2026; both are part of Coding agents now. */
export function canonicalSettingsPage(page: SettingsPageName): SettingsPageName {
  return page === 'Accounts' || page === 'Providers' ? 'Agents' : page
}

/** Case-insensitive, every word must match the label, group or keywords; label hits rank first. */
export function searchSettings(query: string, entries: readonly SettingsIndexEntry[] = SETTINGS_INDEX, limit = 8): SettingsIndexEntry[] {
  const words = query.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean)
  if (!words.length) return []
  const scored = entries.flatMap((entry, index) => {
    const label = entry.label.toLocaleLowerCase()
    const rest = `${entry.group} ${entry.page} ${entry.keywords}`.toLocaleLowerCase()
    if (!words.every((word) => label.includes(word) || rest.includes(word))) return []
    const labelHits = words.filter((word) => label.includes(word)).length
    const startsLabel = label.startsWith(words[0]!) ? 0 : 1
    return [{ entry, index, score: (words.length - labelHits) * 2 + startsLabel }]
  })
  return scored.sort((a, b) => a.score - b.score || a.index - b.index).slice(0, limit).map(({ entry }) => entry)
}

/** The parts of `text` that matched, for the search list to set in a heavier weight. */
export function matchedParts(text: string, query: string): Array<{ text: string; hit: boolean }> {
  const words = [...new Set(query.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean))].sort((a, b) => b.length - a.length)
  if (!words.length) return [{ text, hit: false }]
  const pattern = new RegExp(`(${words.map((word) => word.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|')})`, 'ig')
  return text.split(pattern).filter(Boolean).map((part) => ({ text: part, hit: words.includes(part.toLocaleLowerCase()) }))
}
