// The banner that heads each settings page while an installed theme is on (owner, 10 December 2026: "create more banners
// of that style for more pages or more sections that require it"; 13 December 2026: "add that banner for all the tabs …
// and relevant animation"). One drawing per page, about what the page does. The banner's words carry the page's
// introduction, so the intro line right under it is hidden (flairBanner.css) and nothing is said twice, except where the
// intro holds something the banner cannot (the secret store this system uses, which Retinue Web this is): those keep it.
// Appearance draws its own.
import type { ComponentType } from 'react'
import type { FlairArtName } from './flairArt'
import type { BannerTone } from './kits/designme/banner/Banner'

type PageBanner = { drawing: FlairArtName; tone: BannerTone; eyebrow: string; title: string; description: string; keepIntro?: boolean }

export const PAGE_BANNERS: Partial<Record<string, PageBanner>> = {
  General: { drawing: 'sliders', tone: 'blue', eyebrow: 'General', title: 'How Retinue behaves', description: 'Startup, notifications and the everyday defaults for your team.' },
  Companion: { drawing: 'island', tone: 'violet', eyebrow: 'Companion', title: 'Your team, one glance away', description: 'The floating island shows who is working and lets you reply without opening the window.' },
  Keyboard: { drawing: 'keys', tone: 'green', eyebrow: 'Keyboard', title: 'Every action, a key away', description: 'Change any shortcut by pressing the new keys. Backspace clears one, Esc cancels.' },
  Speech: { drawing: 'wave', tone: 'violet', eyebrow: 'Dictation', title: 'Talk instead of typing', description: 'Speech becomes text on this computer first, and in the cloud only if you choose it.' },
  Chat: { drawing: 'bubbles', tone: 'blue', eyebrow: 'Messages', title: 'How conversations read', description: 'How replies, tool steps and thinking appear while your team works.' },
  Agents: { drawing: 'terminals', tone: 'green', eyebrow: 'Coding agents', title: 'The engines your team runs on', description: 'Claude Code, Codex, OpenCode, Antigravity and Grok Build, each signed in with its own login.' },
  Accounts: { drawing: 'profiles', tone: 'amber', eyebrow: 'Accounts', title: 'A different sign-in for some of your team', description: 'Add another sign-in, then choose it in an employee’s settings. Retinue never handles a token.' },
  Providers: { drawing: 'layers', tone: 'blue', eyebrow: 'Providers', title: 'The plans behind each agent', description: 'Which plan or provider each coding agent uses, and what it allows.' },
  Memory: { drawing: 'notes', tone: 'amber', eyebrow: 'Memory', title: 'Notes that carry over', description: 'Short notes your team recalls later. Shared notes wait for your approval, so keep passwords and keys out of them.' },
  Skills: { drawing: 'books', tone: 'blue', eyebrow: 'Skills', title: 'Know-how, ready when a task needs it', description: 'Instructions your team loads only when a task matches, so every turn stays short.' },
  Remote: { drawing: 'devices', tone: 'blue', eyebrow: 'Remote access', title: 'Your team, from your phone', description: 'Pair a device, choose what it may do, and approve every new one here first.' },
  Machines: { drawing: 'servers', tone: 'green', eyebrow: 'Machines', title: 'One team across your computers', description: 'See what your team is doing on your other computers, and take a conversation over.' },
  Web: { drawing: 'browser', tone: 'violet', eyebrow: 'Retinue Web', title: 'The same window, in your browser', description: 'Only on this computer, and only while the Retinue app is running.', keepIntro: true },
  Channels: { drawing: 'channels', tone: 'green', eyebrow: 'Chat apps', title: 'Message your CEO from your phone', description: 'Only you can pair, and only your CEO answers. Your messages and its replies pass through Telegram or Meta.' },
  Connectors: { drawing: 'hub', tone: 'violet', eyebrow: 'Connectors', title: 'Your apps, in reach', description: 'Linear, Notion, GitHub and more. Retinue keeps the tokens and makes the calls, and you choose which tools ask first.' },
  Connections: { drawing: 'links', tone: 'blue', eyebrow: 'Retinue MCP', title: 'Your coding agents, working with your team', description: 'Claude Code, Codex and others reach your employees through Retinue’s own key, never your sign-ins.' },
  Computer: { drawing: 'monitor', tone: 'green', eyebrow: 'Computer use', title: 'A computer that keeps working', description: 'A computer on your own server for browser work, long jobs and routines. It keeps running when this PC is off.' },
  Approvals: { drawing: 'gate', tone: 'amber', eyebrow: 'Approvals', title: 'Nothing passes without your say', description: 'Choose what your team may do on its own and what waits for you.' },
  Vault: { drawing: 'safe', tone: 'amber', eyebrow: 'Vault', title: 'Used, never seen', description: 'Logins, cards and keys your team uses without seeing them: you approve, and Retinue types the value in.' },
  Secrets: { drawing: 'lock', tone: 'amber', eyebrow: 'Secrets', title: 'Keys your team can use', description: 'Environment values handed to the employees you choose.', keepIntro: true },
  Telemetry: { drawing: 'signal', tone: 'violet', eyebrow: 'Experiment', title: 'Usage data, only if you say so', description: 'Experimental, to help debug Retinue during development. Off unless you turn it on, it never sends message text, prompts, file paths or names, and it will be removed before the official release.' },
  Updates: { drawing: 'upgrade', tone: 'blue', eyebrow: 'Updates', title: 'Always on the newest Retinue', description: 'Choose a channel, check now, and restart when an update is ready.' },
  Backup: { drawing: 'archive', tone: 'green', eyebrow: 'Backup', title: 'Your team, in one file', description: 'Your employees and settings. Conversations, projects and sign-ins aren’t included.' },
  Health: { drawing: 'pulse', tone: 'green', eyebrow: 'Health check', title: 'Is everything running?', description: 'Checks that each part of Retinue is working, and says what to fix when one is not.' },
  Manager: { drawing: 'org', tone: 'violet', eyebrow: 'CEO', title: 'The one who runs the team', description: 'How your CEO plans, hands out work and reports back.' },
  About: { drawing: 'tile', tone: 'blue', eyebrow: 'About', title: 'Retinue', description: 'Your coding agents, as a team.' },
}

/** Whether a settings page shows its header now: only under an installed theme, and only for a page that has one. */
export function hasSettingsHero(page: string, themeActive: boolean) { return themeActive && !!PAGE_BANNERS[page] }

/**
 * The header of a settings page under an installed theme (owner, 14 December 2026): no longer a card with a drawing but
 * part of the page. It starts at the top of the sheet, behind the close button, in a grey that fades into the page; the
 * page's own icon sits large and faint on the right, as on an employee card; the small eyebrow is gone, and the page
 * title above it is kept for screen readers only (settings.css, .has-hero).
 */
export function SettingsPageBanner({ page, icon: Icon, themeActive }: { page: string; icon?: ComponentType<{ size?: number; strokeWidth?: number; 'aria-hidden'?: boolean }>; themeActive: boolean }) {
  const banner = PAGE_BANNERS[page]
  if (!banner || !themeActive) return null
  return <section className={`settings-hero${banner.keepIntro ? ' keeps-intro' : ''}`} data-flair={`settings-${page.toLowerCase()}`} data-tone={banner.tone} aria-labelledby={`settings-hero-${page}`}>
    {Icon && <span className="settings-hero-mark" aria-hidden="true"><Icon size={176} strokeWidth={1.1} aria-hidden /></span>}
    <h3 id={`settings-hero-${page}`}>{banner.title}</h3>
    <p>{banner.description}</p>
  </section>
}
