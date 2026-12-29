// One mistake while drawing used to leave the whole window blank, with nothing to press (23 December 2026).
// The outer boundary says so and offers Reload; nothing is lost, because the service keeps the work going.
// The inner one (`fallback`) keeps the rest of the page when a single part cannot be drawn.
import { Component, type ErrorInfo, type ReactNode } from 'react'
import { TriangleAlert } from 'lucide-react'
import './emptyState.css'

type Props = { children: ReactNode; /** What to show in place of a part that failed. Without it, the whole-window screen. */ fallback?: ReactNode }

export class ErrorBoundary extends Component<Props, { error: Error | null; copied: boolean }> {
  state = { error: null as Error | null, copied: false }

  static getDerivedStateFromError(error: unknown) { return { error: error instanceof Error ? error : new Error(String(error)) } }

  componentDidCatch(error: unknown, info: ErrorInfo) { console.error('Retinue could not draw a part of the window', error, info.componentStack) }

  render() {
    const { error, copied } = this.state
    if (!error) return this.props.children
    if (this.props.fallback !== undefined) return this.props.fallback
    const details = error.stack || error.message
    const copy = () => navigator.clipboard?.writeText(details).then(() => this.setState({ copied: true })).catch(() => undefined)
    return <main className="empty-state window-error" role="alert">
      <span className="empty-state-icon"><TriangleAlert size={18} aria-hidden="true" /></span>
      <h1 className="empty-state-title">Retinue could not show this window</h1>
      <p className="empty-state-text">Your conversations are safe, and running work continues. Reload to carry on.</p>
      <code className="window-error-detail">{error.message}</code>
      <div className="window-error-actions">
        <button type="button" className="primary-button" autoFocus onClick={() => window.location.reload()}>Reload</button>
        <button type="button" className="secondary-button" onClick={() => void copy()}>{copied ? 'Copied' : 'Copy details'}</button>
      </div>
    </main>
  }
}
