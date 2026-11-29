// The real logo of a service a connector or channel reaches (owner, 29 November 2026), with its status as a small dot on
// the corner. A service without a bundled logo shows its initial on a plain tile. Sources: assets/connectors/SOURCE.md.
import { Plug } from 'lucide-react'
import './serviceLogo.css'

const LOGOS = import.meta.glob('../assets/connectors/*.svg', { eager: true, query: '?url', import: 'default' }) as Record<string, string>

/** The bundled logo for a service, by catalogue id, name or address (`github`, `GitHub`, `https://mcp.linear.app/mcp`). */
export function serviceLogoUrl(key: string | null | undefined): string | null {
  const text = (key ?? '').toLowerCase()
  if (!text) return null
  for (const [path, url] of Object.entries(LOGOS)) {
    const id = path.split('/').pop()!.replace(/\.svg$/, '')
    if (text === id || text.replace(/[^a-z]/g, '') === id || new RegExp(`(^|[^a-z])${id}([^a-z]|$)`).test(text)) return url
  }
  return null
}

export function ServiceLogo({ id, name, url, size = 24, status }: { id?: string | null; name: string; url?: string | null; size?: number; /** Shown as a dot on the corner: connected, error, off and so on. */ status?: string }) {
  const logo = serviceLogoUrl(id) ?? serviceLogoUrl(name) ?? serviceLogoUrl(url)
  return <span className="service-logo" style={{ width: size, height: size }} aria-hidden="true">
    {logo ? <img src={logo} width={size} height={size} alt="" draggable={false} /> : <span className="service-logo-fallback">{name.trim() ? name.trim().charAt(0).toUpperCase() : <Plug size={Math.round(size * 0.55)} />}</span>}
    {status && <i className={`service-logo-status status-${status}`} />}
  </span>
}
