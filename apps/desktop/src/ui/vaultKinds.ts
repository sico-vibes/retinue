// The vault's shared vocabulary: kinds, their labels and icons, and the words
// for a field and the place a value is used. Kept apart from the page so the
// approval dialog does not load the settings screen.
import { CreditCard, FileText, Globe, KeyRound } from 'lucide-react'

export type VaultKind = 'login' | 'card' | 'apiKey' | 'note'
export type VaultUseRequest = { requestId: string; sessionId: string; bot: string; itemId: string; itemTitle: string; kind: VaultKind; field: string; surface: 'browser' | 'cloud' | 'owner'; origin: string | null; expiresAt: string | null }

export const KIND_LABEL: Record<VaultKind, string> = { login: 'Login', card: 'Card', apiKey: 'API key', note: 'Note' }
export const KIND_ICON = { login: Globe, card: CreditCard, apiKey: KeyRound, note: FileText }
export const FIELD_LABEL: Record<string, string> = { password: 'password', totp: 'authenticator code', number: 'card number', cvc: 'security code', value: 'key', text: 'note', username: 'username' }
export const SURFACE_LABEL = { browser: 'its browser', cloud: 'the cloud computer', owner: 'your computer' }
