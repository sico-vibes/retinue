// Pasting a key into the chat is the usual way one leaks: it is stored in the conversation and goes to the provider.
const KINDS: ReadonlyArray<readonly [RegExp, string]> = [
  [/\bsk-ant-[\w-]{20,}/, 'an Anthropic key'],
  [/\bsk-(?:proj-|svcacct-)?[\w-]{32,}/, 'an OpenAI key'],
  [/\b(?:gh[pousr]_[A-Za-z0-9]{36,}|github_pat_\w{40,})/, 'a GitHub token'],
  [/\bglpat-[\w-]{20,}/, 'a GitLab token'],
  [/\bAKIA[0-9A-Z]{16}\b/, 'an AWS access key'],
  [/\bAIza[\w-]{35}/, 'a Google API key'],
  [/\bxox[abprs]-[\w-]{20,}/, 'a Slack token'],
  [/\b[rs]k_live_[A-Za-z0-9]{20,}/, 'a live Stripe key'],
  [/\bnpm_[A-Za-z0-9]{36}/, 'an npm token'],
  [/-----BEGIN (?:[A-Z]+ )*PRIVATE KEY-----/, 'a private key'],
]

/** What the text seems to hold, in words for a sentence, or null. */
export function pastedSecret(text: string): string | null {
  return KINDS.find(([pattern]) => pattern.test(text))?.[1] ?? null
}
