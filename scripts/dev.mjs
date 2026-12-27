// Opens the development app with its own identifier, build folder and database, so it never touches the installed
// app or its data (`npm run desktop:dev`). Windows keeps its PowerShell script; this is the same thing for Linux.
import { spawnSync } from 'node:child_process'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:net'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')

/** Where the development copy keeps its build and its data. Either can be set by hand; neither falls back to the real one. */
export function devEnvironment(env, repoRoot = root) {
  const target = resolve(env.CARGO_TARGET_DIR || join(repoRoot, 'target', 'desktop-dev'))
  return { ...env, CARGO_TARGET_DIR: target, RETINUE_DB_PATH: resolve(env.RETINUE_DB_PATH || join(target, 'dev-data', 'retinue.db')) }
}

/** The app's own configuration, turned into the development app's for one local port. */
export function devConfig(base, port) {
  const config = structuredClone(base)
  const origin = `127.0.0.1:${port}`
  config.build.devUrl = `http://${origin}`
  config.build.beforeDevCommand = `npm run dev -- --host 127.0.0.1 --port ${port} --strictPort`
  config.identifier = `${base.identifier}.dev`
  for (const window of config.app.windows) if (window.label === 'main') window.title = 'Retinue Development'
  config.app.security.devCsp = config.app.security.csp.replace(/connect-src ([^;]+);/, `connect-src $1 http://${origin} ws://${origin};`)
  return config
}

const free = (port) => new Promise((done) => {
  const probe = createServer().once('error', () => done(false)).listen(port, '127.0.0.1', () => probe.close(() => done(true)))
})

async function main() {
  const run = (command, args, options = {}) => {
    const result = spawnSync(command, args, { cwd: root, stdio: 'inherit', ...options })
    if (result.error) console.error(`${command} could not start: ${result.error.message}`)
    if (result.status !== 0) process.exit(result.status ?? 1)
  }
  if (process.platform === 'win32') return run('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', join(root, 'scripts', 'dev-windows.ps1')])
  const env = devEnvironment(process.env)
  mkdirSync(dirname(env.RETINUE_DB_PATH), { recursive: true })
  console.log(`Build folder: ${env.CARGO_TARGET_DIR}\nDatabase: ${env.RETINUE_DB_PATH}`)
  run('cargo', ['build', '-p', 'retinue-daemon', '--bin', 'retinued', '-p', 'retinue-hook', '--bin', 'retinue-hook'], { env })
  run(process.execPath, [join(root, 'scripts', 'stage-daemon.mjs')], { env })
  let port = 1420
  while (port <= 1435 && !await free(port)) port += 1
  if (port > 1435) throw new Error('No free local port was found between 1420 and 1435.')
  const app = join(root, 'apps', 'desktop')
  const generated = join(env.CARGO_TARGET_DIR, 'tauri-dev.generated.json')
  writeFileSync(generated, JSON.stringify(devConfig(JSON.parse(readFileSync(join(app, 'src-tauri', 'tauri.conf.json'), 'utf8')), port)))
  run('npm', ['run', 'tauri', '--', 'dev', '--config', generated], { cwd: app, env })
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) await main()
