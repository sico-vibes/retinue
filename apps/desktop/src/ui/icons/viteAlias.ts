import { fileURLToPath } from 'node:url'

export const lucideAliases = [
  { find: /^lucide-react$/, replacement: fileURLToPath(new URL('./lucideShim.tsx', import.meta.url)) },
  // Vitest can use Lucide's cached Node entry across fixture module resets. Vite tree-shakes the ESM entry.
  { find: /^lucide-react-original$/, replacement: process.env.VITEST ? 'lucide-react' : 'lucide-react/dist/esm/lucide-react.js' },
]
