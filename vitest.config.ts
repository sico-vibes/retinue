import { defineConfig } from 'vitest/config'
import { lucideAliases } from './apps/desktop/src/ui/icons/viteAlias'

export default defineConfig({ resolve: { alias: lucideAliases } })
