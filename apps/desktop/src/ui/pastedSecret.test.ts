import { describe, expect, it } from 'vitest'
import { pastedSecret } from './pastedSecret'

const tail = 'a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8'
describe('a key pasted into the message box', () => {
  it('names what it looks like', () => {
    expect(pastedSecret(`use sk-ant-api03-${tail} please`)).toBe('an Anthropic key')
    expect(pastedSecret(`OPENAI_API_KEY=sk-proj-${tail}`)).toBe('an OpenAI key')
    expect(pastedSecret(`ghp_${tail}`)).toBe('a GitHub token')
    expect(pastedSecret('-----BEGIN OPENSSH PRIVATE KEY-----')).toBe('a private key')
  })
  it('leaves ordinary text, ids and placeholders alone', () => {
    for (const text of ['Fix the sk-learn import', 'sk-ant-...', 'ghp_xxxx', 'commit d3ed5d63f0a1b2c3d4e5f60718293a4b5c6d7e8f', 'risk-assessment-for-the-new-billing-integration-plan']) expect(pastedSecret(text)).toBeNull()
  })
})
