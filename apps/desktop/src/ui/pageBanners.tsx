// The banner that heads each settings page while an installed theme is on (owner, 10 December 2026: "create more banners
// of that style for more pages or more sections that require it"). One drawing per page, about what the page does. The
// banner's words carry the page's introduction, so the intro line right under it is hidden (flairBanner.css) and nothing
// is said twice. Appearance draws its own.
import { FlairBanner } from './FlairBanner'
import type { FlairArtName } from './flairArt'
import type { BannerTone } from './kits/designme/banner/Banner'

type PageBanner = { drawing: FlairArtName; tone: BannerTone; eyebrow: string; title: string; description: string }

export const PAGE_BANNERS: Partial<Record<string, PageBanner>> = {
  Speech: { drawing: 'wave', tone: 'violet', eyebrow: 'Dictation', title: 'Talk instead of typing', description: 'Speech becomes text on this computer first, and in the cloud only if you choose it.' },
  Agents: { drawing: 'terminals', tone: 'green', eyebrow: 'Coding agents', title: 'The engines your team runs on', description: 'Claude Code, Codex, OpenCode, Antigravity and Grok Build, each signed in with its own login.' },
  Memory: { drawing: 'notes', tone: 'amber', eyebrow: 'Memory', title: 'Notes that carry over', description: 'Short notes your team recalls later. Shared notes wait for your approval, so keep passwords and keys out of them.' },
  Skills: { drawing: 'books', tone: 'blue', eyebrow: 'Skills', title: 'Know-how, ready when a task needs it', description: 'Instructions your team loads only when a task matches, so every turn stays short.' },
  Remote: { drawing: 'devices', tone: 'blue', eyebrow: 'Remote access', title: 'Your team, from your phone', description: 'Pair a device, choose what it may do, and approve every new one here first.' },
  Machines: { drawing: 'servers', tone: 'green', eyebrow: 'Machines', title: 'One team across your computers', description: 'See what your team is doing on your other computers, and take a conversation over.' },
  Connectors: { drawing: 'hub', tone: 'violet', eyebrow: 'Connectors', title: 'Your apps, in reach', description: 'Linear, Notion, GitHub and more. Retinue keeps the tokens and makes the calls, and you choose which tools ask first.' },
  Vault: { drawing: 'safe', tone: 'amber', eyebrow: 'Vault', title: 'Used, never seen', description: 'Logins, cards and keys your team uses without seeing them: you approve, and Retinue types the value in.' },
}

export function SettingsPageBanner({ page }: { page: string }) {
  const banner = PAGE_BANNERS[page]
  if (!banner) return null
  const { drawing, ...rest } = banner
  return <FlairBanner id={`settings-${page.toLowerCase()}`} drawing={drawing} {...rest} />
}
