// Retinue Web's stand-in for `desktopIntegrations.ts`: start at sign-in belongs to the desktop app, and a
// notification is the browser's own (shown only when the owner has allowed it for this page).
import { showMainWindow } from './webTauri'

export async function autostartEnabled() { return false }
export async function setAutostartEnabled(enabled: boolean) { void enabled; throw new Error('Not available in Retinue Web. Use the Retinue desktop app for this.') }
export async function sendDesktopNotification(title: string, body: string, sessionId?: string) {
  try {
    if (typeof Notification === 'undefined') return
    if (Notification.permission === 'default') await Notification.requestPermission()
    if (Notification.permission !== 'granted') return
    const shown = new Notification(title, { body })
    shown.onclick = () => { window.focus(); shown.close(); if (sessionId) void showMainWindow(sessionId) }
  } catch { /* a browser without notifications shows the in-app list only */ }
}
export function flashMainWindow() { /* a browser tab has no taskbar entry to flash */ }
