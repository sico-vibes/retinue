// Retinue Web (owner, 28 November 2026; AGENTS.md "Retinue Web"): the main window built for a browser.
// `npm run build:web` → `dist-web/`, which the installer ships as the resource `web/` and the daemon's
// loopback web listener serves (`RETINUE_WEB_DIR`). It is the same `index.html` and the same UI as the
// desktop window: only the native seam is swapped, as the preview does, but to the real daemon instead of
// fixtures. Nothing from `@tauri-apps` may reach the bundle (the plugin below fails the build).
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { defineConfig, type Plugin } from 'vite'
import { reactWithCompiler } from './vite.react'
import { lucideAliases } from './src/ui/icons/viteAlias'

const web = (file: string) => fileURLToPath(new URL(`./src/web/${file}`, import.meta.url))

/** Fails the build when a native Tauri package or the preview fixtures end up in the web bundle. */
function forbidNative(): Plugin {
  return {
    name: 'retinue-web-forbid-native',
    generateBundle(_options, bundle) {
      for (const chunk of Object.values(bundle)) {
        if (chunk.type !== 'chunk') continue
        for (const id of chunk.moduleIds) {
          if (/[\\/]@tauri-apps[\\/]|[\\/]preview[\\/]fixture/.test(id)) this.error(`Retinue Web must not bundle ${id}`)
        }
      }
    },
  }
}

/**
 * The daemon's CSP allows scripts from the page's own origin only, so the one inline script in `index.html`
 * (the pre-paint theme script) is moved into `/prepaint.js`, still a classic script so it runs before paint.
 */
function externalPrepaint(): Plugin {
  let source = ''
  let outDir = ''
  return {
    name: 'retinue-web-external-prepaint',
    transformIndexHtml: {
      order: 'post',
      handler(html) {
        return html.replace(/<script>([\s\S]*?)<\/script>/, (_match, body: string) => {
          source = body
          return '<script src="/prepaint.js"></script>'
        })
      },
    },
    // `index.html` is transformed while the bundle is written, so the file is written beside it at the end.
    configResolved(config) { outDir = join(config.root, config.build.outDir) },
    closeBundle() {
      if (source && outDir) writeFileSync(join(outDir, 'prepaint.js'), source)
    },
  }
}

export default defineConfig({
  plugins: [reactWithCompiler(), forbidNative(), externalPrepaint()],
  clearScreen: false,
  build: { outDir: 'dist-web', emptyOutDir: true },
  resolve: {
    alias: [
      ...lucideAliases,
      { find: /^(\.\.\/)+tauri$/, replacement: web('webTauri.ts') },
      { find: /^\.\/tauri$/, replacement: web('webTauri.ts') },
      { find: /^\.\.\/desktopIntegrations$/, replacement: web('webDesktopIntegrations.ts') },
      { find: /^\.\/desktopIntegrations$/, replacement: web('webDesktopIntegrations.ts') },
      { find: /^@tauri-apps\/api\/(core|event|window|webviewWindow)$/, replacement: web('webTauriApi.ts') },
    ],
  },
})
